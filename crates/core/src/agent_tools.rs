//! P1-05：编排工具（`spawn_agent / wait_agent / list_agents / send_message`）。
//!
//! 只有 `AgentProfile::orchestrator == true`（内置 `lead`）的运行会拿到这个实现；
//! `explore / plan / coder / reviewer` 的注册表里根本没有这四个工具。工具本身只做
//! 参数校验与结果渲染，真正的子 run 创建、等待与消息投递都在 [`crate::agent_api`]。

use std::fmt;

use ai_ide_agent::orchestrator::{render_children, ChildOutcome, ChildRun, Orchestrator};
use ai_ide_agent::{AgentError, Tool, ToolContext, ToolOutcome};
use serde_json::{json, Value};

use crate::agent_api::ChildSpawnContext;

/// 一次 Lead 运行可用的编排句柄。
pub struct ChildOrchestrator {
    context: ChildSpawnContext,
}

impl ChildOrchestrator {
    pub(crate) fn new(context: ChildSpawnContext) -> Self {
        Self { context }
    }
}

impl fmt::Debug for ChildOrchestrator {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ChildOrchestrator")
            .field("parent_run_id", &self.context.parent_run_id)
            .field("session_id", &self.context.session_id)
            .finish()
    }
}

impl Orchestrator for ChildOrchestrator {
    fn spawn(&self, profile_id: &str, goal: &str) -> Result<String, String> {
        crate::agent_api::spawn_child(&self.context, profile_id, goal)
            .map_err(|err| err.to_string())
    }

    fn wait(&self, run_id: &str, timeout_ms: u64) -> Result<Option<ChildOutcome>, String> {
        if run_id == self.context.parent_run_id {
            return Err("wait_agent 不能等待自己".to_string());
        }
        if !self.context.hub.is_live(run_id) && !self.context.hub.has_result(run_id) {
            return Err(format!("运行 {run_id} 不存在或尚未创建"));
        }
        let timeout = std::time::Duration::from_millis(timeout_ms.clamp(100, 300_000));
        let result = self.context.hub.wait_result(run_id, timeout);
        Ok(result.map(|result| ChildOutcome {
            run_id: result.run_id,
            status: result.status,
            summary: result.summary,
        }))
    }

    fn wait_any(&self, timeout_ms: u64) -> Result<Option<ChildOutcome>, String> {
        let timeout = std::time::Duration::from_millis(timeout_ms.clamp(100, 300_000));
        let result = self
            .context
            .hub
            .wait_any_result(&self.context.parent_run_id, timeout);
        Ok(result.map(|result| ChildOutcome {
            run_id: result.run_id,
            status: result.status,
            summary: result.summary,
        }))
    }

    fn list(&self) -> Vec<ChildRun> {
        self.context.hub.children_of(&self.context.parent_run_id)
    }

    fn send(&self, run_id: &str, text: &str) -> Result<(), String> {
        if self.context.hub.push_message(run_id, text) {
            Ok(())
        } else {
            Err(format!("运行 {run_id} 不在途或已结束"))
        }
    }
}

// ---------------------------------------------------------------------------
// 四个工具
// ---------------------------------------------------------------------------

fn orchestrator<'a>(ctx: &'a ToolContext<'_>) -> Result<&'a dyn Orchestrator, AgentError> {
    ctx.orchestrator.ok_or_else(|| AgentError::ToolFailed {
        tool: "orchestrator".to_string(),
        message: "当前 Agent 预设没有编排权限".to_string(),
    })
}

fn arg_str<'a>(args: &'a Value, key: &str) -> Result<&'a str, AgentError> {
    args.get(key)
        .and_then(Value::as_str)
        .filter(|text| !text.trim().is_empty())
        .ok_or_else(|| AgentError::BadArgs {
            tool: "orchestrator".to_string(),
            reason: format!("缺少非空字符串参数 `{key}`"),
        })
}

pub struct SpawnAgentTool;
impl SpawnAgentTool {
    pub const NAME: &'static str = "spawn_agent";
}

