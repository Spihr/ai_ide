//! 核心工具，以及它们共用的参数读取器。
//!
//! `read` / `list` / `grep` / `write` / `edit` / `create` 是 M4 切片一的六件套；
//! 切片二补上 `run_command`（跑外部命令，管住进程树与输出）与 `apply_diff`
//! （生成 unified diff、按 hunk 逐块落地）。
//!
//! 每个工具的职责边界都遵守同一套约定：
//!
//! 1. **闸门先行**：先 `guard.resolve` / `guard.resolve_for_write`，越界与敏感路径直接
//!    返回致命的 [`AgentError::Path`]，绝不当成「读不到」被吞掉。
//! 2. **失败可回灌**：找不到文件、目标不唯一、乐观锁冲突都返回非致命错误，
//!    由 `runner` 折成 `role = tool` 的消息交给模型自己纠正。

pub mod apply_diff;
pub mod create;
pub mod edit;
pub mod grep;
pub mod list;
pub mod read;
pub mod run_command;
pub mod todo;
pub mod write;

use crate::error::AgentError;
use serde_json::Value;
use std::sync::{Mutex, TryLockError};
use std::time::{Duration, Instant};

/// P2-03 第一刀：进程内写序列化。
///
/// 现阶段用一把全局锁，而不是 ADR 里的逐文件锁：先保证「两个 run 同时改文件不会
/// 互相覆盖」，逐文件粒度与 30s 超时错误码留给后续；全局锁的代价是不同文件的写
/// 也会排队，但正确性优先。
static WRITE_LOCK: Mutex<()> = Mutex::new(());
const WRITE_LOCK_TIMEOUT: Duration = Duration::from_secs(30);

/// 在写锁内执行；30s 拿不到就回 4107（可回灌，模型可稍后重试）。
pub(crate) fn with_write_lock<T>(
    tool: &str,
    operation: impl FnOnce() -> Result<T, AgentError>,
) -> Result<T, AgentError> {
    let deadline = Instant::now() + WRITE_LOCK_TIMEOUT;
    loop {
        match WRITE_LOCK.try_lock() {
            Ok(_guard) => return operation(),
            Err(TryLockError::WouldBlock) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(TryLockError::WouldBlock) => {
                return Err(AgentError::WriteLocked {
                    tool: tool.to_string(),
                });
            }
            Err(TryLockError::Poisoned(_)) => {
                return Err(AgentError::ToolFailed {
                    tool: tool.to_string(),
                    message: "写锁已中毒（上一次写操作 panic），请重启内核".to_string(),
                });
            }
        }
    }
}

/// 工具参数读取器。
///
/// 解析失败统一映射成 [`AgentError::BadArgs`]——这是**可回灌**的：模型看到
/// 「参数 `path` 应为字符串」会自己改一版重发，比让整条对话失败友好得多。
pub(crate) struct Args<'a> {
    tool: &'static str,
    value: &'a Value,
}

impl<'a> Args<'a> {
    pub(crate) fn new(tool: &'static str, value: &'a Value) -> Self {
        Self { tool, value }
    }

