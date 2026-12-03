//! Agent 事件映射：把 `crates/agent` 的旁观事件转成协议通知。
//!
//! 这一层只做四件事：补 `seq`、把工具参数脱敏并截断、把结果摘要截断、
//! 把异步 `Peer::notify` 藏到一个非阻塞 channel 后面。写 stdout 的任务与
//! 循环解耦，工具执行不会被事件 IO 拖慢；通道关闭（运行结束）时任务自然退出。

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ai_ide_agent::{RunEventSink, StepPhase};
use ai_ide_protocol::dto::{
    AgentPlanEvent, AgentStepEvent, AgentStepPhase, AgentTask, AgentToolCallEvent,
    AgentToolResultEvent,
};
use ai_ide_protocol::methods;
use ai_ide_store::{audit_kind, NewAuditEvent, Store};
use serde_json::Value;
use tokio::sync::mpsc::unbounded_channel;
use tracing::warn;

use crate::peer::Peer;

/// 单个字段的事件载荷上限：工具参数 / 结果都按字符截断。
const EVENT_FIELD_CAP: usize = 16 * 1024;

/// 一次运行的旁听器。构造时起一个转发任务，Drop 时通道关闭、任务退出。
pub struct RunEvents {
    sender: tokio::sync::mpsc::UnboundedSender<(String, Value)>,
    run_id: String,
    seq: AtomicU64,
    /// 最近一次 `todo_write` 的计划；core 在运行结束后落 `plan_json`。
    plan: Arc<Mutex<Vec<AgentTask>>>,
    /// hook 审计：拒绝/失败写 `audit` 表；库未就绪时只留 tracing。
    store: Option<Store>,
    session_id: Option<String>,
}

impl RunEvents {
    pub fn new(peer: Arc<Peer>, run_id: impl Into<String>) -> Self {
        let (sender, mut receiver) = unbounded_channel::<(String, Value)>();
        tokio::spawn(async move {
            while let Some((method, params)) = receiver.recv().await {
                peer.notify(&method, &params).await;
            }
        });
        Self {
            sender,
            run_id: run_id.into(),
            seq: AtomicU64::new(1),
            plan: Arc::new(Mutex::new(Vec::new())),
            store: None,
            session_id: None,
        }
    }

    /// 挂上审计库句柄；没有库时 hook 审计只写 tracing。
    #[must_use]
    pub fn with_store(mut self, store: Option<Store>, session_id: Option<String>) -> Self {
        self.store = store;
        self.session_id = session_id;
        self
    }

    /// 共享计划句柄：调用方在运行结束后读取并落库。
    pub fn plan_handle(&self) -> Arc<Mutex<Vec<AgentTask>>> {
        Arc::clone(&self.plan)
    }

    fn next_seq(&self) -> u64 {
        self.seq.fetch_add(1, Ordering::SeqCst)
    }

    fn emit(&self, method: &str, params: Value) {
        if let Err(err) = self.sender.send((method.to_string(), params)) {
            warn!(run_id = %self.run_id, error = %err, "Agent 事件通道已关闭");
        }
    }
}

impl RunEventSink for RunEvents {
    fn step(&self, step: u32, phase: StepPhase) {
        let phase = match phase {
            StepPhase::Thinking => AgentStepPhase::Thinking,
            StepPhase::Tool => AgentStepPhase::Tool,
            StepPhase::Final => AgentStepPhase::Final,
        };
        let payload = AgentStepEvent {
            run_id: self.run_id.clone(),
            seq: self.next_seq(),
            step,
            phase,
        };
        match serde_json::to_value(payload) {
            Ok(value) => self.emit(methods::event::AGENT_STEP, value),
            Err(err) => warn!(run_id = %self.run_id, error = %err, "agent.step 序列化失败"),
        }
    }