impl Tool for SpawnAgentTool {
    fn name(&self) -> &str {
        Self::NAME
    }
    fn description(&self) -> &str {
        "派一个子 Agent 去执行只读/独立任务，立即返回 run_id；结果用 wait_agent 取。"
    }
    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "profile_id": { "type": "string", "enum": ["explore", "plan", "reviewer", "coder"] },
                "goal": { "type": "string" }
            },
            "required": ["profile_id", "goal"]
        })
    }
    fn call(&self, ctx: &ToolContext<'_>, args: &Value) -> Result<ToolOutcome, AgentError> {
        let orchestrator = orchestrator(ctx)?;
        let profile_id = arg_str(args, "profile_id")?;
        let goal = arg_str(args, "goal")?;
        let run_id =
            orchestrator
                .spawn(profile_id, goal)
                .map_err(|err| AgentError::ToolFailed {
                    tool: Self::NAME.to_string(),
                    message: err,
                })?;
        Ok(ToolOutcome::new(format!(
            "<spawned run_id=\"{run_id}\" profile=\"{profile_id}\"/>"
        )))
    }
}

pub struct WaitAgentTool;
impl WaitAgentTool {
    const NAME: &'static str = "wait_agent";
}
impl Tool for WaitAgentTool {
    fn name(&self) -> &str {
        "wait_agent"
    }
    fn description(&self) -> &str {
        "等一个子 Agent 结束并取回摘要；不传 run_id 时等任一直接子 Agent，超时返回 timeout。"
    }
    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "run_id": { "type": "string" },
                "timeout_ms": { "type": "integer", "minimum": 100, "maximum": 300000 }
            }
        })
    }
    fn call(&self, ctx: &ToolContext<'_>, args: &Value) -> Result<ToolOutcome, AgentError> {
        let orchestrator = orchestrator(ctx)?;
        let run_id = args.get("run_id").and_then(Value::as_str);
        let timeout = args
            .get("timeout_ms")
            .and_then(Value::as_u64)
            .unwrap_or(60_000);
        let result = match run_id.filter(|id| !id.trim().is_empty()) {
            Some(run_id) => orchestrator.wait(run_id, timeout),
            None => orchestrator.wait_any(timeout),
        };
        match result {
            Ok(Some(outcome)) => Ok(ToolOutcome::new(format!(
                "<child run_id=\"{}\" status=\"{}\">\n{}\n</child>",
                outcome.run_id,
                outcome.status,
                outcome.summary.as_deref().unwrap_or("（无摘要）")
            ))),
            Ok(None) => Ok(ToolOutcome::new("<child status=\"timeout\"/>")),
            Err(err) => Err(AgentError::ToolFailed {
                tool: Self::NAME.to_string(),
                message: err,
            }),
        }
    }
}

pub struct ListAgentsTool;
impl Tool for ListAgentsTool {
    fn name(&self) -> &str {
        "list_agents"
    }
    fn description(&self) -> &str {
        "列出当前 Lead 直接派出的、仍在途的子 Agent。"
    }
    fn parameters(&self) -> Value {
        json!({ "type": "object", "properties": {} })
    }
    fn call(&self, ctx: &ToolContext<'_>, _args: &Value) -> Result<ToolOutcome, AgentError> {
        let orchestrator = orchestrator(ctx)?;
        Ok(ToolOutcome::new(render_children(&orchestrator.list())))
    }
}

pub struct SendMessageTool;
impl SendMessageTool {
    const NAME: &'static str = "send_message";
}
impl Tool for SendMessageTool {
    fn name(&self) -> &str {
        "send_message"
    }
    fn description(&self) -> &str {
        "给一个在途子 Agent 追加一条消息，下一轮模型调用前注入。"
    }
    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "run_id": { "type": "string" },
                "text": { "type": "string" }
            },
            "required": ["run_id", "text"]
        })
    }
    fn call(&self, ctx: &ToolContext<'_>, args: &Value) -> Result<ToolOutcome, AgentError> {
        let orchestrator = orchestrator(ctx)?;
        let run_id = arg_str(args, "run_id")?;
        let text = arg_str(args, "text")?;
        orchestrator
            .send(run_id, text)
            .map_err(|err| AgentError::ToolFailed {
                tool: Self::NAME.to_string(),
                message: err,
            })?;
        Ok(ToolOutcome::new(format!("<sent run_id=\"{run_id}\"/>")))
    }
}

