# M9 P4-05 实施记录：过期 worktree 清理

> 日期：2026-12-06
> 范围：P4-05 清理策略

## 1. 已完成

| 项 | 交付 |
|---|---|
| 目录 | 只清 `%TEMP%/ai-ide-worktrees/` 下的子目录 |
| TTL | 默认 7 天；`AIIDE_WORKTREE_TTL_HOURS` 可覆盖；`0` 关闭 |
| 判定 | `is_stale(modified, now, ttl)` 纯函数；只看最后修改时间 |
| 清理 | 先 `git worktree remove --force`（找主工作树用 `git worktree list --porcelain`），失败退回 `remove_dir_all` |
| 保留 | **不删 `aiide/run-*` 分支**；已提交成果仍可恢复 |
| 触发 | 内核启动后 `spawn_blocking` 跑一次，不阻塞 hello |
| 测试 | TTL=0 关闭、超 TTL 判 stale、当前目录不 stale |

## 2. 验证

| 项 | 结果 |
|---|---|
| `cargo test -p ai-ide-core --lib` | **247 passed**（含 cleanup 单测） |
| `cargo fmt --check` / `clippy -D warnings` | 通过 / 0 error |

## 3. 边界

- **只按 mtime**：长时间运行但目录 mtime 很旧的 worktree 可能被误删；当前 TTL 7 天，实际风险低。
- **启动时清一次**：运行期间不会周期清理。
- 清理失败只跳过，不重试、不告警到 UI。
- 不清理分支；分支多了需要用户或后续 GC。
- 只清默认 temp 目录；自定义 worktree 路径不在此策略内。

## 4. 下一刀

- 周期清理或退出时清理。
- 活跃 worktree 标记（`.active`），避免误删长期运行。
- 分支 GC 与「保留最近 N 个」策略。