    fn tool_call(&self, call_id: &str, tool: &str, arguments: &str) {
        // 参数可能含完整文件正文或密钥：先脱敏，再按字符截断，绝不原样透传。
        let parsed = serde_json::from_str::<Value>(arguments)
            .unwrap_or_else(|_| Value::String(arguments.to_string()));
        let redacted = ai_ide_store::redact_value(&parsed);
        let (args, _truncated) = cap_value(redacted, EVENT_FIELD_CAP);
        let payload = AgentToolCallEvent {
            run_id: self.run_id.clone(),
            seq: self.next_seq(),
            call_id: call_id.to_string(),
            tool: tool.to_string(),
            args,
            risk: crate::agent_api::risk_of(tool),
        };
        match serde_json::to_value(payload) {
            Ok(value) => self.emit(methods::event::AGENT_TOOL_CALL, value),
            Err(err) => warn!(run_id = %self.run_id, error = %err, "agent.tool_call 序列化失败"),
        }
    }

    fn tool_result(
        &self,
        call_id: &str,
        _tool: &str,
        ok: bool,
        summary: &str,
        duration: Duration,
        code: Option<i32>,
    ) {
        let (summary, truncated) = cap_text(summary, EVENT_FIELD_CAP);
        let payload = AgentToolResultEvent {
            run_id: self.run_id.clone(),
            seq: self.next_seq(),
            call_id: call_id.to_string(),
            ok,
            summary,
            duration_ms: duration.as_millis() as u64,
            truncated,
            code,
        };
        match serde_json::to_value(payload) {
            Ok(value) => self.emit(methods::event::AGENT_TOOL_RESULT, value),
            Err(err) => warn!(run_id = %self.run_id, error = %err, "agent.tool_result 序列化失败"),
        }
    }

    fn plan(&self, tasks: &[AgentTask]) {
        *self.plan.lock().unwrap_or_else(|err| err.into_inner()) = tasks.to_vec();
        let payload = AgentPlanEvent {
            run_id: self.run_id.clone(),
            seq: self.next_seq(),
            tasks: tasks.to_vec(),
        };
        match serde_json::to_value(payload) {
            Ok(value) => self.emit(methods::event::AGENT_PLAN, value),
            Err(err) => warn!(run_id = %self.run_id, error = %err, "agent.plan 序列化失败"),
        }
    }

    fn hook(&self, phase: &str, tool: &str, ok: bool, detail: &str) {
        let Some(store) = self.store.clone() else {
            return;
        };
        let session = self.session_id.clone();
        let run_id = self.run_id.clone();
        let phase = phase.to_string();
        let tool = tool.to_string();
        let detail = detail.to_string();
        tokio::spawn(async move {
            let mut event = NewAuditEvent::core(
                audit_kind::AGENT_HOOK,
                format!(
                    "Agent hook {}（{}）：{}",
                    phase,
                    tool,
                    if ok { "执行失败" } else { "拒绝" }
                ),
            )
            .with_detail(serde_json::json!({
                "run_id": run_id,
                "phase": phase,
                "tool": tool,
                "ok": ok,
                "detail": detail,
            }));
            if let Some(session) = session {
                event = event.with_session(session);
            }
            if let Err(err) = store.record_audit(event).await {
                warn!(error = %err, "hook 审计落库失败");
            }
        });
    }
}

/// 按字符截断一段文本。
fn cap_text(text: &str, max: usize) -> (String, bool) {
    if text.chars().count() <= max {
        return (text.to_string(), false);
    }
    (text.chars().take(max).collect(), true)
}

/// 对 JSON 值做「序列化后超长就整段换成字符串」的截断：保持结构简单，
/// UI 至少还能看到前 16K 的原文，而不是收到一个被截坏的 JSON。
fn cap_value(value: Value, max: usize) -> (Value, bool) {
    let text = value.to_string();
    if text.chars().count() <= max {
        return (value, false);
    }
    let (cut, _) = cap_text(&text, max);
    (Value::String(cut), true)
}
