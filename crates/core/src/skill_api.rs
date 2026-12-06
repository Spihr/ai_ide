//! `skill.list`：只读技能目录（P3 epic）。
//!
//! 数据来源与 `agent.start` 的 `<skills>` 目录完全同源：工作区
//! `.aiide/skills` + 已安装插件 `skills[]`；冲突时工作区优先。没有活动工作区
//! 时返回空表，而不是报错——外壳可以先显示「暂无技能」。

use ai_ide_protocol::dto::{SkillInfo, SkillListResult};
use ai_ide_protocol::Request;

use crate::peer::Peer;
use crate::state::AppState;

pub async fn list(peer: &Peer, state: &AppState, req: &Request) {
    let workspace = match state.workspace(None) {
        Ok(workspace) => workspace,
        Err(_) => {
            peer.respond(&req.id, &SkillListResult { skills: Vec::new() })
                .await;
            return;
        }
    };
    let sources = match state.store() {
        Some(store) => crate::agent_api::plugin_skill_sources(store).await,
        None => Vec::new(),
    };
    let skills = ai_ide_agent::skills::discover_all(&workspace.root, &sources)
        .into_iter()
        .map(|skill| {
            let (source, plugin_id) = match skill.id.strip_prefix("plugin__") {
                Some(rest) => {
                    let plugin = rest.split("__").next().unwrap_or(rest);
                    ("plugin".to_string(), Some(plugin.to_string()))
                }
                None => ("workspace".to_string(), None),
            };
            SkillInfo {
                id: skill.id,
                name: skill.name,
                description: skill.description,
                source,
                plugin_id,
            }
        })
        .collect();
    peer.respond(&req.id, &SkillListResult { skills }).await;
}
