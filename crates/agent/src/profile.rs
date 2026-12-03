//! Agent 预设（M9 P1）：把「用哪套提示词 / 工具 / 权限 / 上限」从循环里拆出来。
//!
//! P1 起 `agent.start.profile_id` 不再只是写进 `agent_run` 的标签，而是真正决定：
//!
//! - 系统提示词（Lead 的编排口吻 / explore 的只读探索口吻）；
//! - 工具白名单（`ToolFilter`，在 schema 层裁剪；权限闸门仍是第二道防线）；
//! - 权限模式（只读 / 标准 / 接受编辑）；
//! - 轮次与步数上限、历史窗口。
//!
//! 预设写死在内核里，不读配置文件：它们与工具名、提示词、权限语义强耦合，
//! 散到磁盘只会让「同一个 profile_id 在两台机器上行为不同」。P1 的自定义
//! profile 走 `setting` 覆盖，不修改这份内置表。

use ai_ide_protocol::dto::ModelRef;

use crate::runner::{RunLimits, DEFAULT_MAX_ROUNDS, DEFAULT_MAX_STEPS};

/// 预设的权限模式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PermissionMode {
    /// 只读：工具表里根本没有写工具，闸门也按只读处理。
    ReadOnly,
    /// 标准：读放行、写与命令逐次问（ADR-04）。
    Standard,
    /// 接受编辑：写工具默认放行，命令仍逐次问（P1 的写审批开关落到这里）。
    AcceptEdits,
}

/// 工具裁剪规则。
///
/// `allow = None` 表示全量；`Some` 时按名字匹配。支持后缀通配（`mcp__github__*`、
/// `plugin__foo__*`）；`deny` 优先于 `allow`。空 `allow` 表示一个都不给。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ToolFilter {
    pub allow: Option<Vec<String>>,
    pub deny: Vec<String>,
}

impl ToolFilter {
    /// 全量放行（内置 `lead` / `coder` 用）。
    pub fn all() -> Self {
        Self {
            allow: None,
            deny: Vec::new(),
        }
    }

    /// 只给列出的工具；`deny` 可在其基础上再减。
    pub fn only(tools: &[&str]) -> Self {
        Self {
            allow: Some(tools.iter().map(|tool| (*tool).to_string()).collect()),
            deny: Vec::new(),
        }
    }

    /// 在 `allow` 基础上再拒绝若干名字（支持通配）。
    pub fn deny(mut self, tools: &[&str]) -> Self {
        self.deny
            .extend(tools.iter().map(|tool| (*tool).to_string()));
        self
    }

    /// 这个工具名是否被允许。
    pub fn allows(&self, tool: &str) -> bool {
        if self
            .deny
            .iter()
            .any(|pattern| matches_pattern(pattern, tool))
        {
            return false;
        }
        match &self.allow {
            None => true,
            Some(allow) => allow.iter().any(|pattern| matches_pattern(pattern, tool)),
        }
    }

    /// 是否在 schema 层裁剪过（全量时 runner 不必额外解释拒绝原因）。
    pub fn is_unrestricted(&self) -> bool {
        self.allow.is_none() && self.deny.is_empty()
    }
}

/// 名字匹配：精确，或 `prefix*` 后缀通配。
fn matches_pattern(pattern: &str, name: &str) -> bool {
    if pattern == name {
        return true;
    }
    pattern
        .strip_suffix('*')
        .is_some_and(|prefix| name.starts_with(prefix))
}

/// 历史与规则注入策略。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContextPolicy {
    /// 最多带多少条历史消息（子 Agent 默认 0）。
    pub history_messages: usize,
    /// 历史正文预算（token 估算；0 = 不额外裁剪到 0，仍受内核硬上限保护）。
    pub history_tokens: u32,
    /// 是否注入工作区规则文件（AGENTS.md / CLAUDE.md 等）。
    pub include_rules: bool,
}

impl Default for ContextPolicy {
    fn default() -> Self {
        Self {
            history_messages: 40,
            history_tokens: 12_000,
            include_rules: true,
        }
    }
}

