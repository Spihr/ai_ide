//! `skill.list`：只读技能目录（P3 epic）。
//!
//! 数据来源与 `agent.start` 的 `<skills>` 目录完全同源：工作区
//! `.aiide/skills` + 已安装插件 `skills[]`；冲突时工作区优先。没有活动工作区
//! 时返回空表，而不是报错——外壳可以先显示「暂无技能」。

use ai_ide_protocol::dto::{SkillDetail, SkillGetParams, SkillInfo, SkillListResult};
use ai_ide_protocol::{ErrorObject, Request};

use crate::peer::Peer;
use crate::state::AppState;

fn source_of(id: &str) -> (String, Option<String>) {
    match id.strip_prefix("plugin__") {
        Some(rest) => {
            let plugin = rest.split("__").next().unwrap_or(rest);
            ("plugin".to_string(), Some(plugin.to_string()))
        }
        None => ("workspace".to_string(), None),
    }
}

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
            let (source, plugin_id) = source_of(&skill.id);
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

/// `skill.get`：返回单个技能正文与来源，供详情页展示。
pub async fn get(peer: &Peer, state: &AppState, req: &Request) {
    let params: SkillGetParams =
        match serde_json::from_value(req.params.clone().unwrap_or(serde_json::Value::Null)) {
            Ok(params) => params,
            Err(err) => {
                let err = ErrorObject::invalid_params(format!("参数不合法：{err}"));
                peer.respond_error(&req.id, &err).await;
                return;
            }
        };
    let workspace = match state.workspace(None) {
        Ok(workspace) => workspace,
        Err(_) => {
            let err = ErrorObject::invalid_params("没有活动工作区");
            peer.respond_error(&req.id, &err).await;
            return;
        }
    };
    let sources = match state.store() {
        Some(store) => crate::agent_api::plugin_skill_sources(store).await,
        None => Vec::new(),
    };
    let Some(skill) = ai_ide_agent::skills::discover_all(&workspace.root, &sources)
        .into_iter()
        .find(|skill| skill.id == params.skill_id)
    else {
        let err = ErrorObject::invalid_params("技能不存在");
        peer.respond_error(&req.id, &err).await;
        return;
    };
    let Some(body) = ai_ide_agent::skills::load_all(&workspace.root, &sources, &skill.id) else {
        let err = ErrorObject::internal("读取技能正文失败");
        peer.respond_error(&req.id, &err).await;
        return;
    };
    let (source, plugin_id) = source_of(&skill.id);
    peer.respond(
        &req.id,
        &SkillDetail {
            id: skill.id,
            name: skill.name,
            description: skill.description,
            source,
            plugin_id,
            body,
        },
    )
    .await;
}
