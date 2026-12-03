//! Agent 循环的旁观事件。
//!
//! 循环本身不依赖 core / 协议；它只把「发生了什么」交给注入的 [`RunEventSink`]。
//! core 侧再把事件转成 `agent.step` / `agent.tool_call` / `agent.tool_result`，
//! 并负责脱敏、截断与 `seq`。这样 `crates/agent` 保持可单测、无 IO。

use ai_ide_protocol::dto::AgentTask;
use std::time::Duration;

/// 一轮循环的粗粒度阶段。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepPhase {
    /// 等模型返回。
    Thinking,
    /// 正在执行工具。
    Tool,
    /// 收尾（成功 / 失败 / 取消）。
    Final,
}

/// 循环事件接收方。
///
/// 实现方必须**非阻塞**：这些方法在循环的热路径上同步调用（core 实现只往
/// unbounded channel 里丢一条，真正的 stdout 写在独立任务里）。
pub trait RunEventSink: Send + Sync {
    /// 每一轮的阶段变化。
    fn step(&self, step: u32, phase: StepPhase);

    /// 一次工具调用开始；`arguments` 是模型给的原始 JSON 字符串。
    fn tool_call(&self, call_id: &str, tool: &str, arguments: &str);

    /// 一次工具调用结束；`code` 是工具级错误码（成功为 None）。
    fn tool_result(
        &self,
        call_id: &str,
        tool: &str,
        ok: bool,
        summary: &str,
        duration: Duration,
        code: Option<i32>,
    );

    /// 计划通过 `todo_write` 更新（P2-05）。默认空实现，旧 sink 不必改。
    fn plan(&self, _tasks: &[AgentTask]) {}

    /// hook 拒绝/失败（P3 epic）。`phase` 为 `pre` / `post`，`ok` 表示 hook 本身是否成功。
    fn hook(&self, _phase: &str, _tool: &str, _ok: bool, _detail: &str) {}
}
