//! `agent.*` 三个方法的处理器（M4 第四切片）。
//!
//! 这一层是「协议面」与「闭环内核」之间的接线板：把 [`ai_ide_agent`] 的循环、
//! 工具注册表与权限闸门，接到 [`ai_ide_llm`] 的模型流上，再把结果翻成协议里的
//! `agent.approval_required` / `agent.finished` 两条通知。
//!
//! ## 三条时序约定
//!
//! 1. **先回 `{run_id}` 再开跑**：与 `llm.chat_stream` 同口径——UI 的「运行」不该等
//!    首字节；`agent.stop` / `agent.decide` 也才有东西可指。因此处理器拿到请求后
//!    立刻 `respond`，随后 `spawn` 一个独立任务跑循环。这条任务不在 `run()` 的
//!    在途集合里，进程退出时由 [`AgentHub::cancel_all`] 统一阻断。
//! 2. **参数与路径在受理前校验完**：越界引用要当场失败（`1002`），而不是先回
//!    `run_id`、再补一条含糊的失败事件——那时 UI 已经在等事件了。
//! 3. **一次运行恰好一条 `agent.finished`**：成功 / 失败 / 被取消都从
//!    [`drive_run`] 的同一个出口发出。
//!
//! ## 模型流怎么变成一轮「模型回复」
//!
//! [`ProviderTurn`] 把 [`Provider::chat_stream`] 的增量事件攒回一条完整的
//! [`TurnReply`]：正文片段拼成 `content`，工具调用按 `index` 归并（首帧带
//! id/name，后续帧只有参数片段）。这一层不新增协议码——模型故障走既有
//! `AgentError::Model`（`4003 PROVIDER_UNAVAILABLE`，且终止循环）。
//!
//! ## 审批怎么走
//!
//! 闸门判定为「要问一声」时，[`PeerDecider`] 生成 `approval_id`、登记一条一次性
//! 应答通道，然后把 `agent.approval_required` 推给主进程；`agent.decide` 找到登记
//! 并回填答复。没人答复（超时 / 运行被停止 / 通道断开）一律判拒——与
//! `crates/agent` 的缺省策略一致，**绝不默认放行**。

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

use ai_ide_agent::{
    orchestrator::ChildRun, AgentError, AgentLoop, AgentProfile, ApprovalReply, ApprovalRequest,
    Decider, Hooks, ModelTurn, PermissionGate, PermissionMode, RunLimits, RunOutcome, StopReason,
    TokenUsage, Tool, ToolContext, ToolOutcome, ToolRegistry, TurnReply, TurnRequest,
};
use ai_ide_llm::{CancelToken, ChatRequest, LlmError, Provider, StreamEvent};
use ai_ide_plugin::host::Host;
use ai_ide_protocol::dto::{
    AgentApprovalRequiredEvent, AgentArtifact, AgentDecideParams, AgentDecideResult,
    AgentFinishedEvent, AgentGetParams, AgentGetResult, AgentListParams, AgentListResult,
    AgentMessageEvent, AgentMode, AgentPermissionOverride, AgentRunStatus, AgentRunView,
    AgentSendParams, AgentSendResult, AgentStartParams, AgentStartResult, AgentStartedEvent,
    AgentStopParams, AgentStopResult, ApprovalDecision, ApprovalRisk, ChatContext, ChatMessage,
    ChatParams, ChatRole, ChatToolCall, ModelRef, ToolChoice,
};
use ai_ide_protocol::{methods, ErrorCode, ErrorObject, Request};
use ai_ide_store::{
    audit_kind, NewAgentRun, NewAuditEvent, NewMessage, NewSession, Store, StoreError,
};
use ai_ide_workspace::Workspace;
use async_trait::async_trait;
use tokio::sync::mpsc::unbounded_channel;
use tokio::sync::oneshot;
use tracing::{debug, info, warn};
use uuid::Uuid;

use crate::audit_api;
use crate::checkpoint::{CheckpointRecorder, CheckpointStore};
use crate::context;
use crate::dispatch::parse_params;
use crate::llm_api::workspace_error;
use crate::llm_runtime::LlmRuntime;
use crate::mcp_manager::McpManager;
use crate::peer::Peer;
use crate::permission_api;
use crate::state::AppState;

/// 审批等待上限。
///
/// 比 `crates/agent` 的缺省值（30 秒）宽得多：这里等的是**人在 IDE 里**读完
/// 「它打算干什么」再点一下，30 秒不够；超时即判拒，不会把运行挂死。
pub(crate) const APPROVAL_TIMEOUT: Duration = Duration::from_secs(120);

/// 等待审批时检查「运行是否已被停止」的轮询间隔。
///
/// 有它，用户按「停止」之后不必再等满超时才收手。
const CANCEL_POLL: Duration = Duration::from_millis(200);

/// P3 epic 第一刀：工作区规则文件（只读注入，不参与工具执行）。
///
/// 只认根目录：`AGENTS.md` 优先，其次 `.aiide/rules.md`，兼容 `CLAUDE.md`；
/// 单文件 32 KiB、合计 48 KiB 封顶，避免把仓库规则变成新的上下文炸弹。
const RULE_FILES: &[&str] = &["AGENTS.md", ".aiide/rules.md", "CLAUDE.md"];
const RULE_FILE_CAP: usize = 32 * 1024;
const RULE_TOTAL_CAP: usize = 48 * 1024;

/// P1 并发闸门（2026-12-01 拍板 8/4/2）。
const MAX_LIVE_RUNS: usize = 8;
const MAX_CHILDREN_PER_RUN: usize = 4;
const MAX_RUN_DEPTH: u32 = 2;

// 系统提示词在 `crates/agent/src/profile.rs` 的预设里；P1-03 起 `agent.start`
// 直接取 `profile.system_prompt`，不再在 core 维护第二份。

// ---------------------------------------------------------------------------
// 在途运行登记表
// ---------------------------------------------------------------------------

/// 在途 agent 运行的登记表。
///
/// 与 [`crate::llm_api::StreamHub`] 同族：给 `agent.stop` 一个「按 `run_id` 找到那条
/// 运行」的入口，同时存放尚未答复的审批询问。
#[derive(Default)]
pub struct AgentHub {
    runs: Mutex<HashMap<String, RunEntry>>,
    approvals: Mutex<HashMap<String, PendingApproval>>,
    /// 已结束子 run 的摘要（wait_agent 用）；保留到进程结束，重复 wait 也能拿到。
    results: Mutex<HashMap<String, ChildResult>>,
    results_cv: Condvar,
    /// 每个 run 的待注入消息；与 `RunEntry.inbox` 是同一份队列。
    inboxes: Mutex<HashMap<String, Arc<Mutex<Vec<String>>>>>,
    /// 每个 run 的 `agent.message` 序号（单调递增）。
    message_seq: Mutex<HashMap<String, u64>>,
}

/// 一次在途运行的句柄。
struct RunEntry {
    /// 循环每执行完一步写一次；`agent.stop` 用它回答 `steps_done`。
    steps: Arc<AtomicU32>,
    /// 循环侧的取消旗标（[`AgentLoop::run_cancellable`] 读它）。
    cancelled: Arc<AtomicBool>,
    /// 上游请求侧的取消句柄（[`Provider::chat_stream`] 读它）。
    cancel: CancelToken,
    /// 父 run；根运行为 `None`。
    parent: Option<String>,
    /// 直接子 run；`finish_run` 时从父的 `children` 里摘掉。
    children: Vec<String>,
    /// 树深度：根为 0，P1 上限 2。
    depth: u32,
    /// 身份与目标，供 `list_agents` 在没有库查询时也能给出可读摘要。
    agent_id: String,
    profile_id: String,
    goal: String,
    /// 下一轮边界要注入的消息（`send_message` / `agent.send`）。
    inbox: Arc<Mutex<Vec<String>>>,
}

/// 已结束子 run 的摘要。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ChildResult {
    pub(crate) run_id: String,
    pub(crate) parent_run_id: Option<String>,
    pub(crate) status: String,
    pub(crate) summary: Option<String>,
    pub(crate) steps: u32,
}

/// 登记运行失败的原因（P1-04）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegisterError {
    /// `run_id` 已在途。
    Busy,
    /// 总并发超过 8。
    RunLimit,
    /// 单个父 run 的子 run 超过 4。
    ChildrenLimit,
    /// 深度超过 2。
    DepthExceeded,
}

/// 一条等待用户裁决的询问。
struct PendingApproval {
    run_id: String,
    reply: oneshot::Sender<ApprovalReply>,
}

/// `agent.decide` 的处理结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecideOutcome {
    /// 答复已送达循环。
    Accepted,
    /// 没有这条询问：重复点击、已超时、或运行已结束。按幂等处理，不报错。
    Unknown,
    /// `approval_id` 有，但属于另一次运行。
    Mismatch,
}

impl AgentHub {
    pub fn new() -> Self {
        Self::default()
    }

    /// 登记一次新运行。
    ///
    /// 并发闸门在这里一次判完：总在途 8、单父 4、深度 2（2026-12-01 拍板 8/4/2）。
    /// 不对外：句柄里的取消令牌是内核内部约定，暴露出去等于让别人能替循环做决定。
    fn register_run(
        &self,
        run_id: &str,
        parent: Option<&str>,
        depth: u32,
        entry: RunEntry,
    ) -> Result<(), RegisterError> {
        let mut runs = self.runs();
        if runs.contains_key(run_id) {
            return Err(RegisterError::Busy);
        }
        if runs.len() >= MAX_LIVE_RUNS {
            return Err(RegisterError::RunLimit);
        }
        if depth > MAX_RUN_DEPTH {
            return Err(RegisterError::DepthExceeded);
        }
        if let Some(parent_id) = parent {
            let parent_entry = runs.get(parent_id).ok_or(RegisterError::Busy)?;
            // 深度由父推出来，不接受调用方自定义：否则「depth 写 1 的孙 run」会绕过上限。
            if parent_entry.depth + 1 != depth {
                return Err(RegisterError::DepthExceeded);
            }
            if parent_entry.children.len() >= MAX_CHILDREN_PER_RUN {
                return Err(RegisterError::ChildrenLimit);
            }
        }
        let inbox = Arc::clone(&entry.inbox);
        runs.insert(run_id.to_string(), entry);
        self.inboxes
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .insert(run_id.to_string(), inbox);
        if let Some(parent_id) = parent {
            if let Some(parent_entry) = runs.get_mut(parent_id) {
                parent_entry.children.push(run_id.to_string());
            }
        }
        Ok(())
    }

    /// 摘掉一次已结束的运行（幂等），并丢掉它名下尚未答复的询问。
    ///
    /// 丢掉询问等于**判拒**：应答通道没了，闸门拿不到答复就按拒绝走——运行已经结束，
    /// 再放行一次工具调用没有意义。
    pub fn finish_run(&self, run_id: &str) {
        let mut runs = self.runs();
        if let Some(entry) = runs.remove(run_id) {
            if let Some(parent_id) = entry.parent.as_deref() {
                if let Some(parent) = runs.get_mut(parent_id) {
                    parent.children.retain(|child| child != run_id);
                }
            }
        }
        drop(runs);
        self.inboxes
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .remove(run_id);
        let mut approvals = self.approvals();
        approvals.retain(|_, pending| pending.run_id != run_id);
    }

    /// 该运行在树中的深度；未注册返回 `None`。
    /// 该 run 是否仍在途。
    pub(crate) fn is_live(&self, run_id: &str) -> bool {
        self.runs().contains_key(run_id)
    }

    /// 该 run 是否已有结束摘要。
    pub(crate) fn has_result(&self, run_id: &str) -> bool {
        self.results
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .contains_key(run_id)
    }

    pub(crate) fn depth_of(&self, run_id: &str) -> Option<u32> {
        self.runs().get(run_id).map(|entry| entry.depth)
    }

    /// 直接子 run（只含在途的；已结束的摘要走 `results`）。
    pub(crate) fn children_of(&self, parent: &str) -> Vec<ChildRun> {
        let runs = self.runs();
        runs.iter()
            .filter(|(_, entry)| entry.parent.as_deref() == Some(parent))
            .map(|(run_id, entry)| ChildRun {
                run_id: run_id.clone(),
                parent_run_id: entry.parent.clone(),
                agent_id: entry.agent_id.clone(),
                profile_id: entry.profile_id.clone(),
                status: "running".to_string(),
                goal: entry.goal.clone(),
                summary: None,
            })
            .collect()
    }

    /// 给某个在途 run 投递一条消息；运行已结束返回 `false`。
    pub(crate) fn push_message(&self, run_id: &str, text: &str) -> bool {
        let inboxes = self.inboxes.lock().unwrap_or_else(|err| err.into_inner());
        if let Some(inbox) = inboxes.get(run_id) {
            inbox
                .lock()
                .unwrap_or_else(|err| err.into_inner())
                .push(text.to_string());
            return true;
        }
        false
    }

    /// 取下一条 `agent.message` 序号。
    pub(crate) fn next_message_seq(&self, run_id: &str) -> u64 {
        let mut seqs = self
            .message_seq
            .lock()
            .unwrap_or_else(|err| err.into_inner());
        let seq = seqs.entry(run_id.to_string()).or_insert(0);
        *seq += 1;
        *seq
    }

    /// 子 run 收尾：先写结果再通知等待者，避免「通知到了、结果还没写」。
    fn complete_run(
        &self,
        run_id: &str,
        parent_run_id: Option<String>,
        status: &str,
        summary: Option<String>,
        steps: u32,
    ) {
        self.results
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .insert(
                run_id.to_string(),
                ChildResult {
                    run_id: run_id.to_string(),
                    parent_run_id,
                    status: status.to_string(),
                    summary,
                    steps,
                },
            );
        self.results_cv.notify_all();
    }

    /// 等一个已结束 run 的摘要；超时返回 `None`。
    pub(crate) fn wait_result(&self, run_id: &str, timeout: Duration) -> Option<ChildResult> {
        let deadline = std::time::Instant::now() + timeout;
        let mut results = self.results.lock().unwrap_or_else(|err| err.into_inner());
        loop {
            if let Some(result) = results.get(run_id) {
                return Some(result.clone());
            }
            let remaining = deadline.saturating_duration_since(std::time::Instant::now());
            if remaining.is_zero() {
                return None;
            }
            let (next, timed_out) = self
                .results_cv
                .wait_timeout(results, remaining)
                .unwrap_or_else(|err| err.into_inner());
            results = next;
            if timed_out.timed_out() && results.get(run_id).is_none() {
                return None;
            }
        }
    }

