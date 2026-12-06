//! 领域模型：会话、消息，以及 JSON 列的编解码。

use std::time::{SystemTime, UNIX_EPOCH};

use ai_ide_protocol::{
    AgentArtifact, AgentRunStatus, AgentTask, ChatAttachment, ChatMessage, ChatRole, ChatToolCall,
    ModelRef,
};
use serde::{Deserialize, Serialize};

use crate::{Result, StoreError};

/// 单次导出 / 分叉允许携带的消息条数上限。
///
/// 与 [`crate::repo::message`] 里的查询上限同量级：超过这个量的会话已经不是
/// 「导出一份存档」而是「搬库」，需要流式实现，不能靠一次性读进内存硬扛。
pub const MAX_FORK_MESSAGES: i64 = 10_000;

/// fork 的结果：新会话 + 已重映射 id 的消息（按时间正序）。
#[derive(Debug, Clone)]
pub struct ForkOutcome {
    pub session: Session,
    pub messages: Vec<Message>,
}

/// 全库统一的时间口径：Unix 毫秒。
pub fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as i64)
        .unwrap_or(0)
}

// ---------------------------------------------------------------------------
// 会话
// ---------------------------------------------------------------------------

/// 一条会话（`session` 表）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    /// UUID v4。
    pub id: String,
    pub title: String,
    /// 会话绑定的工作区绝对路径；跨工作区会话为 `None`。
    pub workspace_path: Option<String>,
    /// 会话默认模型（对应 docs/04 §4.3 的 `model_ref`）。
    pub model_ref: Option<ModelRef>,
    /// Unix 毫秒。
    pub created_at: i64,
    /// Unix 毫秒；追加消息与会话改名都会推进。
    pub updated_at: i64,
}

/// 新建会话的入参。
#[derive(Debug, Clone)]
pub struct NewSession {
    pub title: String,
    pub workspace_path: Option<String>,
    pub model_ref: Option<ModelRef>,
    /// 显式指定创建时间（测试造数据用）；`None` 表示取 [`now_millis`]。
    pub created_at: Option<i64>,
}

impl NewSession {
    /// 以标题创建入参。
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            workspace_path: None,
            model_ref: None,
            created_at: None,
        }
    }

    /// 绑定工作区路径。
    pub fn with_workspace_path(mut self, workspace_path: impl Into<String>) -> Self {
        self.workspace_path = Some(workspace_path.into());
        self
    }

    /// 指定会话默认模型。
    pub fn with_model_ref(mut self, model_ref: ModelRef) -> Self {
        self.model_ref = Some(model_ref);
        self
    }

    /// 指定创建时间（Unix 毫秒）。
    pub fn with_created_at(mut self, created_at: i64) -> Self {
        self.created_at = Some(created_at);
        self
    }
}

/// 会话列表查询条件。
#[derive(Debug, Clone, Copy)]
pub struct SessionQuery<'a> {
    /// 只列指定工作区的会话；`None` 表示不过滤。
    pub workspace_path: Option<&'a str>,
    /// 关键词：同时匹配**标题**与**该会话的消息正文**（大小写不敏感的子串）。
    /// `None` 表示不过滤。匹配与分页都在 SQL 里做，`total` 因此是过滤后的真值。
    pub keyword: Option<&'a str>,
    /// 返回条数上限（内部会夹到 1..=500）。
    pub limit: i64,
    pub offset: i64,
}

impl Default for SessionQuery<'_> {
    fn default() -> Self {
        Self {
            workspace_path: None,
            keyword: None,
            limit: 50,
            offset: 0,
        }
    }
}

impl<'a> SessionQuery<'a> {
    /// 限定某个工作区。
    pub fn workspace(workspace_path: &'a str) -> Self {
        Self {
            workspace_path: Some(workspace_path),
            ..Self::default()
        }
    }

    /// 设置返回条数上限。
    pub fn with_limit(mut self, limit: i64) -> Self {
        self.limit = limit;
        self
    }

    /// 设置偏移量。
    pub fn with_offset(mut self, offset: i64) -> Self {
        self.offset = offset;
        self
    }

    /// 设置关键词（标题 + 消息正文）。
    pub fn with_keyword(mut self, keyword: &'a str) -> Self {
        self.keyword = Some(keyword);
        self
    }
}

// ---------------------------------------------------------------------------
// 消息
// ---------------------------------------------------------------------------

