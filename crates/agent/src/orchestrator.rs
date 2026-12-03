//! 编排工具与运行内核之间的窄接口（M9 P1-05）。
//!
//! `crates/agent` 只认识「能派子 Agent」这件事，不认识 `AppState` / Store / Peer。
//! 具体实现放在 `crates/core/src/agent_tools.rs`，通过 [`ToolContext::orchestrator`]
//! 注入；这样工具注册表与循环仍然可以在没有 core 的单测里独立跑。

/// 子 run 的只读摘要（`list_agents` 用）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChildRun {
    pub run_id: String,
    pub parent_run_id: Option<String>,
    pub agent_id: String,
    pub profile_id: String,
    pub status: String,
    pub goal: String,
    pub summary: Option<String>,
}

/// 子 run 的终态摘要（`wait_agent` 用）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChildOutcome {
    pub run_id: String,
    pub status: String,
    pub summary: Option<String>,
}

/// 编排能力。只有 `AgentProfile::orchestrator == true` 的预设会拿到它。
pub trait Orchestrator: Send + Sync + std::fmt::Debug {
    /// 派一个子 Agent；立即返回 `run_id`，不等它跑完。
    fn spawn(&self, profile_id: &str, goal: &str) -> Result<String, String>;

    /// 等一个子 run 结束；超时返回 `Ok(None)`，结果带终态。
    fn wait(&self, run_id: &str, timeout_ms: u64) -> Result<Option<ChildOutcome>, String>;

    /// 等任一直接子 run 结束（`wait_agent` 未带 run_id 时用）。
    fn wait_any(&self, timeout_ms: u64) -> Result<Option<ChildOutcome>, String>;

    /// 列出当前父 run 的直接子 run。
    fn list(&self) -> Vec<ChildRun>;

    /// 给一个在途 run 投递一条消息（下一轮边界注入）。
    fn send(&self, run_id: &str, text: &str) -> Result<(), String>;
}

/// 把子 run 的摘要压成回灌给 Lead 的文本。
pub fn render_children(children: &[ChildRun]) -> String {
    if children.is_empty() {
        return "没有子 Agent。".to_string();
    }
    let mut out = String::from("<children>\n");
    for child in children {
        out.push_str(&format!(
            "- {} [{}] {}: {}{}\n",
            child.agent_id,
            child.status,
            child.goal,
            child.summary.as_deref().unwrap_or("（无摘要）"),
            child
                .parent_run_id
                .as_deref()
                .map(|parent| format!(" (parent {parent})"))
                .unwrap_or_default()
        ));
    }
    out.push_str("</children>");
    out
}