    /// 请求停止一次运行；返回停止前已完成的步数，未命中返回 `None`。
    ///
    /// P1-04 起是**树级**：先取消整棵子树（子 run 先停，父的 `wait_agent` 才能
    /// 及时收到结果），再返回根 run 的步数。
    pub fn cancel(&self, run_id: &str) -> Option<u32> {
        let runs = self.runs();
        let root_steps = runs.get(run_id)?.steps.load(Ordering::SeqCst);
        let mut stack = vec![run_id.to_string()];
        let mut seen = HashSet::new();
        while let Some(id) = stack.pop() {
            if !seen.insert(id.clone()) {
                continue;
            }
            if let Some(entry) = runs.get(&id) {
                entry.cancelled.store(true, Ordering::SeqCst);
                entry.cancel.cancel();
                stack.extend(entry.children.iter().cloned());
            }
        }
        Some(root_steps)
    }

    /// 该运行是否已被请求停止。
    pub fn is_stopped(&self, run_id: &str) -> bool {
        self.runs()
            .get(run_id)
            .map(|entry| entry.cancelled.load(Ordering::SeqCst))
            .unwrap_or(true)
    }

    /// 等某个父 run 下任一子 run 结束；超时返回 `None`。
    pub(crate) fn wait_any_result(
        &self,
        parent_run_id: &str,
        timeout: Duration,
    ) -> Option<ChildResult> {
        let deadline = std::time::Instant::now() + timeout;
        let mut results = self.results.lock().unwrap_or_else(|err| err.into_inner());
        loop {
            let ready = results
                .iter()
                .find(|(_, result)| result.parent_run_id.as_deref() == Some(parent_run_id))
                .map(|(id, _)| id.clone());
            if let Some(id) = ready {
                return results.remove(&id);
            }
            let remaining = deadline.saturating_duration_since(std::time::Instant::now());
            if remaining.is_zero() {
                return None;
            }
            let (next, timed_out) = self
                .results_cv
                .wait_timeout(results, remaining)
                .unwrap_or_else(|err| err.into_inner());
            results = next;
            if timed_out.timed_out()
                && !results
                    .values()
                    .any(|result| result.parent_run_id.as_deref() == Some(parent_run_id))
            {
                return None;
            }
        }
    }

    /// 取某个运行的取消旗标（没注册过这个运行就是 `None`）。
    ///
    /// 与 [`Self::is_stopped`] 的差别只在「查不到」的含义上：那个默认值是 `true`
    /// （保守：不知道就等于已停），而这个如实回答「没有旗标可盯」。审批里两种
    /// 语义都要用——**插件宿主**（`plugin-host`）的询问发生在任何运行之外，
    /// 本来就没有 run 可注册，拿 `is_stopped` 一查就是「已停止」，审批会被秒拒，
    /// 用户连弹窗都看不到。
    pub fn cancelled_flag(&self, run_id: &str) -> Option<Arc<AtomicBool>> {
        self.runs()
            .get(run_id)
            .map(|entry| Arc::clone(&entry.cancelled))
    }

    /// 阻断全部在途运行（进程退出前调用）；返回被阻断的条数。
    pub fn cancel_all(&self) -> usize {
        let runs = self.runs();
        for entry in runs.values() {
            entry.cancelled.store(true, Ordering::SeqCst);
            entry.cancel.cancel();
        }
        runs.len()
    }

    /// 当前在途运行条数（测试与诊断用）。
    pub fn live_count(&self) -> usize {
        self.runs().len()
    }

    /// 当前待裁决的询问条数（测试与诊断用）。
    pub fn pending_count(&self) -> usize {
        self.approvals().len()
    }

    /// 登记一条待裁决询问；`approval_id` 冲突时返回 `false`。
    fn register_approval(
        &self,
        approval_id: &str,
        run_id: &str,
        reply: oneshot::Sender<ApprovalReply>,
    ) -> bool {
        let mut approvals = self.approvals();
        if approvals.contains_key(approval_id) {
            return false;
        }
        approvals.insert(
            approval_id.to_string(),
            PendingApproval {
                run_id: run_id.to_string(),
                reply,
            },
        );
        true
    }

    /// 摘掉一条询问（答复已送达或已放弃）。
    fn take_approval(&self, approval_id: &str) {
        self.approvals().remove(approval_id);
    }

    /// 把用户裁决送进等在那里的循环。
    pub fn resolve(
        &self,
        run_id: &str,
        approval_id: &str,
        decision: ApprovalDecision,
        reason: Option<String>,
    ) -> DecideOutcome {
        let mut approvals = self.approvals();
        let Some(pending) = approvals.remove(approval_id) else {
            return DecideOutcome::Unknown;
        };
        if pending.run_id != run_id {
            // run_id 对不上：把登记放回去，免得一次误发把别人的询问吃掉。
            approvals.insert(approval_id.to_string(), pending);
            return DecideOutcome::Mismatch;
        }
        let reply = ApprovalReply { decision, reason };
        // 接收端可能已经走了（超时 / 运行被停止）：丢一个值，不算错误。
        let _ = pending.reply.send(reply);
        DecideOutcome::Accepted
    }

    fn runs(&self) -> MutexGuard<'_, HashMap<String, RunEntry>> {
        self.runs
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn approvals(&self) -> MutexGuard<'_, HashMap<String, PendingApproval>> {
        self.approvals
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

// ---------------------------------------------------------------------------
// M9 P0：会话、历史与落库
// ---------------------------------------------------------------------------

/// 为一次运行创建独立 worktree，并把它登记成可用的 `Workspace`（P4-05）。
fn create_run_worktree(
    state: &AppState,
    original: &Workspace,
    run_id: &str,
) -> Result<(Arc<Workspace>, std::path::PathBuf), String> {
    let short = run_id.get(..8).unwrap_or(run_id);
    let path = std::env::temp_dir()
        .join("ai-ide-worktrees")
        .join(format!("{}-{short}", original.name));
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|err| format!("建 worktree 目录失败：{err}"))?;
    }
    let repo = state
        .git()
        .repo_for(&original.root)
        .map_err(|err| format!("不是 git 仓库：{err}"))?;
    let branch = format!("aiide/run-{short}");
    repo.worktree_add(&path, &branch)
        .map_err(|err| format!("创建 worktree 失败：{err}"))?;
    let workspace = state
        .workspaces()
        .open(path.to_string_lossy().as_ref())
        .map_err(|err| format!("打开 worktree 工作区失败：{err}"))?;
    Ok((workspace, path))
}

/// 确认 / 创建本次运行的会话。
///
/// - 调用方给了 `session_id`：必须存在（Store 可用时校验），否则回 5001；
/// - 没给：Store 可用时按 goal 建一个会话；
/// - Store 不可用：返回 `None`，运行照跑但不落库（UI 会看到 null）。
async fn prepare_session(
    store: &Option<Store>,
    params: &AgentStartParams,
    workspace: Option<&Workspace>,
) -> Result<Option<String>, ErrorObject> {
    if let Some(session_id) = &params.session_id {
        if let Some(store) = store {
            match store.get_session(session_id).await {
                Ok(Some(_)) => {}
                Ok(None) => return Err(session_not_found(session_id)),
                Err(err) => return Err(store_error_object(err)),
            }
        }
        return Ok(Some(session_id.clone()));
    }

    let Some(store) = store else {
        return Ok(None);
    };

    let title = {
        let raw = params.goal.trim();
        let cut: String = raw.chars().take(40).collect();
        if cut.is_empty() {
            "Agent 运行".to_string()
        } else {
            format!("Agent · {cut}")
        }
    };
    let mut new = NewSession::new(title);
    if let Some(workspace) = workspace {
        new = new.with_workspace_path(workspace.root.to_string_lossy().to_string());
    }
    let session = store
        .create_session(new)
        .await
        .map_err(store_error_object)?;
    Ok(Some(session.id))
}

fn session_not_found(session_id: &str) -> ErrorObject {
    ErrorObject::new(
        ErrorCode::SESSION_NOT_FOUND,
        format!("会话不存在: {session_id}"),
    )
    .with_data(serde_json::json!({ "session_id": session_id }))
}

fn store_error_object(err: StoreError) -> ErrorObject {
    match err {
        StoreError::SessionNotFound(id) => session_not_found(&id),
        other => ErrorObject::new(ErrorCode::STORE_ERROR, format!("会话库读写失败：{other}")),
    }
}

/// 历史窗口的粗略字符预算：约 12k token × 4 字符/token。
///
/// 这里不引 tiktoken 精确计数：历史只是「给模型一点上下文」，宁可保守少带，
/// 也不要在每轮启动时为一个近似值做一次全量编码。精确计费仍由上游 `usage` 回传。
const HISTORY_CHAR_BUDGET: usize = 48_000;

/// 读一组目录里的规则文件；`label_dir` 为空表示根目录（标签只写文件名）。
fn read_rule_chunks(dir: &std::path::Path, label_dir: &str, total: &mut usize) -> Vec<String> {
    let mut chunks = Vec::new();
    for name in RULE_FILES {
        let path = dir.join(name);
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        if bytes.is_empty() {
            continue;
        }
        let take = bytes.len().min(RULE_FILE_CAP);
        let text = String::from_utf8_lossy(&bytes[..take]).trim().to_string();
        if text.is_empty() {
            continue;
        }
        let label = if label_dir.is_empty() {
            (*name).to_string()
        } else {
            format!("{label_dir}/{name}")
        };
        let chunk = format!("### {label}\n{text}");
        if *total + chunk.len() > RULE_TOTAL_CAP {
            let remaining = RULE_TOTAL_CAP.saturating_sub(*total);
            if remaining == 0 {
                break;
            }
            chunks.push(chunk.chars().take(remaining).collect::<String>());
            *total = RULE_TOTAL_CAP;
            break;
        }
        *total += chunk.len();
        chunks.push(chunk);
    }
    chunks
}

fn wrap_rules(parts: &[String]) -> Option<String> {
    if parts.is_empty() {
        return None;
    }
    Some(format!(
        "<rules>\n以下是工作区作者提供的规则，按优先级从高到低；与系统提示冲突时以系统提示的安全边界为准。\n{}\n</rules>",
        parts.join("\n\n")
    ))
}

/// 读工作区根目录规则文件并包成一条 system 消息（P3 epic 第一刀）。
///
/// 只读、不执行；所有文件都按字节截断到单文件上限，合计再截一次。空文件 /
/// 不存在的文件直接跳过；一个都没有就返回 `None`，不制造空的 `<rules>`。
fn load_rules(root: &std::path::Path) -> Option<String> {
    let mut total = 0usize;
    let chunks = read_rule_chunks(root, "", &mut total);
    wrap_rules(&chunks)
}

/// 按上下文引用路径读**子目录**规则（P3 epic）：外层在前、内层在后。
///
/// 只沿引用文件的祖先目录找，不扫全仓库；根目录已由 [`load_rules`] 注入，这里
/// 从第一层子目录开始，避免同一条规则出现两次。
fn load_subdir_rules(root: &std::path::Path, refs: &[String]) -> Option<String> {
    let mut dirs: Vec<(usize, std::path::PathBuf, String)> = Vec::new();
    for raw in refs {
        let path = std::path::Path::new(raw);
        let absolute = if path.is_absolute() {
            path.to_path_buf()
        } else {
            root.join(path)
        };
        let Ok(relative) = absolute.strip_prefix(root) else {
            continue;
        };
        let Some(parent) = relative.parent() else {
            continue;
        };
        let mut current = root.to_path_buf();
        let mut label = String::new();
        for part in parent.components() {
            current.push(part);
            if !label.is_empty() {
                label.push('/');
            }
            label.push_str(&part.as_os_str().to_string_lossy());
            if current == root || dirs.iter().any(|(_, dir, _)| dir == &current) {
                continue;
            }
            dirs.push((
                label.matches('/').count() + 1,
                current.clone(),
                label.clone(),
            ));
        }
    }
    // 浅层在前、深层在后；同层按路径稳定排序。
    dirs.sort_by(|left, right| left.0.cmp(&right.0).then_with(|| left.2.cmp(&right.2)));
    let mut total = 0usize;
    let mut chunks = Vec::new();
    for (_, dir, label) in dirs {
        for chunk in read_rule_chunks(&dir, &label, &mut total) {
            chunks.push(chunk);
        }
    }
    wrap_rules(&chunks)
}

/// 从已安装插件账本收集技能目录（P3 epic）。
///
/// 清单的 `skills[]` 是包内相对目录，每个目录一份 `SKILL.md`。目录不存在或
/// 空技能静默跳过：插件被删了不该让 Agent 起不来。
pub(crate) async fn plugin_skill_sources(store: &Store) -> Vec<ai_ide_agent::skills::SkillSource> {
    let Ok(plugins) = store.list_plugins().await else {
        return Vec::new();
    };
    let mut sources = Vec::new();
    for plugin in plugins {
        let Ok(manifest) = serde_json::from_str::<serde_json::Value>(&plugin.manifest_json) else {
            continue;
        };
        let Some(entries) = manifest.get("skills").and_then(serde_json::Value::as_array) else {
            continue;
        };
        let dirs = entries
            .iter()
            .filter_map(serde_json::Value::as_str)
            .filter(|relative| {
                let path = std::path::Path::new(relative);
                !path.is_absolute()
                    && path
                        .components()
                        .all(|part| matches!(part, std::path::Component::Normal(_)))
            })
            .map(|relative| std::path::PathBuf::from(&plugin.install_dir).join(relative))
            .filter(|dir| dir.join("SKILL.md").is_file())
            .collect::<Vec<_>>();
        if !dirs.is_empty() {
            sources.push(ai_ide_agent::skills::SkillSource {
                prefix: format!("plugin__{}__", plugin.id),
                dirs,
            });
        }
    }
    sources
}

/// 读最近一段会话历史，供 Agent 续聊。
///
/// 只取 `is_subagent = false` 的消息：子 Agent 的中间步骤不回灌主上下文。
/// 同时做最小配对清理——孤立的 tool 结果、以及带 tool_calls 但结果不全的末尾
/// assistant 都丢掉，否则上游会以「tool 消息没有对应调用」为由整轮拒绝。
async fn load_history(
    store: &Store,
    session_id: &str,
    limit: u32,
) -> Result<Vec<ChatMessage>, StoreError> {
    let limit = i64::from(limit.clamp(1, 200));
    let rows = store.list_recent_messages(session_id, limit).await?;

    let mut history: Vec<ChatMessage> = Vec::new();
    let mut known_calls: Vec<String> = Vec::new();
    for row in rows {
        if row.is_subagent || row.role == ChatRole::System {
            continue;
        }
        if row.role == ChatRole::Tool {
            let Some(call_id) = row.tool_call_id.as_deref() else {
                continue;
            };
            if !known_calls.iter().any(|id| id == call_id) {
                continue;
            }
        }
        if row.role == ChatRole::Assistant {
            for call in &row.tool_calls {
                known_calls.push(call.id.clone());
            }
        }
        history.push(row.to_chat_message());
    }

    while history
        .first()
        .map(|message| message.role == ChatRole::Tool)
        .unwrap_or(false)
    {
        history.remove(0);
    }
    // 条数上限之外再压一道字符预算：从最旧处丢，丢到预算内为止。
    while history.len() > 1
        && history
            .iter()
            .map(|message| message.content.chars().count())
            .sum::<usize>()
            > HISTORY_CHAR_BUDGET
    {
        history.remove(0);
    }
    while history
        .first()
        .map(|message| message.role == ChatRole::Tool)
        .unwrap_or(false)
    {
        history.remove(0);
    }
    while let Some(last) = history.last() {
        if last.role != ChatRole::Assistant || last.tool_calls.is_empty() {
            break;
        }
        let complete = last.tool_calls.iter().all(|call| {
            history.iter().any(|message| {
                message.role == ChatRole::Tool
                    && message.tool_call_id.as_deref() == Some(call.id.as_str())
            })
        });
        if complete {
            break;
        }
        history.pop();
    }

    Ok(history)
}