/// 一条消息（`message` 表）。
#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    /// UUID v4。
    pub id: String,
    pub session_id: String,
    /// 父消息 id（编辑重发 / 分支链），暂允许为空。
    pub parent_id: Option<String>,
    pub role: ChatRole,
    /// 文本内容；纯工具调用消息可能为空串。
    pub content: String,
    pub attachments: Vec<ChatAttachment>,
    /// 助手消息携带的工具调用。
    pub tool_calls: Vec<ChatToolCall>,
    /// `role = tool` 时指向被回应的调用 id。
    pub tool_call_id: Option<String>,
    /// 产生该消息时使用的模型。
    pub model_ref: Option<ModelRef>,
    /// 上游用量（`llm.usage` 事件体），原样 JSON 保存。
    pub usage: Option<serde_json::Value>,
    /// 产生该消息的 Agent 实例；普通对话为空。
    pub agent_id: Option<String>,
    /// 归属运行；普通对话与分叉后为空。
    pub run_id: Option<String>,
    /// 是否为子 Agent 的中间消息（历史装配只取 false）。
    pub is_subagent: bool,
    /// Unix 毫秒。
    pub created_at: i64,
}

impl Message {
    /// 转回协议层 DTO，供上下文组装（M3/M5 后续切片）直接复用。
    pub fn to_chat_message(&self) -> ChatMessage {
        ChatMessage {
            role: self.role,
            content: self.content.clone(),
            attachments: self.attachments.clone(),
            tool_calls: self.tool_calls.clone(),
            tool_call_id: self.tool_call_id.clone(),
        }
    }
}

/// 追加消息的入参。
#[derive(Debug, Clone)]
pub struct NewMessage {
    pub session_id: String,
    pub parent_id: Option<String>,
    pub role: ChatRole,
    pub content: String,
    pub attachments: Vec<ChatAttachment>,
    pub tool_calls: Vec<ChatToolCall>,
    pub tool_call_id: Option<String>,
    pub model_ref: Option<ModelRef>,
    pub usage: Option<serde_json::Value>,
    /// 产生该消息的 Agent 实例；普通对话留空。
    pub agent_id: Option<String>,
    /// 归属运行；普通对话留空。
    pub run_id: Option<String>,
    /// 是否为子 Agent 的中间消息。
    pub is_subagent: bool,
    /// 显式指定创建时间（测试造数据用）；`None` 表示取 [`now_millis`]。
    pub created_at: Option<i64>,
}

impl NewMessage {
    fn base(session_id: impl Into<String>, role: ChatRole, content: impl Into<String>) -> Self {
        Self {
            session_id: session_id.into(),
            parent_id: None,
            role,
            content: content.into(),
            attachments: Vec::new(),
            tool_calls: Vec::new(),
            tool_call_id: None,
            model_ref: None,
            usage: None,
            agent_id: None,
            run_id: None,
            is_subagent: false,
            created_at: None,
        }
    }

    /// 用户消息。
    pub fn user(session_id: impl Into<String>, content: impl Into<String>) -> Self {
        Self::base(session_id, ChatRole::User, content)
    }

    /// 助手消息。
    pub fn assistant(session_id: impl Into<String>, content: impl Into<String>) -> Self {
        Self::base(session_id, ChatRole::Assistant, content)
    }

    /// 系统消息。
    pub fn system(session_id: impl Into<String>, content: impl Into<String>) -> Self {
        Self::base(session_id, ChatRole::System, content)
    }

    /// 工具结果消息。
    pub fn tool(
        session_id: impl Into<String>,
        tool_call_id: impl Into<String>,
        content: impl Into<String>,
    ) -> Self {
        let mut message = Self::base(session_id, ChatRole::Tool, content);
        message.tool_call_id = Some(tool_call_id.into());
        message
    }

    /// 从协议层 DTO 构造（对话面板回写历史时用）。
    pub fn from_chat(session_id: impl Into<String>, message: &ChatMessage) -> Self {
        let mut new = Self::base(session_id, message.role, message.content.clone());
        new.attachments = message.attachments.clone();
        new.tool_calls = message.tool_calls.clone();
        new.tool_call_id = message.tool_call_id.clone();
        new
    }

    /// 设置父消息。
    pub fn with_parent(mut self, parent_id: impl Into<String>) -> Self {
        self.parent_id = Some(parent_id.into());
        self
    }

