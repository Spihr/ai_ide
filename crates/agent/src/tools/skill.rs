//! `use_skill`：按 id 加载 `.aiide/skills/<id>/SKILL.md` 正文。

use super::Args;
use crate::error::AgentError;
use crate::registry::{Tool, ToolContext, ToolOutcome};
use crate::skills;
use serde_json::{json, Value};

const NAME: &str = "use_skill";

pub struct UseSkillTool;

impl Tool for UseSkillTool {
    fn name(&self) -> &str {
        NAME
    }

    fn read_only(&self) -> bool {
        true
    }

    fn description(&self) -> &str {
        "按 id 加载工作区技能的正文（SKILL.md），用于按技能清单执行专门流程。"
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "id": { "type": "string", "description": "技能目录名" }
            },
            "required": ["id"],
            "additionalProperties": false
        })
    }

    fn call(&self, ctx: &ToolContext<'_>, args: &Value) -> Result<ToolOutcome, AgentError> {
        let args = Args::new(NAME, args);
        let id = args.str("id")?;
        let sources = ctx.skill_sources.unwrap_or(&[]);
        let body =
            skills::load_all(ctx.root, sources, id).ok_or_else(|| AgentError::ToolFailed {
                tool: NAME.to_string(),
                message: format!("技能不存在或正文为空：{id}"),
            })?;
        Ok(ToolOutcome::new(format!(
            "<skill id=\"{id}\">\n{body}\n</skill>"
        )))
    }
}
