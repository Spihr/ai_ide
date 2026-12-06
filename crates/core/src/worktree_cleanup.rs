//! P4-05：过期 worktree 清理。
//!
//! 隔离运行把工作树建在 `%TEMP%/ai-ide-worktrees/<repo>-<run8>`，分支
//! `aiide/run-*` 留在仓库里。清理只删工作树目录与 git 元数据，**不删分支**，
//! 所以已提交的成果仍可从分支恢复。

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

const DEFAULT_TTL_HOURS: u64 = 24 * 7;

/// 判断一个目录是否过期；`ttl` 为 0 表示不清理。
pub fn is_stale(modified: SystemTime, now: SystemTime, ttl: Duration) -> bool {
    if ttl.is_zero() {
        return false;
    }
    now.duration_since(modified)
        .map(|age| age > ttl)
        .unwrap_or(false)
}

fn ttl() -> Duration {
    let hours = std::env::var("AIIDE_WORKTREE_TTL_HOURS")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(DEFAULT_TTL_HOURS);
    Duration::from_secs(hours.saturating_mul(60 * 60))
}

fn root_dir() -> PathBuf {
    std::env::temp_dir().join("ai-ide-worktrees")
}

fn main_worktree(worktree: &Path) -> Option<PathBuf> {
    let output = std::process::Command::new("git")
        .arg("-C")
        .arg(worktree)
        .args(["worktree", "list", "--porcelain"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .find_map(|line| line.strip_prefix("worktree ").map(PathBuf::from))
}

/// 删除超过 TTL 的 worktree；返回删掉的目录数。
///
/// 先尝试 `git worktree remove --force`（顺带清理元数据），失败再退回删目录。
pub fn cleanup_stale() -> usize {
    let ttl = ttl();
    if ttl.is_zero() {
        return 0;
    }
    let dir = root_dir();
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return 0;
    };
    let now = SystemTime::now();
    let mut removed = 0;
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        let Ok(modified) = metadata.modified() else {
            continue;
        };
        if !is_stale(modified, now, ttl) {
            continue;
        }
        let mut cleaned = false;
        if let Some(main) = main_worktree(&path) {
            cleaned = std::process::Command::new("git")
                .arg("-C")
                .arg(main)
                .args(["worktree", "remove", "--force"])
                .arg(&path)
                .status()
                .map(|status| status.success())
                .unwrap_or(false);
        }
        if !cleaned {
            let _ = std::fs::remove_dir_all(&path);
        }
        removed += 1;
    }
    removed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ttl_zero_disables_cleanup() {
        let now = SystemTime::now();
        let old = now - Duration::from_secs(60 * 60 * 24 * 30);
        assert!(!is_stale(old, now, Duration::ZERO));
        assert!(is_stale(old, now, Duration::from_secs(60 * 60 * 24)));
        assert!(!is_stale(now, now, Duration::from_secs(60 * 60 * 24)));
    }
}