    /// 设置附件列表。
    pub fn with_attachments(mut self, attachments: Vec<ChatAttachment>) -> Self {
        self.attachments = attachments;
        self
    }

    /// 设置工具调用列表。
    pub fn with_tool_calls(mut self, tool_calls: Vec<ChatToolCall>) -> Self {
        self.tool_calls = tool_calls;
        self
    }

    /// 设置产生该消息的模型。
    pub fn with_model_ref(mut self, model_ref: ModelRef) -> Self {
        self.model_ref = Some(model_ref);
        self
    }

    /// 设置用量 JSON。
    pub fn with_usage(mut self, usage: serde_json::Value) -> Self {
        self.usage = Some(usage);
        self
    }

    /// 标记消息的 Agent 归属。
    pub fn with_agent(
        mut self,
        agent_id: impl Into<String>,
        run_id: impl Into<String>,
        is_subagent: bool,
    ) -> Self {
        self.agent_id = Some(agent_id.into());
        self.run_id = Some(run_id.into());
        self.is_subagent = is_subagent;
        self
    }

    /// 指定创建时间（Unix 毫秒）。
    pub fn with_created_at(mut self, created_at: i64) -> Self {
        self.created_at = Some(created_at);
        self
    }
}

// ---------------------------------------------------------------------------
// Agent 运行
// ---------------------------------------------------------------------------

/// 一次 Agent 运行（`agent_run` 表）。
#[derive(Debug, Clone, PartialEq)]
pub struct AgentRun {
    pub id: String,
    pub parent_run_id: Option<String>,
    /// 关联的长期目标（P5-02 goal 聚合）。
    pub goal_id: Option<String>,
    pub session_id: String,
    pub workspace_path: Option<String>,
    pub agent_id: String,
    pub profile_id: String,
    pub status: AgentRunStatus,
    pub goal: String,
    pub summary: Option<String>,
    pub steps: u32,
    pub usage: Option<serde_json::Value>,
    pub artifacts: Vec<AgentArtifact>,
    pub plan: Vec<AgentTask>,
    pub created_at: i64,
    pub finished_at: Option<i64>,
}

/// 新建运行的入参。
#[derive(Debug, Clone)]
pub struct NewAgentRun {
    /// 显式 id（内核的 run_id 必须与这里一致，否则 `agent.stop` 指不到库里的行）。
    pub id: Option<String>,
    pub parent_run_id: Option<String>,
    pub goal_id: Option<String>,
    pub session_id: String,
    pub workspace_path: Option<String>,
    pub agent_id: String,
    pub profile_id: String,
    pub goal: String,
    pub created_at: Option<i64>,
}

impl NewAgentRun {
    pub fn new(
        session_id: impl Into<String>,
        agent_id: impl Into<String>,
        profile_id: impl Into<String>,
        goal: impl Into<String>,
    ) -> Self {
        Self {
            id: None,
            parent_run_id: None,
            goal_id: None,
            session_id: session_id.into(),
            workspace_path: None,
            agent_id: agent_id.into(),
            profile_id: profile_id.into(),
            goal: goal.into(),
            created_at: None,
        }
    }

    /// 指定 id；内核把 `agent.start` 生成的 run_id 传进来。
    pub fn with_id(mut self, id: impl Into<String>) -> Self {
        self.id = Some(id.into());
        self
    }

    pub fn with_parent(mut self, parent_run_id: impl Into<String>) -> Self {
        self.parent_run_id = Some(parent_run_id.into());
        self
    }

    pub fn with_goal_id(mut self, goal_id: impl Into<String>) -> Self {
        self.goal_id = Some(goal_id.into());
        self
    }

    pub fn with_workspace_path(mut self, workspace_path: impl Into<String>) -> Self {
        self.workspace_path = Some(workspace_path.into());
        self
    }

    pub fn with_created_at(mut self, created_at: i64) -> Self {
        self.created_at = Some(created_at);
        self
    }
}

/// 运行状态 → 库里的字符串。
pub fn status_to_str(status: AgentRunStatus) -> &'static str {
    match status {
        AgentRunStatus::Completed => "completed",
        AgentRunStatus::Failed => "failed",
        AgentRunStatus::Cancelled => "cancelled",
        AgentRunStatus::Running => "running",
        AgentRunStatus::Interrupted => "interrupted",
    }
}