/// 把四个编排工具追加到注册表。
///
/// 编排能力本身不挂在注册表上：它由 `run_loop` 通过 `ToolContext::with_orchestrator`
/// 注入，这样同一份工具表可以被多个 run 复用，而每个 run 的父 id / 会话各不同。
pub fn inject(base: ai_ide_agent::ToolRegistry) -> ai_ide_agent::ToolRegistry {
    base.with_tool(Box::new(SpawnAgentTool))
        .with_tool(Box::new(WaitAgentTool))
        .with_tool(Box::new(ListAgentsTool))
        .with_tool(Box::new(SendMessageTool))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ai_ide_agent::ToolRegistry;

    #[derive(Debug)]
    struct FailedOrchestrator;

    impl Orchestrator for FailedOrchestrator {
        fn spawn(&self, _profile: &str, _goal: &str) -> Result<String, String> {
            Err("unused".into())
        }
        fn wait(&self, run_id: &str, _timeout: u64) -> Result<Option<ChildOutcome>, String> {
            Ok(Some(ChildOutcome {
                run_id: run_id.to_string(),
                status: "failed".to_string(),
                summary: Some("上游 500".to_string()),
            }))
        }
        fn wait_any(&self, _timeout: u64) -> Result<Option<ChildOutcome>, String> {
            Ok(None)
        }
        fn list(&self) -> Vec<ChildRun> {
            Vec::new()
        }
        fn send(&self, _run_id: &str, _text: &str) -> Result<(), String> {
            Err("unused".into())
        }
    }

    #[test]
    fn wait_agent_surfaces_failed_child_status() {
        let dir =
            std::env::temp_dir().join(format!("ai-ide-failed-child-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("临时目录");
        let workspace = ai_ide_workspace::WorkspaceManager::new()
            .open(dir.to_str().expect("utf8"))
            .expect("打开工作区");
        let fake = FailedOrchestrator;
        let ctx = ToolContext::new(&workspace).with_orchestrator(&fake);
        let out = WaitAgentTool
            .call(&ctx, &serde_json::json!({ "run_id": "child-1" }))
            .expect("等待应返回结果");
        assert!(out.content.contains("status=\"failed\""), "{}", out.content);
        assert!(out.content.contains("上游 500"), "{}", out.content);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn inject_adds_exactly_the_four_orchestration_tools() {
        let registry = inject(ToolRegistry::core());
        let names = registry.names();
        for tool in ["spawn_agent", "wait_agent", "list_agents", "send_message"] {
            assert!(names.contains(&tool), "缺少 {tool}: {names:?}");
        }
        assert_eq!(names.len(), 14);
    }

    #[test]
    fn spawn_and_wait_describe_required_params() {
        let registry = inject(ToolRegistry::core());
        let spawn = registry.get("spawn_agent").expect("spawn_agent");
        assert!(spawn.description().contains("子 Agent"));
        let schema = spawn.parameters();
        assert_eq!(schema["required"][0], "profile_id");
    }

    #[test]
    fn orchestration_tool_without_runtime_is_refused() {
        let dir = std::env::temp_dir().join(format!("ai-ide-toolctx-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("临时目录");
        let workspace = ai_ide_workspace::WorkspaceManager::new()
            .open(dir.to_str().expect("utf8"))
            .expect("打开工作区");
        let ctx = ToolContext::new(&workspace);
        let err = SpawnAgentTool
            .call(
                &ctx,
                &serde_json::json!({ "profile_id": "explore", "goal": "x" }),
            )
            .unwrap_err();
        assert!(err.to_string().contains("没有编排权限"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
