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
pub mod skill;
pub mod todo;
pub mod write;

use crate::error::AgentError;
use ai_ide_workspace::fs_ops;
use serde_json::Value;
use std::collections::HashMap;
use std::fs::OpenOptions;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, TryLockError};
use std::time::{Duration, Instant};

/// P2-03：进程内**逐文件**写锁。
///
/// 同一绝对路径的读改写串行，不同文件可并行；30s 拿不到回 4107。锁表在文件
/// 写完后若没有等待者就回收，避免长期运行积累无用的 `PathBuf`。
static WRITE_LOCKS: OnceLock<Mutex<HashMap<PathBuf, Arc<Mutex<()>>>>> = OnceLock::new();
const WRITE_LOCK_TIMEOUT: Duration = Duration::from_secs(30);
const CROSS_PROCESS_STALE: Duration = Duration::from_secs(600);

fn write_locks() -> &'static Mutex<HashMap<PathBuf, Arc<Mutex<()>>>> {
    WRITE_LOCKS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// 跨进程锁文件句柄；Drop 时删除。
struct CrossProcessLock {
    path: PathBuf,
}

impl Drop for CrossProcessLock {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

fn cross_lock_dir() -> PathBuf {
    std::env::temp_dir().join("ai-ide-write-locks")
}

fn acquire_cross_process(tool: &str, target: &Path) -> Result<CrossProcessLock, AgentError> {
    let dir = cross_lock_dir();
    std::fs::create_dir_all(&dir).map_err(|err| AgentError::ToolFailed {
        tool: tool.to_string(),
        message: format!("创建跨进程写锁目录失败：{err}"),
    })?;
    let hash = fs_ops::hash_bytes(target.to_string_lossy().as_bytes());
    let lock_path = dir.join(format!("{hash}.lock"));
    let deadline = Instant::now() + WRITE_LOCK_TIMEOUT;
    loop {
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&lock_path)
        {
            Ok(mut file) => {
                use std::io::Write;
                let _ = writeln!(
                    file,
                    "pid={} target={}",
                    std::process::id(),
                    target.display()
                );
                return Ok(CrossProcessLock { path: lock_path });
            }
            Err(err) if err.kind() == ErrorKind::AlreadyExists => {
                let stale = std::fs::metadata(&lock_path)
                    .and_then(|meta| meta.modified())
                    .ok()
                    .and_then(|modified| modified.elapsed().ok())
                    .is_some_and(|age| age > CROSS_PROCESS_STALE);
                if stale {
                    let _ = std::fs::remove_file(&lock_path);
                    continue;
                }
                if Instant::now() >= deadline {
                    return Err(AgentError::WriteLocked {
                        tool: tool.to_string(),
                    });
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(err) => {
                return Err(AgentError::ToolFailed {
                    tool: tool.to_string(),
                    message: format!("创建跨进程写锁失败：{err}"),
                });
            }
        }
    }
}

fn acquire_file_lock(path: &Path) -> Arc<Mutex<()>> {
    let mut table = write_locks().lock().unwrap_or_else(|err| err.into_inner());
    table
        .entry(path.to_path_buf())
        .or_insert_with(|| Arc::new(Mutex::new(())))
        .clone()
}

fn release_file_lock(path: &Path, lock: &Arc<Mutex<()>>) {
    let mut table = write_locks().lock().unwrap_or_else(|err| err.into_inner());
    if let Some(entry) = table.get(path) {
        // 本地还持有一个 Arc；没有等待者时计数才会是 2。
        if Arc::strong_count(entry) == 2 && Arc::ptr_eq(entry, lock) {
            table.remove(path);
        }
    }
}

/// 在**该文件**的写锁内执行；30s 拿不到回 4107（可回灌，模型可稍后重试）。
pub(crate) fn with_write_lock<T>(
    tool: &str,
    path: &Path,
    operation: impl FnOnce() -> Result<T, AgentError>,
) -> Result<T, AgentError> {
    let lock = acquire_file_lock(path);
    let deadline = Instant::now() + WRITE_LOCK_TIMEOUT;
    loop {
        match lock.try_lock() {
            Ok(guard) => {
                let cross = match acquire_cross_process(tool, path) {
                    Ok(lock) => lock,
                    Err(err) => {
                        drop(guard);
                        release_file_lock(path, &lock);
                        return Err(err);
                    }
                };
                let result = operation();
                drop(cross);
                drop(guard);
                release_file_lock(path, &lock);
                return result;
            }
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::process::{Command, Stdio};

    fn target() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ai-ide-cross-lock-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("临时目录");
        dir.join("shared.txt")
    }

    /// 子进程入口：拿住跨进程锁并打印 LOCKED，供父进程判断「锁已生效」。
    #[test]
    #[ignore]
    fn hold_write_lock_child() {
        let target = PathBuf::from(std::env::var("AIIDE_LOCK_TARGET").expect("target"));
        let _ = with_write_lock("write", &target, || {
            println!("LOCKED");
            std::io::stdout().flush().expect("flush");
            std::thread::sleep(Duration::from_millis(600));
            Ok(())
        });
    }

    #[test]
    fn cross_process_lock_serializes_two_processes() {
        let target = target();
        let mut child = Command::new(std::env::current_exe().expect("current exe"))
            .args(["--ignored", "--nocapture", "hold_write_lock_child"])
            .env("AIIDE_LOCK_TARGET", &target)
            .stdout(Stdio::piped())
            .spawn()
            .expect("启动子进程");
        let stdout = child.stdout.take().expect("stdout");
        let mut lines = BufReader::new(stdout).lines();
        let mut locked = false;
        for line in lines.by_ref() {
            if line.expect("读子进程输出").trim() == "LOCKED" {
                locked = true;
                break;
            }
        }
        assert!(locked, "子进程应先拿到锁");

        let started = Instant::now();
        with_write_lock("write", &target, || Ok(())).expect("父进程最终应拿到锁");
        assert!(
            started.elapsed() >= Duration::from_millis(300),
            "父进程应等待子进程释放锁，实际 {:?}",
            started.elapsed()
        );
        let status = child.wait().expect("等待子进程");
        assert!(status.success(), "子进程应正常退出");
        let _ = std::fs::remove_dir_all(target.parent().expect("parent"));
    }
}