/// 把一次运行新增的助手 / 工具消息按顺序落库。
///
/// 失败只告警：消息已经产生，不该因为库抖一下把运行判失败；下一轮历史会缺这一截，
/// 但比「工具跑完了却报错」可接受。
async fn persist_outcome(ctx: &RunCtx, outcome: &RunOutcome) {
    let (Some(store), Some(session)) = (&ctx.store, &ctx.session_id) else {
        return;
    };
    let start = outcome.messages.len().saturating_sub(outcome.appended);
    for message in &outcome.messages[start..] {
        let mut new = NewMessage::from_chat(session, message).with_agent(
            &ctx.agent_id,
            &ctx.run_id,
            ctx.is_subagent,
        );
        if message.role == ChatRole::Assistant {
            new = new.with_model_ref(ctx.model_ref.clone());
        }
        if let Err(err) = store.append_message(new).await {
            warn!(
                run_id = %ctx.run_id,
                role = ?message.role,
                error = %err,
                "Agent 消息落库失败，后续历史会缺这一段"
            );
            break;
        }
    }
}

// ---------------------------------------------------------------------------
// agent.start
// ---------------------------------------------------------------------------

pub async fn start(peer: &Peer, state: Arc<AppState>, req: &Request) {
    let params: AgentStartParams = match parse_params(req.params.as_ref()) {
        Ok(params) => params,
        Err(err) => return peer.respond_error(&req.id, &err).await,
    };

    // 1) 参数前置校验：`goal` 空串会让模型无从下手，`max_steps = 0` 会让循环一步不跑。
    if let Some(err) = validate_start(&params) {
        return peer.respond_error(&req.id, &err).await;
    }

    // 2) Provider 必须在注册表里（目录里有记录但未启用时注册表里就没有它），
    //    与 `llm.chat_stream` 同口径：如实报 4003，而不是把请求发到不存在的上游。
    let provider = match state.llm().registry().get(&params.model_ref.provider_id) {
        Some(provider) => provider,
        None => {
            let err = AgentError::Model(format!(
                "Provider 未配置或未启用：{}",
                params.model_ref.provider_id
            ));
            return peer.respond_error(&req.id, &err.to_error_object()).await;
        }
    };

    // 3) 事件要推给主进程；没有对端句柄只能如实拒绝——静默丢掉事件比报错更难查。
    let Some(run_peer) = state.peer() else {
        let err = ErrorObject::internal("对端句柄未注入，无法推送 agent.* 事件");
        warn!("拒绝派发：对端未注入");
        return peer.respond_error(&req.id, &err).await;
    };

    // 4) 工作区与上下文引用。`chat` 模式不跑工具，没开工作区也能聊；其余模式必须
    //    有工作区——工具的目标就是它，没有工作区等于无的放矢。
    //    M9：带 `workspace_id` 时按 id 取，不再只认活动工作区。
    let needs_workspace = params.mode != AgentMode::Chat || !params.context_refs.is_empty();
    let mut workspace = if needs_workspace {
        match state.workspace(params.workspace_id.as_deref()) {
            Ok(workspace) => Some(workspace),
            Err(err) => return peer.respond_error(&req.id, &workspace_error(&err)).await,
        }
    } else {
        None
    };

    // 5) 运行身份与会话。M9 P0 起，Agent 消息由内核落库：没有会话就新建一个，
    //    并把用户目标作为第一条消息写进去；UI 只负责把回执里的 session_id 切过去。
    let run_id = Uuid::new_v4().to_string();
    let profile_id = params
        .profile_id
        .clone()
        .unwrap_or_else(|| "lead".to_string());
    // P1-01：profile 必须是内置预设之一；未知 id 当场回 4101，而不是先跑一轮
    // 再以一个含糊的失败收尾。预设本身决定提示/工具/权限/上限（P1-03 接执行路径）。
    let profile = match ai_ide_agent::profile::profile(&profile_id) {
        Some(profile) => profile,
        None => {
            let err = ErrorObject::new(
                ai_ide_protocol::error::ErrorCode::AGENT_PROFILE_UNKNOWN,
                format!("未知的 Agent 预设：{profile_id}"),
            );
            return peer.respond_error(&req.id, &err).await;
        }
    };
    let agent_id = profile_id.clone();

    // P1-03：profile 可以覆盖模型；覆盖后要按新的 provider_id 重新取一次，
    // 否则会把模型名发给错误的网关。
    let model_ref = profile
        .model
        .clone()
        .unwrap_or_else(|| params.model_ref.clone());
    let provider = if model_ref.provider_id == params.model_ref.provider_id {
        provider
    } else {
        match state.llm().registry().get(&model_ref.provider_id) {
            Some(provider) => provider,
            None => {
                let err = AgentError::Model(format!(
                    "Provider 未配置或未启用：{}",
                    model_ref.provider_id
                ));
                return peer.respond_error(&req.id, &err.to_error_object()).await;
            }
        }
    };
    let store = state.store().cloned();
    let goal_id = params
        .goal_id
        .clone()
        .filter(|value| !value.trim().is_empty());
    if let Some(goal_id) = goal_id.as_deref() {
        let Some(store) = store.as_ref() else {
            let err = ErrorObject::internal("存储未就绪，无法关联目标");
            return peer.respond_error(&req.id, &err).await;
        };
        match store.get_goal(goal_id).await {
            Ok(Some(goal)) if goal.status == "active" => {
                if goal.rounds >= goal.max_rounds {
                    let err = ErrorObject::invalid_params("目标轮次已用尽，不能再次启动");
                    return peer.respond_error(&req.id, &err).await;
                }
                if goal.max_steps > 0 && goal.steps_used >= goal.max_steps {
                    let err = ErrorObject::invalid_params("目标步数预算已用尽，不能再次启动");
                    return peer.respond_error(&req.id, &err).await;
                }
                if goal.token_budget > 0 && goal.tokens_used >= goal.token_budget {
                    let err = ErrorObject::invalid_params("目标 token 预算已用尽，不能再次启动");
                    return peer.respond_error(&req.id, &err).await;
                }
                if let Ok(launch) = serde_json::to_string(&params) {
                    if let Err(err) = store.set_goal_launch(goal_id, &launch).await {
                        warn!(goal_id, error = %err, "保存 goal 启动参数失败");
                    }
                }
            }
            Ok(Some(_)) => {
                let err = ErrorObject::invalid_params("目标不是 active 状态");
                return peer.respond_error(&req.id, &err).await;
            }
            Ok(None) => {
                let err = ErrorObject::invalid_params("目标不存在");
                return peer.respond_error(&req.id, &err).await;
            }
            Err(err) => {
                let err = ErrorObject::internal(format!("读取目标失败：{err}"));
                return peer.respond_error(&req.id, &err).await;
            }
        }
    }
    let session_id = match prepare_session(&store, &params, workspace.as_deref()).await {
        Ok(id) => id,
        Err(err) => return peer.respond_error(&req.id, &err).await,
    };
    let mut worktree_path = None;
    if params.worktree {
        if let Some(original) = workspace.as_ref() {
            match create_run_worktree(&state, original, &run_id) {
                Ok((isolated, path)) => {
                    workspace = Some(isolated);
                    worktree_path = Some(path);
                }
                Err(err) => {
                    warn!(run_id = %run_id, error = %err, "worktree 创建失败，回落到原工作区")
                }
            }
        }
    }

    // 6) 引用内容在**受理前**渲染完。越界路径要让请求当场失败（`1002`），而不是先回
    //    `run_id`、再补一条含糊的失败事件——那时 UI 已经在等事件了。
    let injection = match (&workspace, params.context_refs.is_empty()) {
        (Some(workspace), false) => {
            let reference = ChatContext {
                workspace_id: None,
                refs: params.context_refs.clone(),
                compress: None,
            };
            let probe = Arc::clone(workspace);
            match tokio::task::spawn_blocking(move || context::render(&probe, &reference)).await {
                Ok(Ok(injected)) => {
                    info!(
                        tokens = injected.tokens,
                        omitted = injected.omitted.len(),
                        summarized = injected.summarized.len(),
                        "已渲染 agent 上下文引用"
                    );
                    Some(injected.content)
                }
                Ok(Err(err)) => return peer.respond_error(&req.id, &workspace_error(&err)).await,
                Err(join_err) => {
                    let err = ErrorObject::internal(format!("上下文引用任务异常退出：{join_err}"));
                    return peer.respond_error(&req.id, &err).await;
                }
            }
        }
        _ => None,
    };

    // 7) 组装首轮消息：角色提示 → 引用 → 会话历史 → 本次目标。
    //    先组装再落用户消息：历史超预算时请求当场失败，不会在库里留下一条
    //    「用户说了但 Agent 没跑」的重复消息。
    let skill_sources = match state.store() {
        Some(store) => plugin_skill_sources(store).await,
        None => Vec::new(),
    };
    let mut messages = vec![ChatMessage {
        role: ChatRole::System,
        content: profile.system_prompt.clone(),
        attachments: Vec::new(),
        tool_calls: Vec::new(),
        tool_call_id: None,
    }];
    // P3 epic：工作区规则只读注入，放在角色提示之后、引用之前。
    if let Some(workspace) = &workspace {
        if let Some(rules) = load_rules(&workspace.root) {
            messages.push(ChatMessage {
                role: ChatRole::System,
                content: rules,
                attachments: Vec::new(),
                tool_calls: Vec::new(),
                tool_call_id: None,
            });
        }
        let rule_refs = params
            .context_refs
            .iter()
            .map(|item| item.path.clone())
            .collect::<Vec<_>>();
        if let Some(rules) = load_subdir_rules(&workspace.root, &rule_refs) {
            messages.push(ChatMessage {
                role: ChatRole::System,
                content: rules,
                attachments: Vec::new(),
                tool_calls: Vec::new(),
                tool_call_id: None,
            });
        }
        // P3 epic：技能目录只给能调用 `use_skill` 的预设；正文按需加载。
        if profile.allows_tool("use_skill") {
            let skills = ai_ide_agent::skills::discover_all(&workspace.root, &skill_sources);
            let catalog = ai_ide_agent::skills::render_catalog(&skills);
            if !catalog.is_empty() {
                messages.push(ChatMessage {
                    role: ChatRole::System,
                    content: catalog,
                    attachments: Vec::new(),
                    tool_calls: Vec::new(),
                    tool_call_id: None,
                });
            }
        }
        // `/skill <id>`：把正文直接放进首轮 system 消息，省掉一次工具往返。
        if let Some(skill_id) = params.skill_id.as_deref() {
            if let Some(body) =
                ai_ide_agent::skills::load_all(&workspace.root, &skill_sources, skill_id)
            {
                messages.push(ChatMessage {
                    role: ChatRole::System,
                    content: format!("<skill id=\"{skill_id}\">\n{body}\n</skill>"),
                    attachments: Vec::new(),
                    tool_calls: Vec::new(),
                    tool_call_id: None,
                });
            }
        }
    }
    if let Some(injected) = injection {
        messages.push(ChatMessage {
            role: ChatRole::System,
            content: injected,
            attachments: Vec::new(),
            tool_calls: Vec::new(),
            tool_call_id: None,
        });
    }
    if let (Some(store), Some(session)) = (&store, &session_id) {
        match load_history(
            store,
            session,
            params
                .history_limit
                .unwrap_or(profile.context.history_messages as u32),
        )
        .await
        {
            Ok(history) => messages.extend(history),
            Err(err) => {
                return peer.respond_error(&req.id, &store_error_object(err)).await;
            }
        }
    }
    messages.push(ChatMessage {
        role: ChatRole::User,
        content: if params.goal.trim().is_empty() {
            "（未给出目标）".to_string()
        } else {
            params.goal.clone()
        },
        attachments: Vec::new(),
        tool_calls: Vec::new(),
        tool_call_id: None,
    });

    // 8) 内核代写用户消息（M9 ADR-02）。Store 不可用时降级为「只跑不落库」。
    let user_message_id = match (&store, &session_id) {
        (Some(store), Some(session)) => {
            match store
                .append_message(
                    NewMessage::user(session, &params.goal).with_agent(&agent_id, &run_id, false),
                )
                .await
            {
                Ok(message) => Some(message.id),
                Err(err) => {
                    return peer.respond_error(&req.id, &store_error_object(err)).await;
                }
            }
        }
        _ => None,
    };

    // 9) 运行树先登记再受理：后面的 `agent.list` 与重启扫描都靠这一行。
    if let Some(store) = &store {
        let session = session_id.clone().unwrap_or_default();
        let mut run =
            NewAgentRun::new(&session, &agent_id, &profile_id, &params.goal).with_id(&run_id);
        if let Some(workspace) = &workspace {
            run = run.with_workspace_path(workspace.root.to_string_lossy().to_string());
        }
        if let Some(goal_id) = &params.goal_id {
            run = run.with_goal_id(goal_id);
        }
        if let Err(err) = store.insert_agent_run(run).await {
            return peer.respond_error(&req.id, &store_error_object(err)).await;
        }
    }

    // 10) 登记运行句柄。`run_id` 由内核生成：让调用方指定会让「同 id 并发」变成
    //    一个必须处理的错误面，而它对本协议没有价值。
    let hub = state.agent();
    let steps = Arc::new(AtomicU32::new(0));
    let cancelled = Arc::new(AtomicBool::new(false));
    let cancel = CancelToken::new();
    let inbox = Arc::new(Mutex::new(Vec::new()));
    let entry = RunEntry {
        steps: Arc::clone(&steps),
        cancelled: Arc::clone(&cancelled),
        cancel: cancel.clone(),
        parent: None,
        children: Vec::new(),
        depth: 0,
        agent_id: agent_id.clone(),
        profile_id: profile_id.clone(),
        goal: params.goal.clone(),
        inbox: Arc::clone(&inbox),
    };
    if let Err(reason) = hub.register_run(&run_id, None, 0, entry) {
        let err = match reason {
            RegisterError::RunLimit => ErrorObject::new(
                ai_ide_protocol::error::ErrorCode::AGENT_RUN_LIMIT,
                format!("在途 Agent 运行已达上限（{MAX_LIVE_RUNS}）"),
            ),
            RegisterError::Busy => ErrorObject::internal("run_id 冲突，请重试"),
            RegisterError::ChildrenLimit | RegisterError::DepthExceeded => {
                ErrorObject::internal("根运行不应触发子 run 限制")
            }
        };
        return peer.respond_error(&req.id, &err).await;
    }

    // 11) 先回结果，再开跑：`{run_id}` 是「已受理」的回执，内容是后续事件的事。
    peer.respond(
        &req.id,
        &AgentStartResult {
            run_id: run_id.clone(),
            session_id: session_id.clone(),
            user_message_id,
        },
    )
    .await;

    // 受理之后立刻发 started：UI 的团队视图要能在首轮模型返回前就显示「谁在跑」。
    peer.notify(
        methods::event::AGENT_STARTED,
        &AgentStartedEvent {
            run_id: run_id.clone(),
            parent_run_id: None,
            session_id: session_id.clone(),
            agent_id: agent_id.clone(),
            profile_id: profile_id.clone(),
            goal: params.goal.clone(),
            mode: params.mode,
        },
    )
    .await;

    let ctx = RunCtx {
        peer: run_peer,
        hub,
        run_id: run_id.clone(),
        agent_id,
        profile_id,
        parent_run_id: None,
        model_ref: model_ref.clone(),
        llm: Some(state.llm_handle()),
        mode: params.mode,
        session_id,
        limits: RunLimits::new(
            profile.limits.max_rounds,
            params.max_steps.unwrap_or(profile.limits.max_steps),
        ),
        profile,
        goal_id,
        skill_id: params.skill_id.clone(),
        artifacts: Arc::new(Mutex::new(Vec::new())),
        worktree: worktree_path,
        usage: Arc::new(Mutex::new(None)),
        state: Some(Arc::clone(&state)),
        override_rules: params.permissions_override.clone().unwrap_or_default(),
        steps,
        cancelled,
        cancel,
        inbox,
        is_subagent: false,
        store,
        mcp: state.mcp().map(Arc::clone),
        plugins: Arc::clone(state.plugins()),
    };

    info!(
        run_id = %run_id,
        provider_id = %params.model_ref.provider_id,
        model_id = %params.model_ref.model_id,
        mode = ?params.mode,
        "受理 agent 运行"
    );
    tokio::spawn(async move {
        drive_run(ctx, provider, workspace, messages).await;
    });
}