/// 库里的字符串 → 运行状态；未知值按 `Failed` 处理（宁可显示失败也不假装在跑）。
pub fn status_from_str(value: &str) -> AgentRunStatus {
    match value {
        "completed" => AgentRunStatus::Completed,
        "cancelled" => AgentRunStatus::Cancelled,
        "running" => AgentRunStatus::Running,
        "interrupted" => AgentRunStatus::Interrupted,
        _ => AgentRunStatus::Failed,
    }
}

// ---------------------------------------------------------------------------
// 审计
// ---------------------------------------------------------------------------

/// 审计事件种类。
///
/// 用 `&str` 常量而不是 `enum`：审计表只增不改，新增一种事件不该让老版本
/// 客户端反序列化失败，也不该逼着老库做一次数据迁移。
pub mod audit_kind {
    /// 会话创建。
    pub const SESSION_CREATED: &str = "session.created";
    /// 会话改名 / 改默认模型。
    pub const SESSION_UPDATED: &str = "session.updated";
    /// 会话删除。
    pub const SESSION_DELETED: &str = "session.deleted";
    /// 会话导出。
    pub const SESSION_EXPORTED: &str = "session.exported";
    /// 会话分叉。
    pub const SESSION_FORKED: &str = "session.forked";
    /// 建立检查点（快照一组文件）。
    pub const CHECKPOINT_CREATED: &str = "checkpoint.created";
    /// 回滚到检查点。
    pub const CHECKPOINT_RESTORED: &str = "checkpoint.restored";
    /// 删除检查点。
    pub const CHECKPOINT_DELETED: &str = "checkpoint.deleted";
    /// 插件向宿主发起一次反向调用（P3.5 读侧宿主能力）。
    ///
    /// 每一次 `host/*` 都记一行，包括被拒（能力/路径）与配额超限——审计要能
    /// 回答「这个插件试过什么」，而不只是「它成功读了什么」。
    pub const PLUGIN_HOST_CALL: &str = "plugin.host_call";
    /// 插件能力位变更（P4 切片四）：`plugin.grant` / `plugin.revoke` 各落一行。
    ///
    /// 能力面的每一次开 / 关都要能回答「谁在什么时候把 `fs.write` 给了这个插件」。
    /// 只记成功的变更不够——一次被拒的撤销同样是值得留痕的意图。
    pub const PLUGIN_CAPABILITY_CHANGED: &str = "plugin.capability_changed";
    /// 通过 `plugin.call` 网关发起的一次工具调用（P4 切片四）。
    ///
    /// 与 [`PLUGIN_HOST_CALL`] 的区别是**方向**：这条是外面的调用进来（模型 /
    /// 外壳 → 插件工具），那条是插件向外要能力（插件 → 宿主）。
    pub const PLUGIN_CALL: &str = "plugin.call";
    /// 通过 `plugin.command` 网关发起的一次命令执行（P5 切片二）。
    ///
    /// 与 [`PLUGIN_CALL`] 分开记：命令是**用户显式触发**的（命令面板 / 协议调用方），
    /// 排查时「这条命令是谁按的、批没批、路径过没过」和「模型调了个工具」是两条线，
    /// 混成一个 kind 就只能靠 `target` 猜。
    pub const PLUGIN_COMMAND: &str = "plugin.command";
    /// 插件进程生命周期（P4 切片四）：`plugin.load` / `unload` / `reload`。
    pub const PLUGIN_LIFECYCLE: &str = "plugin.lifecycle";
    /// Agent 工具 hook 拒绝/失败（P3 epic）。
    pub const AGENT_HOOK: &str = "agent.hook";
}

/// 审计事件的发起方。
pub mod audit_actor {
    /// 内核自身（协议请求驱动）。
    pub const CORE: &str = "core";
    /// 用户显式操作。
    pub const USER: &str = "user";
    /// Agent / 模型侧发起。
    pub const AGENT: &str = "agent";
    /// 插件进程发起（隔离进程，与内核/用户/Agent 都不能混为一谈）。
    pub const PLUGIN: &str = "plugin";
}