/// 一个 Agent 预设。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentProfile {
    /// 预设 id，也是默认 `agent_id`。
    pub id: String,
    pub name: String,
    pub description: String,
    pub system_prompt: String,
    /// `Some` 覆盖本次请求的模型；`None` 继续用 `agent.start.model_ref`。
    pub model: Option<ModelRef>,
    pub tool_filter: ToolFilter,
    pub permission: PermissionMode,
    /// 只有 true 的预设才会在 P1 注入 `spawn_agent / wait_agent / list_agents / send_message`。
    pub orchestrator: bool,
    pub limits: RunLimits,
    pub context: ContextPolicy,
}

impl AgentProfile {
    /// 工具是否在这个预设的 schema 里。
    pub fn allows_tool(&self, tool: &str) -> bool {
        self.tool_filter.allows(tool)
    }
}

/// 全部内置预设。顺序固定：`lead` 在首位，UI 直接按这个顺序展示。
pub fn builtin_profiles() -> Vec<AgentProfile> {
    let lead_prompt = "\
你是 AI IDE 的 Lead Agent。你的目标是把用户的目标拆成可执行步骤并真正落地。
你可以读写工作区、运行命令；需要探索大仓库时，先自己做最必要的读取，
不要为了「看起来忙」而反复扫描。写文件前先读目标文件；改完用最小验证确认。
回答用中文，先给结论，再给改动位置与验证结果。";

    let explore_prompt = "\
你是只读探索 Agent。你的任务是在仓库里找到与问题相关的文件、符号与调用链，
并把「文件 + 行号 + 一句话摘要」带回去。你不能写文件、不能运行命令。
不要猜测：每次结论都要有读到的代码作依据；找不到就明确说找不到。";

    let plan_prompt = "\
你是规划 Agent。你只读代码，不改文件。把目标拆成有依赖顺序的步骤，
标出每步要改的文件与验证方式；指出风险与需要用户确认的决策。
输出短而具体，不写泛泛而谈的「优化代码」。";

    let coder_prompt = "\
你是编码 Agent。你负责把明确的改动落到工作区：先读再改，改动尽量小，
保持现有风格与类型；改完运行最小验证。遇到需要产品决策的地方先停下来说明，
不要用大范围重写绕过问题。";

    let reviewer_prompt = "\
你是代码审查 Agent。你只读代码，可以用 `run_command` 跑只读的 git 命令看 diff。
优先找会出错的地方：边界、错误处理、并发、权限、资源释放、测试缺口。
每条意见给出文件与行为依据；没有证据的猜测不要写。";

    vec![
        AgentProfile {
            id: "lead".to_string(),
            name: "Lead".to_string(),
            description: "主 Agent：全量工具 + 编排，负责拆解与收尾".to_string(),
            system_prompt: lead_prompt.to_string(),
            model: None,
            tool_filter: ToolFilter::all(),
            permission: PermissionMode::Standard,
            orchestrator: true,
            limits: RunLimits::new(DEFAULT_MAX_ROUNDS, DEFAULT_MAX_STEPS),
            context: ContextPolicy::default(),
        },
        AgentProfile {
            id: "explore".to_string(),
            name: "Explore".to_string(),
            description: "只读探索：找文件、符号与调用链，只回摘要".to_string(),
            system_prompt: explore_prompt.to_string(),
            model: None,
            tool_filter: ToolFilter::only(&["read", "list", "grep"]),
            permission: PermissionMode::ReadOnly,
            orchestrator: false,
            limits: RunLimits::new(12, 24),
            context: ContextPolicy {
                history_messages: 0,
                ..ContextPolicy::default()
            },
        },
        AgentProfile {
            id: "plan".to_string(),
            name: "Plan".to_string(),
            description: "规划：只读代码，输出步骤、依赖与风险".to_string(),
            system_prompt: plan_prompt.to_string(),
            model: None,
            tool_filter: ToolFilter::only(&["read", "list", "grep", "todo_write"]),
            permission: PermissionMode::ReadOnly,
            orchestrator: false,
            limits: RunLimits::new(12, 24),
            context: ContextPolicy {
                history_messages: 0,
                ..ContextPolicy::default()
            },
        },
        AgentProfile {
            id: "coder".to_string(),
            name: "Coder".to_string(),
            description: "编码：读写 + 命令，按最小改动落地".to_string(),
            system_prompt: coder_prompt.to_string(),
            model: None,
            tool_filter: ToolFilter::only(&[
                "read",
                "list",
                "grep",
                "write",
                "edit",
                "create",
                "apply_diff",
                "run_command",
            ]),
            permission: PermissionMode::Standard,
            orchestrator: false,
            limits: RunLimits::new(DEFAULT_MAX_ROUNDS, DEFAULT_MAX_STEPS),
            context: ContextPolicy {
                history_messages: 20,
                ..ContextPolicy::default()
            },
        },
        AgentProfile {
            id: "reviewer".to_string(),
            name: "Reviewer".to_string(),
            description: "审查：只读 + 只读 git 命令，逐条给证据".to_string(),
            system_prompt: reviewer_prompt.to_string(),
            model: None,
            tool_filter: ToolFilter::only(&["read", "list", "grep", "run_command"]),
            permission: PermissionMode::Standard,
            orchestrator: false,
            limits: RunLimits::new(16, 32),
            context: ContextPolicy {
                history_messages: 20,
                ..ContextPolicy::default()
            },
        },
    ]
}