/// P4-01：内核启动/重连后恢复未完成目标。
///
/// 只看 `active` 且未到 `max_rounds`、并且保存过启动参数的目标；上一轮仍在 running
/// 的跳过，避免重启瞬间把同一条目标跑两遍。
pub async fn recover_goals(peer: Arc<Peer>, state: Arc<AppState>) {
    let Some(store) = state.store() else {
        return;
    };
    let Ok(goals) = store.list_goals(Some("active"), 100).await else {
        return;
    };
    for goal in goals {
        if goal.rounds >= goal.max_rounds {
            continue;
        }
        if goal.max_steps > 0 && goal.steps_used >= goal.max_steps {
            continue;
        }
        if goal.token_budget > 0 && goal.tokens_used >= goal.token_budget {
            continue;
        }
        if goal.cost_budget_micros > 0 && goal.cost_used_micros >= goal.cost_budget_micros {
            continue;
        }
        let Some(launch) = goal.launch_json.as_deref() else {
            continue;
        };
        if let Some(last) = goal.last_run_id.as_deref() {
            if let Ok(Some(run)) = store.get_agent_run(last).await {
                if matches!(run.status, AgentRunStatus::Running) {
                    continue;
                }
            }
        }
        let Ok(mut params) = serde_json::from_str::<AgentStartParams>(launch) else {
            continue;
        };
        params.goal = goal.objective.clone();
        params.goal_id = Some(goal.id.clone());
        let Ok(value) = serde_json::to_value(params) else {
            continue;
        };
        let req = Request {
            jsonrpc: "2.0".to_string(),
            id: format!("goal-recover-{}", uuid::Uuid::new_v4()),
            method: methods::agent::START.to_string(),
            params: Some(value),
        };
        crate::background::enqueue_agent_start(Arc::clone(&peer), Arc::clone(&state), req);
    }
}

/// 参数校验：返回第一个不合格项对应的协议错误。
fn validate_start(params: &AgentStartParams) -> Option<ErrorObject> {
    if params.goal.trim().is_empty() {
        return Some(ErrorObject::new(ErrorCode::INVALID_PARAMS, "goal 不能为空"));
    }
    if params.model_ref.provider_id.trim().is_empty() {
        return Some(ErrorObject::new(
            ErrorCode::INVALID_PARAMS,
            "model_ref.provider_id 不能为空",
        ));
    }
    if params.model_ref.model_id.trim().is_empty() {
        return Some(ErrorObject::new(
            ErrorCode::INVALID_PARAMS,
            "model_ref.model_id 不能为空",
        ));
    }
    if params.max_steps == Some(0) {
        return Some(ErrorObject::new(
            ErrorCode::INVALID_PARAMS,
            "max_steps 至少要 1",
        ));
    }
    None
}

// ---------------------------------------------------------------------------
// agent.list
// ---------------------------------------------------------------------------

/// 列运行树（M9 P0）。只读查询：不改变任何运行状态。
pub async fn list(peer: &Peer, state: &AppState, req: &Request) {
    let params: AgentListParams = match parse_params(req.params.as_ref()) {
        Ok(params) => params,
        Err(err) => return peer.respond_error(&req.id, &err).await,
    };

    let Some(store) = state.store() else {
        let err = ErrorObject::new(ErrorCode::STORE_UNAVAILABLE, "会话库未就绪，无法列出运行");
        return peer.respond_error(&req.id, &err).await;
    };

    match store
        .list_agent_runs(
            params.session_id.as_deref(),
            params.workspace_path.as_deref(),
            params.limit.map(i64::from),
        )
        .await
    {
        Ok(runs) => {
            let result = AgentListResult {
                runs: runs.iter().map(to_run_view).collect(),
            };
            peer.respond(&req.id, &result).await;
        }
        Err(err) => {
            let error = ErrorObject::new(ErrorCode::STORE_ERROR, format!("读取运行树失败：{err}"));
            peer.respond_error(&req.id, &error).await;
        }
    }
}

/// `agent.get`：运行详情 + 直接子 run（P1-06）。
pub async fn get(peer: &Peer, state: &AppState, req: &Request) {
    let params: AgentGetParams = match parse_params(req.params.as_ref()) {
        Ok(params) => params,
        Err(err) => return peer.respond_error(&req.id, &err).await,
    };
    let Some(store) = state.store() else {
        let err = ErrorObject::new(ErrorCode::STORE_UNAVAILABLE, "会话库未就绪，无法读取运行");
        return peer.respond_error(&req.id, &err).await;
    };
    let run = match store.get_agent_run(&params.run_id).await {
        Ok(Some(run)) => run,
        Ok(None) => {
            let err = ErrorObject::new(
                ErrorCode::AGENT_RUN_NOT_FOUND,
                format!("运行不存在：{}", params.run_id),
            );
            return peer.respond_error(&req.id, &err).await;
        }
        Err(err) => {
            let error = ErrorObject::new(ErrorCode::STORE_ERROR, format!("读取运行失败：{err}"));
            return peer.respond_error(&req.id, &error).await;
        }
    };
    let children = match store
        .list_agent_runs(Some(&run.session_id), None, Some(200))
        .await
    {
        Ok(runs) => runs
            .iter()
            .filter(|child| child.parent_run_id.as_deref() == Some(run.id.as_str()))
            .map(to_run_view)
            .collect(),
        Err(err) => {
            let error = ErrorObject::new(ErrorCode::STORE_ERROR, format!("读取子运行失败：{err}"));
            return peer.respond_error(&req.id, &error).await;
        }
    };
    peer.respond(
        &req.id,
        &AgentGetResult {
            run: to_run_view(&run),
            children,
        },
    )
    .await;
}

/// `agent.send`：给在途运行投递一条消息（P1-06）。
pub async fn send(peer: &Peer, state: &AppState, req: &Request) {
    let params: AgentSendParams = match parse_params(req.params.as_ref()) {
        Ok(params) => params,
        Err(err) => return peer.respond_error(&req.id, &err).await,
    };
    if params.text.trim().is_empty() {
        let err = ErrorObject::invalid_params("消息正文不能为空");
        return peer.respond_error(&req.id, &err).await;
    }
    if params.text.len() > 4096 {
        let err = ErrorObject::invalid_params("消息正文超过 4 KiB 上限");
        return peer.respond_error(&req.id, &err).await;
    }
    let hub = state.agent();
    if !hub.is_live(&params.run_id) {
        let err = ErrorObject::new(
            ErrorCode::AGENT_RUN_NOT_FOUND,
            format!("运行不在途：{}", params.run_id),
        );
        return peer.respond_error(&req.id, &err).await;
    }
    let seq = hub.next_message_seq(&params.run_id);
    if !hub.push_message(&params.run_id, &params.text) {
        let err = ErrorObject::new(
            ErrorCode::AGENT_RUN_NOT_FOUND,
            format!("运行不在途：{}", params.run_id),
        );
        return peer.respond_error(&req.id, &err).await;
    }
    peer.notify(
        methods::event::AGENT_MESSAGE,
        &AgentMessageEvent {
            run_id: params.run_id.clone(),
            seq,
            from: "user".to_string(),
            to: params.run_id.clone(),
            text: params.text.clone(),
        },
    )
    .await;
    peer.respond(&req.id, &AgentSendResult { ok: true }).await;
}

fn to_run_view(run: &ai_ide_store::AgentRun) -> AgentRunView {
    AgentRunView {
        run_id: run.id.clone(),
        parent_run_id: run.parent_run_id.clone(),
        goal_id: run.goal_id.clone(),
        session_id: run.session_id.clone(),
        agent_id: run.agent_id.clone(),
        profile_id: run.profile_id.clone(),
        status: run.status,
        goal: run.goal.clone(),
        summary: run.summary.clone(),
        steps: run.steps,
        usage: run.usage.clone(),
        artifacts: run.artifacts.clone(),
        plan: run.plan.clone(),
        created_at_ms: run.created_at,
        finished_at_ms: run.finished_at,
    }
}

// ---------------------------------------------------------------------------
// agent.stop / agent.decide
// ---------------------------------------------------------------------------

pub async fn stop(peer: &Peer, state: &AppState, req: &Request) {
    let params: AgentStopParams = match parse_params(req.params.as_ref()) {
        Ok(params) => params,
        Err(err) => return peer.respond_error(&req.id, &err).await,
    };

    let result = match state.agent().cancel(&params.run_id) {
        Some(steps) => {
            info!(run_id = %params.run_id, steps, "已请求停止 agent 运行");
            AgentStopResult {
                ok: true,
                steps_done: steps,
            }
        }
        // 幂等：运行可能刚好自己收工了，也可能 id 早已作废。这里如实回 `ok:false`，
        // 而不是报一个「没有这个 run」的错误——UI 的停止按钮不该弹错误框。
        None => {
            debug!(run_id = %params.run_id, "停止未命中在途运行，按幂等返回");
            AgentStopResult {
                ok: false,
                steps_done: 0,
            }
        }
    };
    peer.respond(&req.id, &result).await;
}

pub async fn decide(peer: &Peer, state: &AppState, req: &Request) {
    let params: AgentDecideParams = match parse_params(req.params.as_ref()) {
        Ok(params) => params,
        Err(err) => return peer.respond_error(&req.id, &err).await,
    };

    let outcome = state.agent().resolve(
        &params.run_id,
        &params.approval_id,
        params.decision,
        params.reason.clone(),
    );
    match outcome {
        DecideOutcome::Accepted => {
            info!(
                run_id = %params.run_id,
                approval_id = %params.approval_id,
                decision = ?params.decision,
                "裁决已送达 agent 运行"
            );
            peer.respond(&req.id, &AgentDecideResult { ok: true }).await;
        }
        DecideOutcome::Unknown => {
            // 重复点击「允许」、询问已超时、运行已结束都会走到这里：不是错误。
            debug!(
                approval_id = %params.approval_id,
                "裁决未命中待决询问，按幂等返回 ok:false"
            );
            peer.respond(&req.id, &AgentDecideResult { ok: false })
                .await;
        }
        DecideOutcome::Mismatch => {
            let err = ErrorObject::new(
                ErrorCode::INVALID_PARAMS,
                format!("run_id 与询问不匹配：{}", params.approval_id),
            );
            peer.respond_error(&req.id, &err).await;
        }
    }
}

// ---------------------------------------------------------------------------
// 运行任务
// ---------------------------------------------------------------------------

/// 创建子 run 需要的运行期句柄（P1-05）。
///
/// 不直接持有 `AppState`：`AppState` 只在请求期间借用，而子 run 在 `tokio::spawn`
/// 之后才跑。这里只克隆真正需要的 `Arc` / `Store`，生命周期与进程一致。
#[derive(Clone)]
pub(crate) struct ChildSpawnContext {
    pub peer: Arc<Peer>,
    pub hub: Arc<AgentHub>,
    pub store: Option<Store>,
    pub mcp: Option<Arc<McpManager>>,
    pub plugins: Arc<Host>,
    pub llm: Option<Arc<LlmRuntime>>,
    pub parent_run_id: String,
    pub session_id: Option<String>,
    pub workspace: Arc<Workspace>,
    pub provider: Arc<dyn Provider>,
    pub model_ref: ModelRef,
}