/// 一条已落库的审计事件。
///
/// `detail` 在读取时已再次脱敏（见 [`crate::redact`]）：老版本写入的行、被手工
/// 改过的库，都不能经由查询接口把密钥带出去。
#[derive(Debug, Clone, PartialEq)]
pub struct AuditEvent {
    /// 自增主键，也是翻页排序的稳定依据。
    pub id: i64,
    /// 事件种类，见 [`audit_kind`]。
    pub kind: String,
    /// 关联会话；跨会话事件为空。
    pub session_id: Option<String>,
    /// 发起方，见 [`audit_actor`]。
    pub actor: String,
    /// 人可读摘要（读取时已脱敏）。
    pub summary: String,
    /// 结构化补充信息（读取时已脱敏）。
    pub detail: serde_json::Value,
    /// 事件时刻（Unix 毫秒）。
    pub created_at: i64,
}

/// 待写入的审计事件。
///
/// 构造时**不做**脱敏，脱敏统一在 [`Store::record_audit`] 里做——少一个入口就少
/// 一处能忘。
#[derive(Debug, Clone, PartialEq)]
pub struct NewAuditEvent {
    pub kind: String,
    pub session_id: Option<String>,
    pub actor: String,
    pub summary: String,
    pub detail: serde_json::Value,
    pub created_at: Option<i64>,
}

impl NewAuditEvent {
    /// 以「内核」身份构造。
    pub fn core(kind: impl Into<String>, summary: impl Into<String>) -> Self {
        Self::by(audit_actor::CORE, kind, summary)
    }

    /// 以指定身份构造。
    pub fn by(
        actor: impl Into<String>,
        kind: impl Into<String>,
        summary: impl Into<String>,
    ) -> Self {
        Self {
            kind: kind.into(),
            session_id: None,
            actor: actor.into(),
            summary: summary.into(),
            detail: serde_json::Value::Null,
            created_at: None,
        }
    }

    /// 关联到某个会话。
    pub fn with_session(mut self, session_id: impl Into<String>) -> Self {
        self.session_id = Some(session_id.into());
        self
    }

    /// 附带结构化明细；必须是 JSON 对象（数组 / 标量在这里就被拍平成对象，
    /// 免得查询侧还要处理三种形态）。
    pub fn with_detail(mut self, detail: serde_json::Value) -> Self {
        self.detail = match detail {
            serde_json::Value::Object(_) => detail,
            serde_json::Value::Null => serde_json::Value::Null,
            other => serde_json::json!({ "value": other }),
        };
        self
    }

    /// 指定事件时刻（Unix 毫秒），缺省取当前时间。
    pub fn with_created_at(mut self, created_at: i64) -> Self {
        self.created_at = Some(created_at);
        self
    }
}

/// 审计查询过滤条件（不含分页）。
#[derive(Debug, Clone, Copy, Default)]
pub struct AuditFilter<'a> {
    /// 只看某个会话的事件。
    pub session_id: Option<&'a str>,
    /// 只看某种事件。
    pub kind: Option<&'a str>,
    /// 起始时刻（含，Unix 毫秒）。
    pub since_ms: Option<i64>,
    /// 结束时刻（含，Unix 毫秒）。
    pub until_ms: Option<i64>,
}

/// 审计查询条件（过滤 + 分页）。
#[derive(Debug, Clone, Copy, Default)]
pub struct AuditQuery<'a> {
    pub filter: AuditFilter<'a>,
    /// 返回条数上限（内部会夹到 1..=500）。
    pub limit: i64,
    pub offset: i64,
}

impl<'a> AuditQuery<'a> {
    /// 空条件，默认取最近 50 条。
    pub fn new() -> Self {
        Self {
            filter: AuditFilter::default(),
            limit: 50,
            offset: 0,
        }
    }

    /// 限定会话。
    pub fn session(mut self, session_id: &'a str) -> Self {
        self.filter.session_id = Some(session_id);
        self
    }

    /// 限定事件种类。
    pub fn kind(mut self, kind: &'a str) -> Self {
        self.filter.kind = Some(kind);
        self
    }

    /// 起始时刻（含）。
    pub fn since(mut self, since_ms: i64) -> Self {
        self.filter.since_ms = Some(since_ms);
        self
    }

    /// 结束时刻（含）。
    pub fn until(mut self, until_ms: i64) -> Self {
        self.filter.until_ms = Some(until_ms);
        self
    }

    /// 设置返回条数上限。
    pub fn with_limit(mut self, limit: i64) -> Self {
        self.limit = limit;
        self
    }

