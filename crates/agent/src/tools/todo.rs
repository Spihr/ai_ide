//! `todo_write`：把当前计划写进运行（P2-05）。
//!
//! 工具本身只做校验与回显；真正的 `agent.plan` 事件与 `agent_run.plan_json`
//! 落库由 runner / core 在工具成功后处理。

use crate::error::AgentError;
use crate::registry::{Tool, ToolContext, ToolOutcome};
use ai_ide_protocol::dto::{AgentTask, AgentTaskStatus};
use serde_json::{json, Value};

const NAME: &str = "todo_write";
const MAX_TASKS: usize = 20;

pub struct TodoWriteTool;

impl Tool for TodoWriteTool {
    fn name(&self) -> &str {
        NAME
    }

    fn description(&self) -> &str {
        "写入/更新当前计划（最多 20 项）；每项需要 title，可选 id/status/owner。用于让用户看到步骤进度。"
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "tasks": {
                    "type": "array",
                    "maxItems": MAX_TASKS,
                    "items": {
                        "type": "object",
                        "properties": {
                            "id": { "type": "string" },
                            "title": { "type": "string" },
                            "status": { "type": "string", "enum": ["pending", "in_progress", "done"] },
                            "owner": { "type": "string" }
                        },
                        "required": ["title"]
                    }
                }
            },
            "required": ["tasks"],
            "additionalProperties": false
        })
    }

    fn call(&self, _ctx: &ToolContext<'_>, args: &Value) -> Result<ToolOutcome, AgentError> {
        let tasks = parse_plan(args)?;
        Ok(ToolOutcome::new(
            json!({
                "ok": true,
                "tasks": tasks,
            })
            .to_string(),
        ))
    }
}

/// 解析并校验计划参数；runner 也复用同一份口径，避免工具回显与事件不一致。
pub(crate) fn parse_plan(args: &Value) -> Result<Vec<AgentTask>, AgentError> {
    let raw = args
        .get("tasks")
        .and_then(Value::as_array)
        .ok_or_else(|| AgentError::BadArgs {
            tool: NAME.to_string(),
            reason: "缺少数组参数 `tasks`".to_string(),
        })?;
    if raw.is_empty() {
        return Err(AgentError::BadArgs {
            tool: NAME.to_string(),
            reason: "计划至少要有 1 项".to_string(),
        });
    }
    if raw.len() > MAX_TASKS {
        return Err(AgentError::BadArgs {
            tool: NAME.to_string(),
            reason: format!("计划最多 {MAX_TASKS} 项，当前 {}", raw.len()),
        });
    }

    let mut tasks = Vec::with_capacity(raw.len());
    for (index, item) in raw.iter().enumerate() {
        let title = item
            .get("title")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .ok_or_else(|| AgentError::BadArgs {
                tool: NAME.to_string(),
                reason: format!("第 {} 项缺少非空 title", index + 1),
            })?;
        let id = item
            .get("id")
            .and_then(Value::as_str)
            .filter(|text| !text.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| format!("t{}", index + 1));
        let status = match item.get("status").and_then(Value::as_str) {
            Some("in_progress") => AgentTaskStatus::InProgress,
            Some("done") => AgentTaskStatus::Done,
            Some("pending") | None => AgentTaskStatus::Pending,
            Some(other) => {
                return Err(AgentError::BadArgs {
                    tool: NAME.to_string(),
                    reason: format!("第 {} 项 status 非法：{other}", index + 1),
                });
            }
        };
        let owner = item
            .get("owner")
            .and_then(Value::as_str)
            .filter(|text| !text.is_empty())
            .map(str::to_string);
        tasks.push(AgentTask {
            id,
            title: title.to_string(),
            status,
            owner,
        });
    }
    Ok(tasks)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ids_status_and_owner() {
        let plan = parse_plan(&json!({
            "tasks": [
                { "title": "读代码" },
                { "id": "x", "title": "改代码", "status": "in_progress", "owner": "coder" },
                { "title": "验证", "status": "done" }
            ]
        }))
        .expect("计划应合法");
        assert_eq!(plan.len(), 3);
        assert_eq!(plan[0].id, "t1");
        assert_eq!(plan[1].status, AgentTaskStatus::InProgress);
        assert_eq!(plan[1].owner.as_deref(), Some("coder"));
        assert_eq!(plan[2].status, AgentTaskStatus::Done);
    }

    #[test]
    fn rejects_empty_or_too_many_tasks() {
        assert!(parse_plan(&json!({ "tasks": [] })).is_err());
        let many = (0..MAX_TASKS + 1)
            .map(|index| json!({ "title": format!("项 {index}") }))
            .collect::<Vec<_>>();
        assert!(parse_plan(&json!({ "tasks": many })).is_err());
    }
}