/// 一次运行的上下文：把「跑完要用的东西」打成一包，免得函数参数一排排。
struct RunCtx {
    peer: Arc<Peer>,
    hub: Arc<AgentHub>,
    run_id: String,
    agent_id: String,
    profile_id: String,
    /// 父 run；根运行为 None，子 run 用于 wait_any 归组。
    parent_run_id: Option<String>,
    /// 本次运行的预设：提示词已用于首轮，工具裁剪 / 权限 / 上限在这里取。
    profile: AgentProfile,
    /// 关联的长期目标（P4-01）：成功结束后推进轮次，达到上限自动 completed。
    goal_id: Option<String>,
    /// 本次运行产生的产物（检查点 / worktree 等）；结束时落 `agent_run.artifacts`。
    artifacts: Arc<Mutex<Vec<AgentArtifact>>>,
    /// 本次运行使用的技能：自动续跑沿用，避免下一轮丢掉技能。
    skill_id: Option<String>,
    /// 本次运行创建的 worktree（P4-05）；结束时提交到分支，原工作区不动。
    worktree: Option<std::path::PathBuf>,
    /// 本次运行累计 token 用量；落库与目标预算用。
    usage: Arc<Mutex<Option<TokenUsage>>>,
    /// 根运行的 AppState；自动续跑要复用它重新走 `agent.start`。子 run 为 None。
    state: Option<Arc<AppState>>,
    model_ref: ModelRef,
    /// 子 run 覆盖模型时按 provider_id 重新取用（P1-05）。
    llm: Option<Arc<LlmRuntime>>,
    mode: AgentMode,
    /// 原样回落：M4 还没有会话持久化，留作下一片切片的入口。
    session_id: Option<String>,
    limits: RunLimits,
    override_rules: AgentPermissionOverride,
    steps: Arc<AtomicU32>,
    cancelled: Arc<AtomicBool>,
    cancel: CancelToken,
    /// 下一轮边界注入的消息（`send_message` / `agent.send`）。
    inbox: Arc<Mutex<Vec<String>>>,
    /// 是否为子 Agent：持久化时标 `is_subagent = true`，不进入父会话历史。
    is_subagent: bool,
    /// 会话库句柄：Agent 改文件前拍的检查点要记一条审计（M5 切片五）。
    /// 启动时库没连上就是 `None`，此时只是少一条审计，不影响运行。
    store: Option<Store>,
    /// MCP 连接管理器（M7 切片二）。每次运行**现取**一份工具快照注入注册表：
    /// 这样「本次运行开始前刚连上的 Server」的工具立刻可用，而运行中途断连的
    /// Server 也只会在真正调用时报 8003 / 8004，不会让整次运行崩掉。
    mcp: Option<Arc<McpManager>>,
    /// 插件宿主（P3）。与 `mcp` 同样**现取**：注册表在每次运行开头重建，
    /// 运行前刚装载的插件立刻可用；中途卸载/崩溃的插件只会在调用时报错，
    /// 不会把已经建好的注册表变成幽灵工具。
    plugins: Arc<Host>,
}

/// 创建一个子 run 并立即返回 id（P1-05）。
///
/// 注册与深度/子数/总并发判定是同步的，所以 `spawn` 能马上告诉模型 run_id；
/// 落库与首轮模型调用在后台任务里做，不占住父 Agent 的工具调用。
pub(crate) fn spawn_child(
    context: &ChildSpawnContext,
    profile_id: &str,
    goal: &str,
) -> Result<String, AgentError> {
    let profile =
        ai_ide_agent::profile::profile(profile_id).ok_or_else(|| AgentError::ToolFailed {
            tool: "spawn_agent".to_string(),
            message: format!("未知的 Agent 预设：{profile_id}"),
        })?;
    let parent_depth = context
        .hub
        .depth_of(&context.parent_run_id)
        .ok_or_else(|| AgentError::ToolFailed {
            tool: "spawn_agent".to_string(),
            message: "父 run 不在途，无法派子 Agent".to_string(),
        })?;
    let depth = parent_depth + 1;
    if depth > MAX_RUN_DEPTH {
        return Err(AgentError::ToolFailed {
            tool: "spawn_agent".to_string(),
            message: format!("子 Agent 深度超限（最大 {MAX_RUN_DEPTH}）"),
        });
    }

    let run_id = Uuid::new_v4().to_string();
    let model_ref = profile
        .model
        .clone()
        .unwrap_or_else(|| context.model_ref.clone());
    let provider = if model_ref.provider_id == context.model_ref.provider_id {
        Arc::clone(&context.provider)
    } else {
        context
            .llm
            .as_ref()
            .and_then(|llm| llm.registry().get(&model_ref.provider_id))
            .ok_or_else(|| AgentError::ToolFailed {
                tool: "spawn_agent".to_string(),
                message: format!("子 Agent 的 Provider 未配置：{}", model_ref.provider_id),
            })?
    };

    let steps = Arc::new(AtomicU32::new(0));
    let cancelled = Arc::new(AtomicBool::new(false));
    let cancel = CancelToken::new();
    let inbox = Arc::new(Mutex::new(Vec::new()));
    let entry = RunEntry {
        steps: Arc::clone(&steps),
        cancelled: Arc::clone(&cancelled),
        cancel: cancel.clone(),
        parent: Some(context.parent_run_id.clone()),
        children: Vec::new(),
        depth,
        agent_id: profile.id.clone(),
        profile_id: profile.id.clone(),
        goal: goal.to_string(),
        inbox: Arc::clone(&inbox),
    };
    context
        .hub
        .register_run(&run_id, Some(&context.parent_run_id), depth, entry)
        .map_err(|reason| AgentError::ToolFailed {
            tool: "spawn_agent".to_string(),
            message: match reason {
                RegisterError::ChildrenLimit => "单个 Lead 的子 Agent 已达上限（4）".to_string(),
                RegisterError::DepthExceeded => "子 Agent 深度超限（最大 2）".to_string(),
                RegisterError::RunLimit => "在途 Agent 已达总并发上限（8）".to_string(),
                RegisterError::Busy => "run_id 冲突，请重试".to_string(),
            },
        })?;

    let child_ctx = RunCtx {
        peer: Arc::clone(&context.peer),
        hub: Arc::clone(&context.hub),
        run_id: run_id.clone(),
        agent_id: profile.id.clone(),
        profile_id: profile.id.clone(),
        parent_run_id: Some(context.parent_run_id.clone()),
        profile: profile.clone(),
        goal_id: None,
        skill_id: None,
        artifacts: Arc::new(Mutex::new(Vec::new())),
        worktree: None,
        usage: Arc::new(Mutex::new(None)),
        state: None,
        model_ref: model_ref.clone(),
        llm: context.llm.clone(),
        mode: AgentMode::Agent,
        session_id: context.session_id.clone(),
        limits: profile.limits,
        override_rules: AgentPermissionOverride::default(),
        steps,
        cancelled,
        cancel,
        inbox,
        is_subagent: true,
        store: context.store.clone(),
        mcp: context.mcp.clone(),
        plugins: Arc::clone(&context.plugins),
    };
    let peer = Arc::clone(&context.peer);
    let workspace = Arc::clone(&context.workspace);
    let store = context.store.clone();
    let goal = goal.to_string();
    let session = context.session_id.clone();
    let parent = context.parent_run_id.clone();
    let agent_id = profile.id.clone();
    let profile_id = profile.id.clone();

    tokio::spawn(async move {
        if let (Some(store), Some(session)) = (&store, &session) {
            let run = NewAgentRun::new(session, &agent_id, &profile_id, &goal)
                .with_id(&child_ctx.run_id)
                .with_parent(&parent)
                .with_workspace_path(workspace.root.to_string_lossy().to_string());
            if let Err(err) = store.insert_agent_run(run).await {
                warn!(run_id = %child_ctx.run_id, error = %err, "子 Agent 落库失败");
            }
            if let Err(err) = store
                .append_message(NewMessage::user(session, &goal).with_agent(
                    &agent_id,
                    &child_ctx.run_id,
                    true,
                ))
                .await
            {
                warn!(run_id = %child_ctx.run_id, error = %err, "子 Agent 用户消息落库失败");
            }
        }
        peer.notify(
            methods::event::AGENT_STARTED,
            &AgentStartedEvent {
                run_id: child_ctx.run_id.clone(),
                parent_run_id: Some(parent),
                session_id: session,
                agent_id,
                profile_id,
                goal: goal.clone(),
                mode: AgentMode::Agent,
            },
        )
        .await;
        let messages = vec![
            ChatMessage {
                role: ChatRole::System,
                content: child_ctx.profile.system_prompt.clone(),
                attachments: Vec::new(),
                tool_calls: Vec::new(),
                tool_call_id: None,
            },
            ChatMessage {
                role: ChatRole::User,
                content: goal,
                attachments: Vec::new(),
                tool_calls: Vec::new(),
                tool_call_id: None,
            },
        ];
        drive_run(child_ctx, provider, Some(workspace), messages).await;
    });
    Ok(run_id)
}

///
/// 无论成功、失败还是被取消，收尾事件都从**这里**发出——这就是「恰好一条
/// `agent.finished`」的实现点。
async fn drive_run(
    ctx: RunCtx,
    provider: Arc<dyn Provider>,
    workspace: Option<Arc<Workspace>>,
    messages: Vec<ChatMessage>,
) {
    let model = ProviderTurn {
        provider,
        model_ref: ctx.model_ref.clone(),
        params: ChatParams::default(),
        tools: ctx.mode != AgentMode::Chat,
        cancel: ctx.cancel.clone(),
    };

    let (status, summary) = if ctx.mode == AgentMode::Chat {
        single_turn(&model, messages, &ctx).await
    } else {
        match workspace.as_ref() {
            Some(workspace) => run_loop(&model, &ctx, workspace, messages).await,
            None => (
                AgentRunStatus::Failed,
                Some("尚未打开工作区，无法运行工具".to_string()),
            ),
        }
    };

    let steps = ctx.steps.load(Ordering::SeqCst);
    // P4-05：隔离运行结束时把 worktree 改动提交到 aiide/run-* 分支，原工作区不动。
    if let (Some(path), Some(state)) = (&ctx.worktree, &ctx.state) {
        match state.git().repo_for(path) {
            Ok(repo) => match repo.commit_all(&format!("aiide run {}", ctx.run_id)) {
                Ok(true) => {
                    info!(run_id = %ctx.run_id, path = %path.display(), "worktree 改动已提交")
                }
                Ok(false) => info!(run_id = %ctx.run_id, "worktree 无改动"),
                Err(err) => warn!(run_id = %ctx.run_id, error = %err, "worktree 提交失败"),
            },
            Err(err) => warn!(run_id = %ctx.run_id, error = %err, "打开 worktree 仓库失败"),
        }
    }
    let usage = ctx
        .usage
        .lock()
        .unwrap_or_else(|err| err.into_inner())
        .clone();
    let cost_micros = usage.as_ref().map(estimate_cost_micros).unwrap_or(0);
    let mut artifacts = ctx
        .artifacts
        .lock()
        .unwrap_or_else(|err| err.into_inner())
        .clone();
    if ctx.worktree.is_some() {
        let branch = format!("aiide/run-{}", short_run_id(&ctx.run_id));
        if !artifacts.iter().any(|item| item.kind == "worktree") {
            artifacts.push(AgentArtifact {
                id: branch.clone(),
                kind: "worktree".to_string(),
                title: format!("隔离分支 {branch}"),
                path: None,
                content: None,
            });
        }
    }
    let usage_json = usage.as_ref().map(|value| {
        serde_json::json!({
            "input_tokens": value.input_tokens,
            "output_tokens": value.output_tokens,
            "total_tokens": value.total(),
        })
    });
    // 先收尾运行树，再发事件：`agent.list` 与 UI 的 finished 处理看到的终态一致。
    if let Some(store) = &ctx.store {
        if let Err(err) = store
            .finish_agent_run(
                &ctx.run_id,
                status,
                summary.as_deref(),
                steps,
                usage_json.as_ref(),
                &artifacts,
                None,
            )
            .await
        {
            warn!(run_id = %ctx.run_id, error = %err, "Agent 运行收尾落库失败");
        }
    }
    // P4-01：只有成功结束才推进目标轮次；失败/取消保持 active，交给用户或续跑策略判断。
    if status == AgentRunStatus::Completed {
        if let (Some(store), Some(goal_id)) = (&ctx.store, ctx.goal_id.as_deref()) {
            if let Err(err) = store
                .advance_goal(
                    goal_id,
                    &ctx.run_id,
                    ctx.steps.load(Ordering::SeqCst),
                    usage.as_ref().map(TokenUsage::total).unwrap_or(0),
                    cost_micros,
                )
                .await
            {
                warn!(goal_id, run_id = %ctx.run_id, error = %err, "目标轮次推进失败");
            } else if let Ok(Some(goal)) = store.get_goal(goal_id).await {
                let rounds_left = goal.rounds < goal.max_rounds;
                let steps_left = goal.max_steps == 0 || goal.steps_used < goal.max_steps;
                let tokens_left = goal.token_budget == 0 || goal.tokens_used < goal.token_budget;
                let cost_left =
                    goal.cost_budget_micros == 0 || goal.cost_used_micros < goal.cost_budget_micros;
                if goal.status == "active" && rounds_left && steps_left && tokens_left && cost_left
                {
                    if let Some(state) = ctx.state.clone() {
                        let peer = Arc::clone(&ctx.peer);
                        let remaining_steps = if goal.max_steps > 0 {
                            Some((goal.max_steps - goal.steps_used).max(1) as u32)
                        } else {
                            None
                        };
                        let params = AgentStartParams {
                            session_id: ctx.session_id.clone(),
                            model_ref: ctx.model_ref.clone(),
                            goal: goal.objective.clone(),
                            mode: ctx.mode,
                            context_refs: Vec::new(),
                            max_steps: remaining_steps,
                            permissions_override: Some(ctx.override_rules.clone()),
                            workspace_id: None,
                            profile_id: Some(ctx.profile_id.clone()),
                            history_limit: None,
                            skill_id: ctx.skill_id.clone(),
                            goal_id: Some(goal.id.clone()),
                            worktree: false,
                        };
                        let Ok(value) = serde_json::to_value(params) else {
                            return;
                        };
                        let req = Request {
                            jsonrpc: "2.0".to_string(),
                            id: format!("goal-auto-{}", uuid::Uuid::new_v4()),
                            method: methods::agent::START.to_string(),
                            params: Some(value),
                        };
                        crate::background::enqueue_agent_start(peer, state, req);
                    }
                }
            }
        }
    }
    // 先摘登记再发事件：登记表里留一条已结束的运行，会让同 id 的停止请求误命中。
    // wait_agent 的结果先写，保证「收到 finished 事件」与「wait 能拿到摘要」一致。
    let status_text = match status {
        AgentRunStatus::Completed => "completed",
        AgentRunStatus::Failed => "failed",
        AgentRunStatus::Cancelled => "cancelled",
        AgentRunStatus::Running | AgentRunStatus::Interrupted => "failed",
    };
    ctx.hub.complete_run(
        &ctx.run_id,
        ctx.parent_run_id.clone(),
        status_text,
        summary.clone(),
        steps,
    );
    ctx.hub.finish_run(&ctx.run_id);
    ctx.peer
        .notify(
            methods::event::AGENT_FINISHED,
            &AgentFinishedEvent {
                run_id: ctx.run_id.clone(),
                status,
                steps,
                summary,
                parent_run_id: None,
                usage: None,
                artifacts: Vec::new(),
            },
        )
        .await;
    info!(
        run_id = %ctx.run_id,
        agent_id = %ctx.agent_id,
        profile_id = %ctx.profile_id,
        session_id = ?ctx.session_id,
        status = ?status,
        steps,
        "agent 运行结束"
    );
}