    /// 设置偏移量。
    pub fn with_offset(mut self, offset: i64) -> Self {
        self.offset = offset;
        self
    }
}

// ---------------------------------------------------------------------------
// 列编解码（`content_json` / `*_json`）
// ---------------------------------------------------------------------------

/// `content_json` 列的载荷：文本 + 附件。
#[derive(Debug, Serialize, Deserialize)]
struct ContentPayload {
    content: String,
    #[serde(default)]
    attachments: Vec<ChatAttachment>,
}

/// 编码 `content_json`。
pub(crate) fn encode_content(content: &str, attachments: &[ChatAttachment]) -> Result<String> {
    let payload = ContentPayload {
        content: content.to_string(),
        attachments: attachments.to_vec(),
    };
    Ok(serde_json::to_string(&payload)?)
}

/// 解码 `content_json`：返回 (文本, 附件)。
pub(crate) fn decode_content(raw: &str) -> Result<(String, Vec<ChatAttachment>)> {
    let payload: ContentPayload = serde_json::from_str(raw)?;
    Ok((payload.content, payload.attachments))
}

/// 编码可空的 `model_ref_json`。
pub(crate) fn encode_model_ref(model_ref: &Option<ModelRef>) -> Result<Option<String>> {
    match model_ref {
        Some(model_ref) => Ok(Some(serde_json::to_string(model_ref)?)),
        None => Ok(None),
    }
}

/// 解码可空的 `model_ref_json`。
pub(crate) fn decode_model_ref(raw: Option<String>) -> Result<Option<ModelRef>> {
    match raw {
        Some(raw) => Ok(Some(serde_json::from_str(&raw)?)),
        None => Ok(None),
    }
}

/// 编码可空的 `usage_json`。
pub(crate) fn encode_usage(usage: &Option<serde_json::Value>) -> Result<Option<String>> {
    match usage {
        Some(usage) => Ok(Some(serde_json::to_string(usage)?)),
        None => Ok(None),
    }
}

/// 解码可空的 `usage_json`。
pub(crate) fn decode_usage(raw: Option<String>) -> Result<Option<serde_json::Value>> {
    match raw {
        Some(raw) => Ok(Some(serde_json::from_str(&raw)?)),
        None => Ok(None),
    }
}

/// `message.role` 列取值。
pub(crate) fn role_to_str(role: ChatRole) -> &'static str {
    match role {
        ChatRole::System => "system",
        ChatRole::User => "user",
        ChatRole::Assistant => "assistant",
        ChatRole::Tool => "tool",
    }
}

/// 解析 `message.role` 列取值。
pub(crate) fn role_from_str(raw: &str) -> Result<ChatRole> {
    match raw {
        "system" => Ok(ChatRole::System),
        "user" => Ok(ChatRole::User),
        "assistant" => Ok(ChatRole::Assistant),
        "tool" => Ok(ChatRole::Tool),
        other => Err(StoreError::InvalidRole(other.to_string())),
    }
}

// ---------------------------------------------------------------------------
// 权限规则
// ---------------------------------------------------------------------------

/// 一条免问规则（`permission_rule` 表），对应 `docs/02` §6.2 的同名表。
///
/// `id` 是**范围键**本身（`command:cargo` / `path:edit:src` / `tool:foo`），
/// 不是随机 UUID：重启后要把它原样灌回闸门，粒度必须逐字一致。
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct PermissionRule {
    /// 范围键，兼作主键。
    pub id: String,
    /// 工具名（`run_command` / `edit` / …）。
    pub tool_pattern: String,
    /// 生效范围：工作区绝对路径或 `global`。
    pub scope: String,
    /// 裁决结果，当前只有 `allow`。
    pub policy: String,
    /// Unix 毫秒。
    pub created_at: i64,
}

impl PermissionRule {
    /// 规则是否跨工作区生效。
    pub fn is_global(&self) -> bool {
        self.scope == "global"
    }
}

/// 写入一条免问规则的入参（字段借用，省一次分配）。
#[derive(Debug, Clone, Copy)]
pub struct NewPermissionRule<'a> {
    pub id: &'a str,
    pub tool_pattern: &'a str,
    pub scope: &'a str,
    pub policy: &'a str,
    /// 显式指定创建时间（测试造数据用）；`None` 表示取 [`now_millis`]。
    pub created_at: Option<i64>,
}

