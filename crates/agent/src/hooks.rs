//! P3 epic：工作区 hooks（`.aiide/hooks.json`）。
//!
//! 第一刀只做 `pre_tool_use`：每次工具执行前把 `{tool,args}` 写成 JSON 交给外部
//! 命令，命令在 stdout 回 `{"decision":"allow"|"deny","reason":"..."}`。
//!
//! 失败语义是**fail closed**：启动失败、超时、没有输出、输出无法解析，都按拒绝
//! 回灌给模型。hook 是用户加的额外闸门，不能因为它坏了就放行。

use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::error::AgentError;

const DEFAULT_TIMEOUT_MS: u64 = 30_000;
const MAX_TIMEOUT_MS: u64 = 60_000;

/// 一条 hook 命令。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookCommand {
    pub command: String,
    pub args: Vec<String>,
    pub timeout: Duration,
}

/// 工作区 hooks。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Hooks {
    pub pre_tool_use: Vec<HookCommand>,
    pub post_tool_use: Vec<HookCommand>,
    /// 配置文件存在但读不出来/不是合法 JSON：fail closed，所有工具都拒绝。
    pub broken: Option<String>,
}

impl Hooks {
    /// 读取 `.aiide/hooks.json`；文件不存在/无任何 hook 返回 `None`。
    /// 文件存在但读不出来/不是合法 JSON 时返回 `broken`，由调用方 fail closed。
    pub fn load(root: &Path) -> Option<Self> {
        let path = root.join(".aiide").join("hooks.json");
        if !path.exists() {
            return None;
        }
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(err) => {
                return Some(Self {
                    broken: Some(format!("无法读取 .aiide/hooks.json：{err}")),
                    ..Default::default()
                });
            }
        };
        let value: Value = match serde_json::from_str(&text) {
            Ok(value) => value,
            Err(err) => {
                return Some(Self {
                    broken: Some(format!(".aiide/hooks.json 不是合法 JSON：{err}")),
                    ..Default::default()
                });
            }
        };
        let parse = |key: &str| {
            value
                .get(key)
                .and_then(Value::as_array)
                .map(|items| items.iter().filter_map(parse_command).collect::<Vec<_>>())
                .unwrap_or_default()
        };
        let hooks = Self {
            pre_tool_use: parse("pre_tool_use"),
            post_tool_use: parse("post_tool_use"),
            broken: None,
        };
        if hooks.is_empty() {
            None
        } else {
            Some(hooks)
        }
    }

    /// 是否有任何 hook；runner 用它决定是否禁用只读并行（并行路径不跑 hook）。
    pub fn is_empty(&self) -> bool {
        self.broken.is_none() && self.pre_tool_use.is_empty() && self.post_tool_use.is_empty()
    }

    /// 依次跑 pre hooks；任一拒绝/异常都返回错误。
    pub fn pre_tool_use(&self, tool: &str, args: &str) -> Result<(), AgentError> {
        if let Some(reason) = &self.broken {
            return Err(hook_error(tool, reason.clone()));
        }
        let payload = serde_json::json!({ "tool": tool, "args": args }).to_string();
        for hook in &self.pre_tool_use {
            hook.run_pre(&payload, tool)?;
        }
        Ok(())
    }

    /// 跑 post hooks；失败只返回给调用方记日志，不影响已经发生的工具结果。
    pub fn post_tool_use(
        &self,
        tool: &str,
        args: &str,
        ok: bool,
        summary: &str,
        code: Option<i32>,
    ) -> Result<(), AgentError> {
        if let Some(reason) = &self.broken {
            return Err(hook_error(tool, reason.clone()));
        }
        let payload = serde_json::json!({
            "tool": tool,
            "args": args,
            "ok": ok,
            "summary": summary,
            "code": code,
        })
        .to_string();
        for hook in &self.post_tool_use {
            hook.run_post(&payload, tool)?;
        }
        Ok(())
    }
}

fn parse_command(value: &Value) -> Option<HookCommand> {
    let command = value.get("command")?.as_str()?.trim();
    if command.is_empty() {
        return None;
    }
    let args = value
        .get("args")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let timeout_ms = value
        .get("timeout_ms")
        .and_then(Value::as_u64)
        .unwrap_or(DEFAULT_TIMEOUT_MS)
        .clamp(100, MAX_TIMEOUT_MS);
    Some(HookCommand {
        command: command.to_string(),
        args,
        timeout: Duration::from_millis(timeout_ms),
    })
}

impl HookCommand {
    /// 跑命令并把 stdout 原样带回；超时/启动失败返回工具错误。
    fn run_raw(&self, payload: &str, tool: &str) -> Result<String, AgentError> {
        let mut child = Command::new(&self.command)
            .args(&self.args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|err| hook_error(tool, format!("启动 hook 失败：{err}")))?;
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(payload.as_bytes());
        }