/// `chat` 模式：一次模型调用，不跑工具。
async fn single_turn(
    model: &ProviderTurn,
    messages: Vec<ChatMessage>,
    ctx: &RunCtx,
) -> (AgentRunStatus, Option<String>) {
    let request = TurnRequest {
        messages,
        tools: Vec::new(),
    };
    match model.complete(request).await {
        Ok(reply) => {
            let status = if ctx.cancelled.load(Ordering::SeqCst) {
                AgentRunStatus::Cancelled
            } else {
                AgentRunStatus::Completed
            };
            (status, non_empty(reply.content))
        }
        Err(err) => (AgentRunStatus::Failed, Some(err.to_string())),
    }
}

/// `agent` / `inline` 模式：跑完整闭环（模型 → 工具 → 模型）。
/// P5-01 的 `present` 工具：把一段 Markdown/文本发布成本次运行的 `document` 产物。
struct PresentTool {
    artifacts: Arc<Mutex<Vec<AgentArtifact>>>,
}

impl Tool for PresentTool {
    fn name(&self) -> &str {
        "present"
    }

    fn description(&self) -> &str {
        "把要交付给用户的文档/报告发布成运行产物卡片。title 是标题，content 是正文（Markdown/纯文本）。"
    }

    fn parameters(&self) -> serde_json::Value {
        serde_json::json!({
            "type": "object",
            "properties": {
                "title": { "type": "string", "description": "产物标题" },
                "content": { "type": "string", "description": "产物正文（Markdown/纯文本）" }
            },
            "required": ["title", "content"],
            "additionalProperties": false
        })
    }

    fn read_only(&self) -> bool {
        true
    }

    fn call(
        &self,
        _ctx: &ToolContext<'_>,
        args: &serde_json::Value,
    ) -> Result<ToolOutcome, AgentError> {
        let title = args
            .get("title")
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| AgentError::BadArgs {
                tool: self.name().to_string(),
                reason: "title 不能为空".to_string(),
            })?;
        let content = args
            .get("content")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| AgentError::BadArgs {
                tool: self.name().to_string(),
                reason: "content 不能为空".to_string(),
            })?;
        let artifact = AgentArtifact {
            id: Uuid::new_v4().to_string(),
            kind: "document".to_string(),
            title: title.to_string(),
            path: None,
            content: Some(content.to_string()),
        };
        if let Ok(mut artifacts) = self.artifacts.lock() {
            artifacts.push(artifact);
        }
        Ok(ToolOutcome::new(format!(
            "已发布产物「{title}」（{} 字符）",
            content.chars().count()
        )))
    }
}

async fn run_loop(
    model: &ProviderTurn,
    ctx: &RunCtx,
    workspace: &Arc<Workspace>,
    messages: Vec<ChatMessage>,
) -> (AgentRunStatus, Option<String>) {
    // 核心八工具 + 当前已连接的 MCP 工具 + 已装载插件的工具。注入点放在这里而不是
    // 启动时一次性建表：连接与装载状态都是会变的，注册表若做成全局单例，新连上的
    // Server / 刚装载的插件就得等下次重启才生效。
    let registry = ToolRegistry::core().with_tool(Box::new(PresentTool {
        artifacts: Arc::clone(&ctx.artifacts),
    }));
    let registry = crate::mcp_tools::inject(registry, ctx.mcp.as_ref());
    let registry = crate::plugin_tools::inject(registry, Some(&ctx.plugins));
    // P1-02/03：按预设裁剪**注入之后**的完整注册表，MCP / 插件工具名也能被通配
    // 规则命中；被裁工具进 4106 通道，模型不会反复猜一个它根本没有的名字。
    let registry = registry.filtered(&ctx.profile.tool_filter);
    // P1-05：只有 orchestrator 预设在 schema 里看到编排工具；能力对象按 run 构造，
    // 里面带父 run id / 会话 / Provider，子 run 才能在同一棵树上继续。
    let orchestrator = ctx.profile.orchestrator.then(|| {
        crate::agent_tools::ChildOrchestrator::new(ChildSpawnContext {
            peer: Arc::clone(&ctx.peer),
            hub: Arc::clone(&ctx.hub),
            store: ctx.store.clone(),
            mcp: ctx.mcp.clone(),
            plugins: Arc::clone(&ctx.plugins),
            llm: ctx.llm.clone(),
            parent_run_id: ctx.run_id.clone(),
            session_id: ctx.session_id.clone(),
            workspace: Arc::clone(workspace),
            provider: Arc::clone(&model.provider),
            model_ref: ctx.model_ref.clone(),
        })
    });
    let registry = if orchestrator.is_some() {
        crate::agent_tools::inject(registry)
    } else {
        registry
    };
    // P1-03：写审批开关。预设 `AcceptEdits` 或 `setting` 的 `auto` 都让写类免问；
    // 设置按工作区记忆，默认仍是 ADR-04 的逐次 `Ask`。
    let mut accept_edits = ctx.profile.permission == PermissionMode::AcceptEdits;
    if let Some(store) = &ctx.store {
        let key = format!("agent.write_approval:{}", workspace.root.to_string_lossy());
        if let Ok(Some(value)) = store.get_setting(&key).await {
            accept_edits = value == "auto";
        }
    }
    let mut read_tools = crate::plugin_tools::read_tool_names(&ctx.plugins);
    read_tools.push("present".to_string());
    if let Some(mcp) = &ctx.mcp {
        read_tools.extend(crate::mcp_tools::read_tool_names(mcp));
    }
    let gate = PermissionGate::with_decider(PeerDecider {
        peer: Arc::clone(&ctx.peer),
        hub: Arc::clone(&ctx.hub),
        run_id: ctx.run_id.clone(),
        allow: ctx.override_rules.allow_tools.clone(),
        deny: ctx.override_rules.deny_tools.clone(),
        seq: AtomicU64::new(1),
    })
    .with_extra_read_tools(read_tools)
    .with_accept_edits(accept_edits)
    .with_timeout(APPROVAL_TIMEOUT);

    // 免问规则落盘（M5 切片六）：`allow_always` 在闸门里命中时就记进库，重启后
    // 由 `seed_always` 灌回来——否则「总是允许」只是这一次进程的承诺。
    // 库里读不到就按空集合起跑，最多是再问一遍。
    let gate = if let Some(store) = &ctx.store {
        let scope = permission_api::scope_for_root(workspace.root.to_string_lossy().as_ref());
        let seeded = permission_api::seed_gate(&gate, store, Some(scope.as_str())).await;
        if seeded > 0 {
            debug!(seeded, scope = %scope, "已灌入历史免问规则");
        }
        gate.with_recorder(permission_api::StoreRecorder::new(store.clone()))
    } else {
        gate
    };

    // Agent 改动前的自动检查点（M5 切片五）：懒建目录，一次运行里同一文件只拍一次，
    // 一个文件都没改就什么都不留。记录器初始化失败只告警——少一份快照不该让整次
    // 运行作废。
    let recorder = match CheckpointRecorder::new(
        CheckpointStore::from_env(),
        workspace.root.clone(),
        ctx.session_id.clone(),
        &ctx.run_id,
    ) {
        Ok(recorder) => Some(recorder),
        Err(err) => {
            warn!(error = %err, "检查点记录器初始化失败，本次运行不留快照");
            None
        }
    };

    let skill_sources = match &ctx.store {
        Some(store) => plugin_skill_sources(store).await,
        None => Vec::new(),
    };
    let tool_ctx = ToolContext::new(workspace)
        .with_cancel(ctx.cancelled.as_ref())
        .with_skill_sources(&skill_sources);
    let tool_ctx = match orchestrator.as_ref() {
        Some(orchestrator) => tool_ctx.with_orchestrator(orchestrator),
        None => tool_ctx,
    };
    let events = crate::agent_events::RunEvents::new(Arc::clone(&ctx.peer), &ctx.run_id)
        .with_store(ctx.store.clone(), ctx.session_id.clone());
    let plan = events.plan_handle();
    let hooks = Hooks::load(&workspace.root);
    let mut runner = AgentLoop::new(model, &registry)
        .with_gate(&gate)
        .with_limits(ctx.limits)
        .with_progress(&ctx.steps)
        .with_inbox(ctx.inbox.as_ref())
        .with_events(&events);
    if let Some(hooks) = hooks.as_ref() {
        runner = runner.with_hooks(hooks);
    }
    if let Some(recorder) = &recorder {
        runner = runner.with_write_hook(recorder);
    }

    let outcome = runner
        .run_cancellable(&tool_ctx, messages, &ctx.cancelled)
        .await;
    if let Ok(outcome) = &outcome {
        if let Ok(mut slot) = ctx.usage.lock() {
            *slot = outcome.usage.clone();
        }
    }

    // M9 P0：本轮新增的助手 / 工具消息落库。放在检查点之前也行，但放在
    // 「检查点定稿」之前能让审计与消息的顺序更接近真实发生顺序。
    if let Ok(outcome) = &outcome {
        persist_outcome(ctx, outcome).await;
    }

    // P2-05：计划事件已经实时推送；运行结束后把最后一份计划落到 `agent_run.plan_json`。
    if let Some(store) = &ctx.store {
        let tasks = plan.lock().unwrap_or_else(|err| err.into_inner()).clone();
        if !tasks.is_empty() {
            if let Err(err) = store.update_agent_run_plan(&ctx.run_id, &tasks).await {
                warn!(run_id = %ctx.run_id, error = %err, "Agent 计划落库失败");
            }
        }
    }

    // 收工即定稿：把这一轮改过的文件落成一份检查点，并留一条审计。
    // 必须在 `outcome` 分支前做——被取消 / 撞上限的运行同样改过磁盘，同样该能回滚。
    if let Some(recorder) = &recorder {
        if let Some(checkpoint_id) = recorder.finish() {
            if let Ok(mut artifacts) = ctx.artifacts.lock() {
                artifacts.push(AgentArtifact {
                    id: checkpoint_id.clone(),
                    kind: "checkpoint".to_string(),
                    title: format!(
                        "检查点 {}（run {} 改动前）",
                        checkpoint_id,
                        short_run_id(&ctx.run_id)
                    ),
                    path: None,
                    content: None,
                });
            }
            if let Some(store) = &ctx.store {
                audit_api::record(
                    store,
                    NewAuditEvent::core(
                        audit_kind::CHECKPOINT_CREATED,
                        format!("Agent 改动前自动留痕（run {}）", short_run_id(&ctx.run_id)),
                    )
                    .with_session(ctx.session_id.as_deref().unwrap_or_default())
                    .with_detail(serde_json::json!({
                        "checkpoint_id": checkpoint_id,
                        "run_id": ctx.run_id,
                        "workspace_root": workspace.root.display().to_string(),
                        "origin": "agent",
                    })),
                )
                .await;
            }
            info!(run_id = %ctx.run_id, checkpoint_id = %checkpoint_id, "已留下 Agent 自动检查点");
        }
    }

    match outcome {
        Ok(outcome) => match outcome.stop_reason {
            StopReason::Completed => (
                AgentRunStatus::Completed,
                last_assistant_text(&outcome.messages),
            ),
            StopReason::Cancelled { .. } => (
                AgentRunStatus::Cancelled,
                last_assistant_text(&outcome.messages),
            ),
            StopReason::MaxRounds { .. } | StopReason::MaxSteps { .. } => {
                (AgentRunStatus::Failed, Some(exhausted_summary(&outcome)))
            }
        },
        Err(err) => (AgentRunStatus::Failed, Some(err.to_string())),
    }
}

/// 模型回复的最后一段人话（收尾用）。
fn last_assistant_text(messages: &[ChatMessage]) -> Option<String> {
    messages
        .iter()
        .rfind(|item| item.role == ChatRole::Assistant)
        .and_then(|item| non_empty(item.content.clone()))
}

/// 费用估算：按「美元 / 1M token」单价换算成微美元。
///
/// `cost_micros = tokens * price_per_million`（因为 1M token 的百万分之一 = 1 token，
/// 1 美元 = 1e6 微美元，两个 1e6 约掉）。价格由环境变量提供，缺省 0（不估费）。
fn estimate_cost_micros(usage: &TokenUsage) -> u64 {
    let price = |name: &str| {
        std::env::var(name)
            .ok()
            .and_then(|value| value.parse::<f64>().ok())
            .filter(|value| value.is_finite() && *value >= 0.0)
            .unwrap_or(0.0)
    };
    let input = price("AIIDE_PRICE_INPUT_PER_M");
    let output = price("AIIDE_PRICE_OUTPUT_PER_M");
    let micros = usage.input_tokens as f64 * input + usage.output_tokens as f64 * output;
    micros.round().max(0.0) as u64
}

/// 取 run_id 前 8 位：检查点标题要短到能在列表里一眼看完。
fn short_run_id(run_id: &str) -> &str {
    run_id.get(..8).unwrap_or(run_id)
}

/// 撞上限时给用户的一句交代。
fn exhausted_summary(outcome: &RunOutcome) -> String {
    let note = match outcome.stop_reason {
        StopReason::MaxRounds { rounds } => format!("已用满 {rounds} 轮仍未收工"),
        StopReason::MaxSteps { steps } => format!("已用满 {steps} 步仍未收工"),
        _ => "运行未收敛".to_string(),
    };
    match last_assistant_text(&outcome.messages) {
        Some(text) => format!("{note}；模型最后说：{text}"),
        None => note,
    }
}

/// 去掉空白后为空的字符串当作「没有内容」。
fn non_empty(text: String) -> Option<String> {
    if text.trim().is_empty() {
        None
    } else {
        Some(text)
    }
}

// ---------------------------------------------------------------------------
// 模型流 → 一轮回复
// ---------------------------------------------------------------------------

/// 把 [`Provider::chat_stream`] 的增量事件攒成一条完整的模型回复。
struct ProviderTurn {
    provider: Arc<dyn Provider>,
    model_ref: ModelRef,
    params: ChatParams,
    /// `chat` 模式不带工具声明，模型也就不会请求工具。
    tools: bool,
    cancel: CancelToken,
}