impl<'a> NewPermissionRule<'a> {
    /// 以范围键与工具名构造，策略默认 `allow`。
    pub fn allow(id: &'a str, tool_pattern: &'a str, scope: &'a str) -> Self {
        Self {
            id,
            tool_pattern,
            scope,
            policy: "allow",
            created_at: None,
        }
    }
}

// ---------------------------------------------------------------------------
// 插件账本
// ---------------------------------------------------------------------------

/// 插件生命周期状态取值（`plugin.status` 列）。
///
/// 用常量模块而不是枚举：这一列的值会落库，读到未知值（降级安装、旧版本残留）
/// 时应当照原样展示，而不是在反序列化处直接炸掉。P1 只会写入前两档。
pub mod plugin_status {
    /// 已安装且能力齐备（P1 安装成功即此态，因为 P1 从不加载）。
    pub const INSTALLED: &str = "installed";
    /// 已装但能力有新增未授权：P2 起进程前必须让用户重新点一次（docs/14 §5.4）。
    pub const NEEDS_GRANT: &str = "needs_grant";
    /// 已加载运行（P2 使用）。
    pub const READY: &str = "ready";
    /// 曾崩溃，等待用户决定是否重启（P2 使用）。
    pub const CRASHED: &str = "crashed";
}

/// 一行插件账本（`plugin` 表）。
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct PluginRecord {
    /// 清单 id，兼作主键与安装目录名。
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: Option<String>,
    /// 清单声明的宿主 API 版本。
    pub plugin_api: String,
    /// 归一化后的包内相对入口。
    pub main: String,
    /// 安装后的绝对目录。
    pub install_dir: String,
    /// 归一化清单全量 JSON。
    pub manifest_json: String,
    /// 能力列表 JSON（数组）。
    pub capabilities_json: String,
    /// 命令列表 JSON（数组）。
    pub commands_json: String,
    /// 事件订阅 JSON（数组）。
    pub subscriptions_json: String,
    /// 工具数量（列表页免解析 manifest）。
    pub tool_count: i64,
    /// 见 [`plugin_status`]。
    pub status: String,
    pub last_error: Option<String>,
    pub restarts: i64,
    pub installed_at: i64,
    pub updated_at: i64,
}

impl PluginRecord {
    /// 是否处于「装了但不能跑」的状态：需要用户补授权。
    pub fn needs_grant(&self) -> bool {
        self.status == plugin_status::NEEDS_GRANT
    }

    /// 是否在运行（P2 才有意义；P1 恒为 false）。
    pub fn is_ready(&self) -> bool {
        self.status == plugin_status::READY
    }
}

/// 写入/更新插件的入参。
#[derive(Debug, Clone, Copy)]
pub struct NewPlugin<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub version: &'a str,
    pub description: Option<&'a str>,
    pub plugin_api: &'a str,
    pub main: &'a str,
    pub install_dir: &'a str,
    pub manifest_json: &'a str,
    pub capabilities_json: &'a str,
    pub commands_json: &'a str,
    pub subscriptions_json: &'a str,
    pub tool_count: i64,
    /// 见 [`plugin_status`]。
    pub status: &'a str,
    /// 显式指定安装时间（测试造数据用）；`None` 表示取 [`now_millis`]。
    pub installed_at: Option<i64>,
}

/// 一行能力授权（`plugin_capability` 表）。
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct PluginCapability {
    pub plugin_id: String,
    pub capability: String,
    /// SQLite 没有布尔类型，1/0 落地，读出来再转。
    pub granted: i64,
    pub granted_at: Option<i64>,
}

impl PluginCapability {
    pub fn is_granted(&self) -> bool {
        self.granted != 0
    }
}

/// 写入一条能力申请的入参。
#[derive(Debug, Clone, Copy)]
pub struct NewPluginCapability<'a> {
    pub plugin_id: &'a str,
    pub capability: &'a str,
    pub granted: bool,
    /// 授权时间（Unix 毫秒）；未授权传 `None`。
    pub granted_at: Option<i64>,
}