    /// 必填非空字符串。
    pub(crate) fn str(&self, key: &str) -> Result<&'a str, AgentError> {
        let value: &'a Value = self.value;
        match value.get(key) {
            Some(Value::String(text)) if !text.trim().is_empty() => Ok(text),
            Some(Value::String(_)) => Err(self.bad(key, "不能为空")),
            Some(_) => Err(self.bad(key, "应为字符串")),
            None => Err(self.bad(key, "是必填参数")),
        }
    }

    /// 必填字符串，**允许空串**（写文件的 `content`、替换用的 `new_text` 都要它）。
    pub(crate) fn text(&self, key: &str) -> Result<&'a str, AgentError> {
        let value: &'a Value = self.value;
        match value.get(key) {
            Some(Value::String(text)) => Ok(text),
            Some(_) => Err(self.bad(key, "应为字符串")),
            None => Err(self.bad(key, "是必填参数")),
        }
    }

    /// 可选字符串；空串视为「没给」。
    pub(crate) fn opt_str(&self, key: &str) -> Result<Option<&'a str>, AgentError> {
        let value: &'a Value = self.value;
        match value.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(text)) if text.trim().is_empty() => Ok(None),
            Some(Value::String(text)) => Ok(Some(text)),
            Some(_) => Err(self.bad(key, "应为字符串")),
        }
    }

    /// 可选字符串，**允许空串**（`apply_diff` 的 `content`：空串表示清空文件）。
    pub(crate) fn opt_text(&self, key: &str) -> Result<Option<&'a str>, AgentError> {
        let value: &'a Value = self.value;
        match value.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(text)) => Ok(Some(text)),
            Some(_) => Err(self.bad(key, "应为字符串")),
        }
    }

    /// 参数是否**显式出现**（`null` 与缺省都算没给）。
    ///
    /// 用来区分「没给 `accept`」和「`accept` 是空数组」——前者是全部接受，
    /// 后者是「一块都不接受」，两者不能混为一谈。
    pub(crate) fn has(&self, key: &str) -> bool {
        matches!(self.value.get(key), Some(value) if !value.is_null())
    }

    /// 可选整数。
    pub(crate) fn opt_u32(&self, key: &str) -> Result<Option<u32>, AgentError> {
        let value: &'a Value = self.value;
        match value.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::Number(number)) => {
                match number.as_u64().and_then(|v| u32::try_from(v).ok()) {
                    Some(number) => Ok(Some(number)),
                    None => Err(self.bad(key, "应为 0 到 4294967295 之间的整数")),
                }
            }
            Some(_) => Err(self.bad(key, "应为整数")),
        }
    }

    /// 可选布尔。
    pub(crate) fn opt_bool(&self, key: &str) -> Result<Option<bool>, AgentError> {
        let value: &'a Value = self.value;
        match value.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::Bool(flag)) => Ok(Some(*flag)),
            Some(_) => Err(self.bad(key, "应为布尔值")),
        }
    }

    /// 可选字符串数组；缺省为空数组。
    pub(crate) fn opt_str_list(&self, key: &str) -> Result<Vec<String>, AgentError> {
        let value: &'a Value = self.value;
        match value.get(key) {
            None | Some(Value::Null) => Ok(Vec::new()),
            Some(Value::Array(items)) => {
                let mut out = Vec::with_capacity(items.len());
                for item in items {
                    match item {
                        Value::String(text) => out.push(text.clone()),
                        _ => return Err(self.bad(key, "应为字符串数组")),
                    }
                }
                Ok(out)
            }
            Some(_) => Err(self.bad(key, "应为字符串数组")),
        }
    }

    /// 可选整数数组；缺省为空数组（`apply_diff` 的 `accept`）。
    pub(crate) fn opt_u32_list(&self, key: &str) -> Result<Vec<u32>, AgentError> {
        let value: &'a Value = self.value;
        match value.get(key) {
            None | Some(Value::Null) => Ok(Vec::new()),
            Some(Value::Array(items)) => {
                let mut out = Vec::with_capacity(items.len());
                for item in items {
                    match item {
                        Value::Number(number) => {
                            match number.as_u64().and_then(|v| u32::try_from(v).ok()) {
                                Some(number) => out.push(number),
                                None => {
                                    return Err(self.bad(key, "应为 0 到 4294967295 之间的整数数组"))
                                }
                            }
                        }
                        _ => return Err(self.bad(key, "应为整数数组")),
                    }
                }
                Ok(out)
            }
            Some(_) => Err(self.bad(key, "应为整数数组")),
        }
    }

    fn bad(&self, key: &str, reason: &str) -> AgentError {
        AgentError::BadArgs {
            tool: self.tool.to_string(),
            reason: format!("参数 `{key}` {reason}"),
        }
    }
}