#[async_trait]
impl ModelTurn for ProviderTurn {
    async fn complete(&self, request: TurnRequest) -> Result<TurnReply, AgentError> {
        let chat = ChatRequest {
            model: self.model_ref.clone(),
            messages: request.messages,
            tools: if self.tools {
                request.tools
            } else {
                Vec::new()
            },
            tool_choice: if self.tools {
                Some(ToolChoice::Auto)
            } else {
                None
            },
            params: self.params.clone(),
        };

        let (tx, mut rx) = unbounded_channel::<StreamEvent>();
        let provider = Arc::clone(&self.provider);
        let cancel = self.cancel.clone();
        let upstream = tokio::spawn(async move { provider.chat_stream(chat, tx, cancel).await });

        let mut content = String::new();
        let mut calls: Vec<PendingCall> = Vec::new();
        while let Some(event) = rx.recv().await {
            match event {
                StreamEvent::Delta { text } => content.push_str(&text),
                // 思维链不回灌：它是给人看的，不是对话历史的一部分。
                StreamEvent::Reasoning { text } => debug!(chars = text.len(), "思维链片段已忽略"),
                StreamEvent::ToolCall {
                    index,
                    id,
                    name,
                    arguments_delta,
                } => {
                    let slot = index as usize;
                    if calls.len() <= slot {
                        calls.resize(slot + 1, PendingCall::default());
                    }
                    if let Some(call) = calls.get_mut(slot) {
                        call.apply(id, name, arguments_delta);
                    }
                }
                StreamEvent::Usage(_) => {}
                StreamEvent::Finished { .. } => {}
            }
        }

        let usage = match upstream.await {
            Ok(Ok(final_usage)) => Some(final_usage),
            // 取消不是故障：返回一条空回复，循环下一轮开头就会看到取消旗标并收手。
            // 这里若报错，用户自己按的「停止」会被当成运行失败。
            Ok(Err(LlmError::Cancelled)) => return Ok(TurnReply::text_only(String::new())),
            Ok(Err(err)) => return Err(AgentError::Model(err.to_string())),
            Err(join_err) => {
                return Err(AgentError::Model(format!(
                    "模型接入任务异常退出：{join_err}"
                )))
            }
        };

        let tool_calls = calls
            .into_iter()
            .filter_map(PendingCall::finish)
            .collect::<Vec<_>>();
        Ok(
            TurnReply::with_tool_calls(content, tool_calls).with_usage(usage.map(|value| {
                TokenUsage {
                    input_tokens: value.prompt_tokens,
                    output_tokens: value.completion_tokens,
                }
            })),
        )
    }
}

/// 攒在一半的工具调用：首帧带 id / name，后续帧只有参数片段。
#[derive(Default, Clone)]
struct PendingCall {
    id: String,
    name: String,
    arguments: String,
}

impl PendingCall {
    fn apply(&mut self, id: Option<String>, name: Option<String>, arguments_delta: String) {
        if let Some(id) = id {
            self.id = id;
        }
        if let Some(name) = name {
            self.name = name;
        }
        self.arguments.push_str(&arguments_delta);
    }

    /// 收块：没有名字的残块丢掉（派发不出去，留着只会变成一条「未注册的工具」回灌）。
    fn finish(self) -> Option<ChatToolCall> {
        if self.name.is_empty() {
            return None;
        }
        let id = if self.id.is_empty() {
            // 上游没给 id 时兜一个：工具结果消息要靠它配对，缺了会让配对整个错位。
            format!("call-{}", Uuid::new_v4())
        } else {
            self.id
        };
        Some(ChatToolCall {
            id,
            name: self.name,
            arguments: self.arguments,
        })
    }
}

// ---------------------------------------------------------------------------
// 审批
// ---------------------------------------------------------------------------

/// 把审批询问送到主进程、等用户点一次的裁决者。
pub(crate) struct PeerDecider {
    peer: Arc<Peer>,
    hub: Arc<AgentHub>,
    run_id: String,
    /// `permissions_override.allow_tools`：直接放行，不打扰用户。
    allow: Vec<String>,
    /// `permissions_override.deny_tools`：直接拒绝，优先于 `allow`。
    deny: Vec<String>,
    /// 同一运行内的询问序号，保证 `approval_id` 不重。
    seq: AtomicU64,
}

/// 插件写侧（P4 切片三）专用的询问编号前缀。
///
/// 插件写盘发生在任何 agent 运行之外（用户直接 `plugin.call`），没有 `run_id`
/// 可用。这里给一个固定运行名：回执仍按 `approval_id` 派发，UI 会把事件里的
/// `run_id` 原样带回来，所以固定名不会串到别的运行上——`AgentHub::resolve`
/// 先按 `approval_id` 找登记，再核对 `run_id`，两者都对得上才入账。
pub(crate) const PLUGIN_HOST_RUN_ID: &str = "plugin-host";

impl PeerDecider {
    /// 给插件写侧造一个：不认覆盖表（那是单次运行的语义），只负责问。
    pub(crate) fn for_plugin_host(peer: Arc<Peer>, hub: Arc<AgentHub>) -> Self {
        Self {
            peer,
            hub,
            run_id: PLUGIN_HOST_RUN_ID.to_string(),
            allow: Vec::new(),
            deny: Vec::new(),
            seq: AtomicU64::new(1),
        }
    }
}

#[async_trait]
impl Decider for PeerDecider {
    async fn decide(&self, request: &ApprovalRequest) -> Option<ApprovalReply> {
        debug!(
            run_id = %self.run_id,
            tool = %request.tool,
            path = ?request.path,
            "审批询问进入裁决者"
        );
        // 覆盖表先判，且**拒绝优先**：口径与协议注释一致（`deny_tools` 优先于
        // `allow_tools`）。覆盖表只作用于「本来要问一声」的调用——闸门的硬拒
        // （越界路径、敏感路径、高危命令）根本不会走到这里，翻不动。
        if self.deny.iter().any(|name| name == &request.tool) {
            debug!(run_id = %self.run_id, tool = %request.tool, "权限覆盖表判拒，未打扰用户");
            return Some(ApprovalReply::with_reason(
                ApprovalDecision::DenyWithReason,
                "本次运行的权限覆盖表把它列为拒绝",
            ));
        }
        if self.allow.iter().any(|name| name == &request.tool) {
            debug!(run_id = %self.run_id, tool = %request.tool, "权限覆盖表放行，未打扰用户");
            return Some(ApprovalReply::new(ApprovalDecision::AllowOnce));
        }

        let approval_id = format!(
            "{}-{}",
            self.run_id,
            self.seq.fetch_add(1, Ordering::Relaxed)
        );
        let (tx, mut rx) = oneshot::channel::<ApprovalReply>();
        if !self.hub.register_approval(&approval_id, &self.run_id, tx) {
            warn!(approval_id = %approval_id, "审批 id 冲突，按拒绝处理");
            return None;
        }

        self.peer
            .notify(
                methods::event::AGENT_APPROVAL_REQUIRED,
                &AgentApprovalRequiredEvent {
                    run_id: self.run_id.clone(),
                    approval_id: approval_id.clone(),
                    tool: request.tool.clone(),
                    args: approval_args(request),
                    risk: risk_of(&request.tool),
                    reason: request.reason.clone(),
                    deadline_ms: crate::state::now_ms() + APPROVAL_TIMEOUT.as_millis() as i64,
                },
            )
            .await;

        // 一边等用户点，一边盯着取消旗标：用户按「停止」之后，不该再等满超时。
        //
        // 没有旗标就不盯（插件宿主那条：询问发生在任何运行之外，`is_stopped`
        // 对它会答「已停止」，照搬就是秒拒）。等不到回执仍有闸门超时兜底。
        let cancel_flag = self.hub.cancelled_flag(&self.run_id);
        let reply = loop {
            tokio::select! {
                reply = &mut rx => break reply.ok(),
                _ = tokio::time::sleep(CANCEL_POLL) => {
                    let stopped = cancel_flag
                        .as_ref()
                        .is_some_and(|flag| flag.load(Ordering::SeqCst));
                    if stopped {
                        debug!(approval_id = %approval_id, "运行已停止，审批按判拒收手");
                        break None;
                    }
                }
            }
        };
        self.hub.take_approval(&approval_id);
        reply
    }
}

/// 给 UI 展示的调用参数。
///
/// 闸门只把「目标路径」与「命令行」两样东西交出来（`ApprovalRequest` 的全部字段），
/// 因此这里也只展示这两样——不臆造工具自己的完整参数。
fn approval_args(request: &ApprovalRequest) -> serde_json::Value {
    // M9：写盘默认审批后，审批卡必须能看到完整参数（内容 / old_string 等），
    // 只给路径等于让人盲批。参数先脱敏再展示，避免把密钥类键原样摊开。
    if let Some(raw) = &request.args_json {
        if let Ok(value) = serde_json::from_str::<serde_json::Value>(raw) {
            return ai_ide_store::redact_value(&value);
        }
    }

    let mut args = serde_json::Map::new();
    if let Some(path) = &request.path {
        args.insert("path".to_string(), serde_json::Value::String(path.clone()));
    }
    if let Some(command) = &request.command {
        args.insert(
            "command".to_string(),
            serde_json::Value::String(command.clone()),
        );
    }
    serde_json::Value::Object(args)
}