/// 一个长期目标（P4-01）。首版只持久化，不自动续跑。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Goal {
    pub id: String,
    pub title: String,
    pub objective: String,
    /// `active` / `paused` / `completed` / `blocked`
    pub status: String,
    pub session_id: Option<String>,
    pub workspace_path: Option<String>,
    pub max_rounds: i64,
    pub rounds: i64,
    /// 总步数预算；0 表示不限。
    pub max_steps: i64,
    pub steps_used: i64,
    /// 总 token 预算；0 表示不限。
    pub token_budget: i64,
    pub tokens_used: i64,
    /// 费用预算（微美元）；0 表示不限。
    pub cost_budget_micros: i64,
    pub cost_used_micros: i64,
    pub last_run_id: Option<String>,
    /// 启动该目标时使用的 `agent.start` 参数 JSON（P4-01 重启恢复）。
    pub launch_json: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

/// 新建目标的入参。
#[derive(Debug, Clone)]
pub struct NewGoal {
    pub title: String,
    pub objective: String,
    pub session_id: Option<String>,
    pub workspace_path: Option<String>,
    pub max_rounds: i64,
    pub max_steps: i64,
    pub token_budget: i64,
    pub cost_budget_micros: i64,
}

/// 目标的可选更新。
#[derive(Debug, Clone, Default)]
pub struct GoalPatch {
    pub title: Option<String>,
    pub objective: Option<String>,
    pub status: Option<String>,
    pub max_rounds: Option<i64>,
    pub max_steps: Option<i64>,
    pub token_budget: Option<i64>,
    pub cost_budget_micros: Option<i64>,
}

/// 一个目标定时任务（P4-03 第一刀：固定间隔）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Schedule {
    pub id: String,
    pub goal_id: String,
    pub title: String,
    pub interval_seconds: i64,
    pub enabled: bool,
    pub next_run_at: i64,
    pub last_run_at: Option<i64>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone)]
pub struct NewSchedule {
    pub goal_id: String,
    pub title: String,
    pub interval_seconds: i64,
    pub next_run_at: i64,
}

#[derive(Debug, Clone, Default)]
pub struct SchedulePatch {
    pub title: Option<String>,
    pub interval_seconds: Option<i64>,
    pub enabled: Option<bool>,
    pub next_run_at: Option<i64>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn role_round_trip_covers_all_variants() {
        for role in [
            ChatRole::System,
            ChatRole::User,
            ChatRole::Assistant,
            ChatRole::Tool,
        ] {
            assert_eq!(role_from_str(role_to_str(role)).unwrap(), role);
        }
    }

    #[test]
    fn unknown_role_is_rejected() {
        let err = role_from_str("wizard").unwrap_err();
        assert!(matches!(err, StoreError::InvalidRole(raw) if raw == "wizard"));
    }

    #[test]
    fn content_payload_round_trip_keeps_attachments() {
        let attachments = vec![ChatAttachment {
            kind: "file".into(),
            path: "src/lib.rs".into(),
        }];
        let raw = encode_content("看下这个文件", &attachments).unwrap();
        let (content, decoded) = decode_content(&raw).unwrap();
        assert_eq!(content, "看下这个文件");
        assert_eq!(decoded, attachments);
    }

    #[test]
    fn content_payload_without_attachments_field_is_tolerated() {
        let (content, attachments) = decode_content(r#"{"content":"hi"}"#).unwrap();
        assert_eq!(content, "hi");
        assert!(attachments.is_empty());
    }

    #[test]
    fn broken_json_column_reports_json_error() {
        let err = decode_content("{oops").unwrap_err();
        assert!(matches!(err, StoreError::Json(_)));
        let err = decode_model_ref(Some("{oops".into())).unwrap_err();
        assert!(matches!(err, StoreError::Json(_)));
    }

    #[test]
    fn model_ref_and_usage_round_trip() {
        let model_ref = ModelRef {
            provider_id: "p1".into(),
            model_id: "m1".into(),
        };
        let raw = encode_model_ref(&Some(model_ref.clone())).unwrap();
        assert_eq!(decode_model_ref(raw).unwrap(), Some(model_ref));
        assert!(decode_model_ref(None).unwrap().is_none());

        let usage = serde_json::json!({ "total_tokens": 15 });
        let raw = encode_usage(&Some(usage.clone())).unwrap();
        assert_eq!(decode_usage(raw).unwrap(), Some(usage));
        assert!(decode_usage(None).unwrap().is_none());
    }

    #[test]
    fn now_millis_is_positive_and_monotonic_enough() {
        let first = now_millis();
        let second = now_millis();
        assert!(first > 1_700_000_000_000, "时间戳应为 2023 年之后");
        assert!(second >= first);
    }
}