/// 按 id 取预设；未知 id 返回 `None`（调用方回 4101）。
pub fn profile(id: &str) -> Option<AgentProfile> {
    builtin_profiles()
        .into_iter()
        .find(|profile| profile.id == id)
}

/// 默认预设（`agent.start` 未带 `profile_id` 时）。
pub fn default_profile() -> AgentProfile {
    profile("lead").expect("内置 lead 预设必须存在")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn five_builtin_profiles_are_stable() {
        let ids: Vec<String> = builtin_profiles().into_iter().map(|p| p.id).collect();
        assert_eq!(ids, ["lead", "explore", "plan", "coder", "reviewer"]);
        assert!(default_profile().orchestrator);
        assert_eq!(profile("nope"), None);
    }

    #[test]
    fn read_only_presets_have_no_write_tools() {
        for id in ["explore", "plan"] {
            let profile = profile(id).expect("预设存在");
            for tool in ["write", "edit", "create", "apply_diff", "run_command"] {
                assert!(!profile.allows_tool(tool), "{id} 不应允许写类工具 {tool}");
            }
            assert!(profile.allows_tool("read"));
            assert!(!profile.allows_tool("spawn_agent"), "{id} 不应能派生");
            assert_eq!(profile.permission, PermissionMode::ReadOnly);
        }
        assert!(profile("plan").expect("plan").allows_tool("todo_write"));
        assert!(!profile("explore")
            .expect("explore")
            .allows_tool("todo_write"));
    }

    #[test]
    fn filter_supports_exact_suffix_wildcard_and_deny_priority() {
        let filter = ToolFilter::only(&["read", "mcp__github__*", "plugin__foo__*"])
            .deny(&["mcp__github__delete_*"]);
        assert!(filter.allows("read"));
        assert!(filter.allows("mcp__github__list_issues"));
        assert!(!filter.allows("mcp__github__delete_issue"));
        assert!(filter.allows("plugin__foo__bar"));
        assert!(!filter.allows("write"));
        assert!(!filter.is_unrestricted());
        assert!(ToolFilter::all().is_unrestricted());
        assert!(!ToolFilter::only(&[]).allows("read"));
    }

    #[test]
    fn profiles_carry_prompt_and_limits() {
        let lead = default_profile();
        assert!(lead.system_prompt.contains("Lead"));
        assert_eq!(lead.limits.max_rounds, DEFAULT_MAX_ROUNDS);
        assert_eq!(lead.limits.max_steps, DEFAULT_MAX_STEPS);
        assert_eq!(
            profile("explore")
                .expect("explore")
                .context
                .history_messages,
            0
        );
    }
}