/// 工具名 → 风险等级（UI 据此标红）。
///
/// 判断依据是「这一步会造成什么后果」：跑命令不可预知 → 高；会改工作区内容 → 中；
/// 只读 → 低。认不出来的工具一律按「中」——不知道的事不做乐观假设。
///
/// 插件两侧（`fs.write` 写盘、`fs.write.command` 命令）显式列出：它们的档位其实
/// 与兜底同为「中」，但一旦兜底值将来变严或变松，插件审批卡片会跟着静默漂移，
/// 而宿主侧的闸门是按清单 `risk` 判的——两边口径必须能各自独立钉住。
pub(crate) fn risk_of(tool: &str) -> ApprovalRisk {
    match tool {
        "run_command" => ApprovalRisk::High,
        "write" | "edit" | "create" | "apply_diff" => ApprovalRisk::Medium,
        "fs.write" | "fs.write.command" => ApprovalRisk::Medium,
        "read" | "list" | "grep" => ApprovalRisk::Low,
        _ => ApprovalRisk::Medium,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx_run(hub: &Arc<AgentHub>) -> (String, Arc<AtomicU32>, Arc<AtomicBool>) {
        let run_id = "run-1".to_string();
        let steps = Arc::new(AtomicU32::new(0));
        let cancelled = Arc::new(AtomicBool::new(false));
        assert!(hub
            .register_run(
                &run_id,
                None,
                0,
                RunEntry {
                    steps: Arc::clone(&steps),
                    cancelled: Arc::clone(&cancelled),
                    cancel: CancelToken::new(),
                    parent: None,
                    children: Vec::new(),
                    depth: 0,
                    agent_id: "lead".into(),
                    profile_id: "lead".into(),
                    goal: "test".into(),
                    inbox: Arc::new(Mutex::new(Vec::new())),
                },
            )
            .is_ok());
        (run_id, steps, cancelled)
    }

    fn register_child(
        hub: &Arc<AgentHub>,
        id: &str,
        parent: &str,
        depth: u32,
    ) -> Result<(), RegisterError> {
        hub.register_run(
            id,
            Some(parent),
            depth,
            RunEntry {
                steps: Arc::new(AtomicU32::new(0)),
                cancelled: Arc::new(AtomicBool::new(false)),
                cancel: CancelToken::new(),
                parent: Some(parent.to_string()),
                children: Vec::new(),
                depth,
                agent_id: "explore".into(),
                profile_id: "explore".into(),
                goal: "child".into(),
                inbox: Arc::new(Mutex::new(Vec::new())),
            },
        )
    }

    #[test]
    fn rules_load_in_priority_order_and_skip_missing() {
        let dir = std::env::temp_dir().join(format!("ai-ide-rules-{}", Uuid::new_v4()));
        std::fs::create_dir_all(dir.join(".aiide")).expect("建目录");
        std::fs::write(dir.join("AGENTS.md"), "顶层规则").expect("写 AGENTS");
        std::fs::write(dir.join(".aiide/rules.md"), "项目规则").expect("写 rules");
        let rules = load_rules(&dir).expect("应读到规则");
        let agents = rules.find("顶层规则").expect("AGENTS.md");
        let project = rules.find("项目规则").expect(".aiide/rules.md");
        assert!(agents < project, "AGENTS.md 应排在 .aiide/rules.md 前");
        assert!(rules.contains("### AGENTS.md"));
        assert!(!load_rules(&dir.join("missing")).is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn subdir_rules_are_ordered_outer_to_inner() {
        let dir = std::env::temp_dir().join(format!("ai-ide-subrules-{}", Uuid::new_v4()));
        std::fs::create_dir_all(dir.join("src/a/.aiide")).expect("建目录");
        std::fs::write(dir.join("AGENTS.md"), "根规则").expect("根");
        std::fs::write(dir.join("src/AGENTS.md"), "src 规则").expect("src");
        std::fs::write(dir.join("src/a/.aiide/rules.md"), "深层规则").expect("deep");
        let rules =
            load_subdir_rules(&dir, &["src/a/main.rs".to_string()]).expect("应读到子目录规则");
        assert!(!rules.contains("根规则"), "根规则应由 load_rules 单独注入");
        let src = rules.find("src 规则").expect("src 规则");
        let deep = rules.find("深层规则").expect("深层规则");
        assert!(src < deep, "外层应排在内层前");
        assert!(rules.contains("### src/AGENTS.md"));
        assert!(load_subdir_rules(&dir, &[]).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn run_tree_enforces_depth_children_and_cancels_the_subtree() {
        let hub = Arc::new(AgentHub::new());
        let (root, _steps, _cancelled) = ctx_run(&hub);

        assert!(register_child(&hub, "child-1", &root, 1).is_ok());
        assert!(register_child(&hub, "grand-1", "child-1", 2).is_ok());
        assert_eq!(
            register_child(&hub, "too-deep", "grand-1", 3),
            Err(RegisterError::DepthExceeded)
        );

        assert!(register_child(&hub, "child-2", &root, 1).is_ok());
        assert!(register_child(&hub, "child-3", &root, 1).is_ok());
        assert!(register_child(&hub, "child-4", &root, 1).is_ok());
        assert_eq!(
            register_child(&hub, "child-5", &root, 1),
            Err(RegisterError::ChildrenLimit)
        );

        // 树级取消：根、子、孙一起停。
        assert_eq!(hub.cancel(&root), Some(0));
        for id in [&root, "child-1", "grand-1", "child-2"] {
            assert!(hub.is_stopped(id), "{id} 应随根一起停");
        }

        // 子运行结束后从父的 children 里摘掉，不占名额。
        hub.finish_run("child-1");
        assert!(register_child(&hub, "child-5", &root, 1).is_ok());
    }

    struct TextProvider {
        spec: ai_ide_llm::ProviderSpec,
        text: String,
        delay: Duration,
    }

    #[async_trait::async_trait]
    impl Provider for TextProvider {
        fn spec(&self) -> &ai_ide_llm::ProviderSpec {
            &self.spec
        }
        fn has_key(&self) -> bool {
            true
        }
        async fn chat_stream(
            &self,
            _request: ai_ide_llm::ChatRequest,
            sink: ai_ide_llm::EventSink,
            _cancel: CancelToken,
        ) -> Result<ai_ide_llm::Usage, LlmError> {
            if !self.delay.is_zero() {
                std::thread::sleep(self.delay);
            }
            let _ = sink.send(ai_ide_llm::StreamEvent::Delta {
                text: self.text.clone(),
            });
            let _ = sink.send(ai_ide_llm::StreamEvent::Finished {
                reason: ai_ide_protocol::dto::FinishReason::Stop,
                message_id: None,
            });
            Ok(ai_ide_llm::Usage::default())
        }
        async fn list_models(&self) -> Result<Vec<ai_ide_protocol::dto::ModelInfo>, LlmError> {
            Ok(Vec::new())
        }
        async fn health(&self) -> Result<ai_ide_llm::HealthReport, LlmError> {
            Ok(ai_ide_llm::HealthReport {
                ok: true,
                latency_ms: 0,
                models_found: 0,
                message: None,
            })
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn spawn_child_runs_and_wait_returns_the_summary() {
        let dir = std::env::temp_dir().join(format!("ai-ide-spawn-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("临时目录");
        let workspace = ai_ide_workspace::WorkspaceManager::new()
            .open(dir.to_str().expect("utf8"))
            .expect("打开工作区");
        let hub = Arc::new(AgentHub::new());
        let parent = "parent-run".to_string();
        let steps = Arc::new(AtomicU32::new(0));
        let cancelled = Arc::new(AtomicBool::new(false));
        assert!(hub
            .register_run(
                &parent,
                None,
                0,
                RunEntry {
                    steps,
                    cancelled,
                    cancel: CancelToken::new(),
                    parent: None,
                    children: Vec::new(),
                    depth: 0,
                    agent_id: "lead".into(),
                    profile_id: "lead".into(),
                    goal: "派子 Agent".into(),
                    inbox: Arc::new(Mutex::new(Vec::new())),
                },
            )
            .is_ok());
        let provider: Arc<dyn Provider> = Arc::new(TextProvider {
            spec: ai_ide_llm::ProviderSpec {
                id: "test".into(),
                name: "test".into(),
                protocol: ai_ide_protocol::dto::ProviderProtocol::OpenaiChatCompletions,
                base_url: "http://127.0.0.1:1/v1".into(),
                headers: std::collections::BTreeMap::new(),
                enabled: true,
                timeout_ms: Some(1000),
            },
            text: "子 Agent 的摘要".into(),
            delay: Duration::from_millis(200),
        });
        let context = ChildSpawnContext {
            peer: Arc::new(Peer::new()),
            hub: Arc::clone(&hub),
            store: None,
            mcp: None,
            plugins: Arc::new(Host::new()),
            llm: None,
            parent_run_id: parent,
            session_id: None,
            workspace,
            provider,
            model_ref: ModelRef {
                provider_id: "test".into(),
                model_id: "m".into(),
            },
        };

        let started = std::time::Instant::now();
        let child = spawn_child(&context, "explore", "找入口").expect("应能派子 Agent");
        let second = spawn_child(&context, "explore", "找测试").expect("应能派第二个子 Agent");
        assert_eq!(
            hub.children_of(&context.parent_run_id).len(),
            2,
            "运行树应同时挂两个子 run"
        );
        let result = hub
            .wait_result(&child, Duration::from_secs(5))
            .expect("子 Agent 应结束");
        let second_result = hub
            .wait_result(&second, Duration::from_secs(5))
            .expect("第二个子 Agent 应结束");
        assert_eq!(result.status, "completed");
        assert_eq!(result.summary.as_deref(), Some("子 Agent 的摘要"));
        assert_eq!(second_result.status, "completed");
        assert!(
            started.elapsed() < Duration::from_millis(500),
            "两个 200ms 子 Agent 应并发完成，实际 {:?}",
            started.elapsed()
        );
        for id in [&child, &second] {
            for _ in 0..50 {
                if !hub.is_live(id) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(!hub.is_live(id), "子 run 收尾后应从在途表摘除");
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn live_run_limit_is_eight_for_roots() {
        let hub = Arc::new(AgentHub::new());
        for index in 0..MAX_LIVE_RUNS {
            let id = format!("root-{index}");
            assert!(hub
                .register_run(
                    &id,
                    None,
                    0,
                    RunEntry {
                        steps: Arc::new(AtomicU32::new(0)),
                        cancelled: Arc::new(AtomicBool::new(false)),
                        cancel: CancelToken::new(),
                        parent: None,
                        children: Vec::new(),
                        depth: 0,
                        agent_id: "lead".into(),
                        profile_id: "lead".into(),
                        goal: "root".into(),
                        inbox: Arc::new(Mutex::new(Vec::new())),
                    },
                )
                .is_ok());
        }
        assert_eq!(
            hub.register_run(
                "root-over",
                None,
                0,
                RunEntry {
                    steps: Arc::new(AtomicU32::new(0)),
                    cancelled: Arc::new(AtomicBool::new(false)),
                    cancel: CancelToken::new(),
                    parent: None,
                    children: Vec::new(),
                    depth: 0,
                    agent_id: "lead".into(),
                    profile_id: "lead".into(),
                    goal: "test".into(),
                    inbox: Arc::new(Mutex::new(Vec::new())),
                },
            ),
            Err(RegisterError::RunLimit)
        );
        hub.finish_run("root-0");
        assert_eq!(hub.live_count(), MAX_LIVE_RUNS - 1);
    }

    #[test]
    fn validate_start_rejects_empty_goal_and_zero_steps() {
        let base = AgentStartParams {
            session_id: None,
            model_ref: ModelRef {
                provider_id: "p1".into(),
                model_id: "m1".into(),
            },
            goal: "看一下 README".into(),
            mode: AgentMode::Agent,
            context_refs: Vec::new(),
            max_steps: None,
            permissions_override: None,
            workspace_id: None,
            profile_id: None,
            history_limit: None,
            skill_id: None,
            goal_id: None,
            worktree: false,
        };
        assert!(validate_start(&base).is_none());

        let mut empty_goal = base.clone();
        empty_goal.goal = "   ".into();
        assert_eq!(
            validate_start(&empty_goal).map(|err| err.code),
            Some(ErrorCode::INVALID_PARAMS)
        );

        let mut zero_steps = base.clone();
        zero_steps.max_steps = Some(0);
        assert!(validate_start(&zero_steps).is_some());

        let mut no_model = base;
        no_model.model_ref.model_id = "".into();
        assert!(validate_start(&no_model).is_some());
    }

    #[test]
    fn stop_flags_cancel_and_reports_steps_so_far() {
        let hub = Arc::new(AgentHub::new());
        let (run_id, steps, cancelled) = ctx_run(&hub);
        steps.store(3, Ordering::SeqCst);

        assert_eq!(hub.cancel(&run_id), Some(3));
        assert!(cancelled.load(Ordering::SeqCst), "停止要真的传到循环那一侧");
        assert!(hub.is_stopped(&run_id));

        // 运行已结束（摘了登记）之后再停：幂等，回 None。
        hub.finish_run(&run_id);
        assert_eq!(hub.cancel(&run_id), None);
        assert_eq!(hub.live_count(), 0);
    }

    #[tokio::test]
    async fn decide_reaches_the_waiting_loop() {
        let hub = Arc::new(AgentHub::new());
        let (run_id, _steps, _cancelled) = ctx_run(&hub);
        let (tx, rx) = oneshot::channel::<ApprovalReply>();
        assert!(hub.register_approval("a-1", &run_id, tx));
        assert_eq!(hub.pending_count(), 1);

        let decision = hub.resolve(
            &run_id,
            "a-1",
            ApprovalDecision::DenyWithReason,
            Some("别写这个文件".into()),
        );
        assert_eq!(decision, DecideOutcome::Accepted);
        assert_eq!(hub.pending_count(), 0);

        let reply = rx.await.expect("答复应送达");
        assert_eq!(reply.decision, ApprovalDecision::DenyWithReason);
        assert_eq!(reply.reason.as_deref(), Some("别写这个文件"));

        // 重复点击：幂等，不报错。
        assert_eq!(
            hub.resolve(&run_id, "a-1", ApprovalDecision::AllowOnce, None),
            DecideOutcome::Unknown
        );

        // run_id 对不上：登记要留在原地，不能被误吃。
        let (tx2, _rx2) = oneshot::channel::<ApprovalReply>();
        assert!(hub.register_approval("a-2", &run_id, tx2));
        assert_eq!(
            hub.resolve("run-2", "a-2", ApprovalDecision::AllowOnce, None),
            DecideOutcome::Mismatch
        );
        assert_eq!(hub.pending_count(), 1);
    }

    #[test]
    fn finishing_a_run_drops_its_pending_approvals() {
        let hub = Arc::new(AgentHub::new());
        let (run_id, _steps, _cancelled) = ctx_run(&hub);
        let (tx, mut rx) = oneshot::channel::<ApprovalReply>();
        assert!(hub.register_approval("a-1", &run_id, tx));

        hub.finish_run(&run_id);

        assert_eq!(hub.pending_count(), 0, "运行结束后不该留下待决询问");
        assert!(
            matches!(rx.try_recv(), Err(oneshot::error::TryRecvError::Closed)),
            "发送端一丢，等在那里的闸门就当没答复——判拒，绝不放行"
        );
    }

    #[test]
    fn cancel_all_blocks_every_live_run() {
        let hub = Arc::new(AgentHub::new());
        let (_id, _steps, cancelled) = ctx_run(&hub);
        assert_eq!(hub.cancel_all(), 1);
        assert!(cancelled.load(Ordering::SeqCst));
    }

    #[tokio::test]
    async fn decider_honours_permission_override() {
        let hub = Arc::new(AgentHub::new());
        let decider = PeerDecider {
            peer: Arc::new(Peer::new()),
            hub: Arc::clone(&hub),
            run_id: "run-1".into(),
            allow: vec!["edit".into()],
            deny: vec!["run_command".into()],
            seq: AtomicU64::new(1),
        };
        let request = |tool: &str| ApprovalRequest {
            tool: tool.to_string(),
            path: Some("src/a.ts".into()),
            command: None,
            args_json: None,
            reason: "写入工作区文件".into(),
        };

        let denied = decider
            .decide(&request("run_command"))
            .await
            .expect("要有答复");
        assert_eq!(denied.decision, ApprovalDecision::DenyWithReason);
        assert!(denied.reason.is_some(), "拒绝理由要能回灌给模型");

        let allowed = decider.decide(&request("edit")).await.expect("要有答复");
        assert_eq!(allowed.decision, ApprovalDecision::AllowOnce);

        // 两条都命中覆盖表：拒绝优先，与协议注释一致。
        let both = decider
            .decide(&request("run_command"))
            .await
            .expect("要有答复");
        assert_eq!(both.decision, ApprovalDecision::DenyWithReason);

        // 覆盖表放行 / 判拒都不该产生待决询问（没打扰用户）。
        assert_eq!(hub.pending_count(), 0);
    }

    #[test]
    fn pending_call_splits_fragments_back_into_one_call() {
        let mut call = PendingCall::default();
        call.apply(Some("c1".into()), Some("edit".into()), "{\"path\":".into());
        call.apply(None, None, "\"a.ts\"}".into());

        let done = call.finish().expect("有名有参，应该收成一调用");
        assert_eq!(done.id, "c1");
        assert_eq!(done.name, "edit");
        assert_eq!(done.arguments, "{\"path\":\"a.ts\"}");
    }

    #[test]
    fn pending_call_drops_nameless_remnants() {
        let mut call = PendingCall::default();
        call.apply(None, None, "{}".into());
        assert!(
            call.finish().is_none(),
            "没有名字的残块派发不出去，必须丢掉"
        );
    }

    #[test]
    fn pending_call_falls_back_to_a_generated_id() {
        let mut call = PendingCall::default();
        call.apply(None, Some("read".into()), "{}".into());
        let done = call.finish().expect("有名即可派发");
        assert!(
            !done.id.is_empty(),
            "缺 id 时要兜一个，否则工具结果配不上对"
        );
    }

    #[test]
    fn risk_of_is_conservative_for_unknown_tools() {
        assert_eq!(risk_of("run_command"), ApprovalRisk::High);
        assert_eq!(risk_of("write"), ApprovalRisk::Medium);
        assert_eq!(risk_of("read"), ApprovalRisk::Low);
        assert_eq!(risk_of("some_future_tool"), ApprovalRisk::Medium);
    }

    /// 插件两侧的档位不靠兜底：命令审批若哪天被兜底改成「高」，卡片会从
    /// 「写工作区」变成「跑命令」的口气，与清单 `risk=write` 对不上。
    #[test]
    fn plugin_approval_tools_have_pinned_severity() {
        assert_eq!(risk_of("fs.write"), ApprovalRisk::Medium);
        assert_eq!(risk_of("fs.write.command"), ApprovalRisk::Medium);
    }

    #[test]
    fn approval_args_carries_only_what_the_gate_exposed() {
        let empty = approval_args(&ApprovalRequest {
            tool: "edit".into(),
            path: None,
            command: None,
            args_json: None,
            reason: "改文件".into(),
        });
        assert_eq!(empty, serde_json::json!({}));

        let full = approval_args(&ApprovalRequest {
            tool: "run_command".into(),
            path: None,
            command: Some("npm test".into()),
            args_json: None,
            reason: "跑测试".into(),
        });
        assert_eq!(full, serde_json::json!({ "command": "npm test" }));

        // M9：gate 带上原始参数时，审批卡拿到的应是完整参数（而不是只剩路径）。
        let detailed = approval_args(&ApprovalRequest {
            tool: "edit".into(),
            path: Some("src/a.ts".into()),
            command: None,
            args_json: Some(
                serde_json::json!({"path":"src/a.ts","old_string":"a","new_string":"b"})
                    .to_string(),
            ),
            reason: "改文件".into(),
        });
        assert_eq!(detailed["old_string"], "a");
        assert_eq!(detailed["new_string"], "b");
    }

    #[test]
    fn summaries_prefer_the_last_thing_the_model_said() {
        let messages = vec![
            ChatMessage {
                role: ChatRole::Assistant,
                content: "第一步".into(),
                attachments: Vec::new(),
                tool_calls: Vec::new(),
                tool_call_id: None,
            },
            ChatMessage {
                role: ChatRole::Tool,
                content: "结果".into(),
                attachments: Vec::new(),
                tool_calls: Vec::new(),
                tool_call_id: Some("c1".into()),
            },
            ChatMessage {
                role: ChatRole::Assistant,
                content: "好了，已改完".into(),
                attachments: Vec::new(),
                tool_calls: Vec::new(),
                tool_call_id: None,
            },
        ];
        assert_eq!(
            last_assistant_text(&messages).as_deref(),
            Some("好了，已改完")
        );

        let outcome = RunOutcome {
            messages: messages.clone(),
            stop_reason: StopReason::MaxSteps { steps: 64 },
            rounds: 12,
            steps: 64,
            appended: 3,
            assistant_errors: Vec::new(),
            usage: None,
        };
        let note = exhausted_summary(&outcome);
        assert!(note.contains("64"), "要交代撞的是哪个上限：{note}");
        assert!(
            note.contains("好了，已改完"),
            "也别把模型最后的话丢掉：{note}"
        );
    }

    #[test]
    fn blank_content_counts_as_no_summary() {
        assert!(non_empty("  \n ".to_string()).is_none());
        assert_eq!(non_empty("有内容".to_string()).as_deref(), Some("有内容"));
    }
}