        let deadline = Instant::now() + self.timeout;
        loop {
            match child.try_wait() {
                Ok(Some(_)) => break,
                Ok(None) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(20));
                }
                Ok(None) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(hook_error(tool, "hook 超时"));
                }
                Err(err) => {
                    return Err(hook_error(tool, format!("等待 hook 失败：{err}")));
                }
            }
        }

        let mut stdout = String::new();
        if let Some(mut pipe) = child.stdout.take() {
            let _ = pipe.read_to_string(&mut stdout);
        }
        Ok(stdout)
    }

    fn run_pre(&self, payload: &str, tool: &str) -> Result<(), AgentError> {
        let stdout = self.run_raw(payload, tool)?;
        let decision: Value = serde_json::from_str(stdout.trim())
            .map_err(|_| hook_error(tool, format!("hook 输出不是 JSON：{stdout}")))?;
        match decision.get("decision").and_then(Value::as_str) {
            Some("allow") => Ok(()),
            Some("deny") => Err(hook_error(
                tool,
                decision
                    .get("reason")
                    .and_then(Value::as_str)
                    .unwrap_or("hook 拒绝执行")
                    .to_string(),
            )),
            Some("ask") => Err(hook_error(
                tool,
                "hook 要求人工裁决；当前版本没有 hook 审批通道，按拒绝处理",
            )),
            _ => Err(hook_error(tool, "hook 未给出 allow/deny 裁决")),
        }
    }

    fn run_post(&self, payload: &str, tool: &str) -> Result<(), AgentError> {
        // post hook 的输出不参与裁决；跑通即可，stdout 丢弃。
        self.run_raw(payload, tool).map(|_| ())
    }
}

fn hook_error(tool: &str, message: impl Into<String>) -> AgentError {
    AgentError::ToolFailed {
        tool: format!("hook:{tool}"),
        message: message.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn workspace(tag: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("ai-ide-hooks-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(root.join(".aiide")).expect("目录");
        root
    }

    #[test]
    fn loads_commands_and_timeout() {
        let root = workspace("load");
        std::fs::write(
            root.join(".aiide/hooks.json"),
            r#"{"pre_tool_use":[{"command":"node","args":["hook.js"],"timeout_ms":5000}]}"#,
        )
        .expect("写 hooks");
        let hooks = Hooks::load(&root).expect("应加载");
        assert_eq!(hooks.pre_tool_use.len(), 1);
        assert_eq!(hooks.pre_tool_use[0].command, "node");
        assert_eq!(hooks.pre_tool_use[0].args, ["hook.js"]);
        assert_eq!(hooks.pre_tool_use[0].timeout, Duration::from_millis(5000));
        assert!(!hooks.is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn pre_hook_can_deny_and_fails_closed() {
        let hook = HookCommand {
            command: "node".to_string(),
            args: vec![
                "-e".to_string(),
                "process.stdin.resume();process.stdin.on('end',()=>console.log(JSON.stringify({decision:'deny',reason:'blocked by hook'})))".to_string(),
            ],
            timeout: Duration::from_secs(5),
        };
        let hooks = Hooks {
            pre_tool_use: vec![hook],
            ..Default::default()
        };
        let err = hooks.pre_tool_use("write", "{}").expect_err("hook 应拒绝");
        assert!(err.to_string().contains("blocked by hook"), "{err}");
    }

    #[test]
    fn post_hook_receives_result_and_can_observe() {
        let dir = std::env::temp_dir().join(format!("ai-ide-post-hook-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("目录");
        let marker = dir.join("marker.txt");
        let hook = HookCommand {
            command: "node".to_string(),
            args: vec![
                "-e".to_string(),
                "process.stdin.resume();process.stdin.on('end',()=>require('fs').writeFileSync(process.argv[1],'ok'))".to_string(),
                marker.to_string_lossy().to_string(),
            ],
            timeout: Duration::from_secs(5),
        };
        let hooks = Hooks {
            pre_tool_use: Vec::new(),
            post_tool_use: vec![hook],
            ..Default::default()
        };
        hooks
            .post_tool_use("read", "{}", true, "读到 1 行", None)
            .expect("post hook 应成功");
        assert_eq!(std::fs::read_to_string(&marker).expect("marker"), "ok");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn malformed_config_fails_closed() {
        let root = workspace("broken");
        std::fs::write(root.join(".aiide/hooks.json"), "{not json").expect("写坏配置");
        let hooks = Hooks::load(&root).expect("坏配置也要返回 Hook 状态");
        assert!(hooks.broken.is_some());
        assert!(!hooks.is_empty());
        let err = hooks
            .pre_tool_use("read", "{}")
            .expect_err("坏配置应拒绝工具");
        assert!(err.to_string().contains("不是合法 JSON"), "{err}");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn missing_or_empty_config_is_none() {
        let root = workspace("empty");
        assert!(Hooks::load(&root).is_none());
        std::fs::write(root.join(".aiide/hooks.json"), r#"{"pre_tool_use":[]}"#).expect("写");
        assert!(Hooks::load(&root).is_none());
        let _ = std::fs::remove_dir_all(&root);
    }
}
