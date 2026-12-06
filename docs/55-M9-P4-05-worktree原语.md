# M9 P4-05 实施记录：Worktree 隔离（原语）

> 日期：2026-12-06
> 范围：P4-05 第一刀（git worktree 原语），尚未接到 Agent 运行路径

## 1. 已完成

| 项 | 交付 |
|---|---|
| 建 worktree | `GitRepo::worktree_add(path, branch)`：`git worktree add -b aiide/... <path> HEAD` |
| 删 worktree | `GitRepo::worktree_remove(path)`：`--force`，容忍 Agent 留下的未提交文件 |
| 提交 | `GitRepo::commit_all(message)`：`git add -A` + `git commit -F -`；无改动返回 `false` |
| 边界校验 | 分支名必须 `aiide/` 前缀且 ≤120 字符；路径必须绝对 |
| 测试 | 建 worktree → 写文件 → 提交 → 空提交返回 false → 删除；非法分支/相对路径拒绝 |

## 2. 验证

| 项 | 结果 |
|---|---|
| `cargo test -p ai-ide-git --lib worktree` | **3 passed** |
| `cargo fmt --check` / `clippy -D warnings` | 通过 / 0 error |

## 3. 未做（真正隔离还缺）

- **接入 Agent 运行**：`agent.start` 还没有「在 worktree 里跑」的开关。
- **工作区切换**：需要在 run 开始时用 worktree 路径打开/替换 `Workspace`，结束时决定保留还是合并。
- **合并/回滚**：当前只有 branch 与提交原语，没有 merge 回原分支、冲突处理、UI 入口。
- **清理**：没有过期 worktree 回收策略。
- **artifact**：没有把 worktree 分支写进 `AgentArtifact`，团队视图看不到。

## 4. 设计取舍

1. **先做原语**：worktree 建/删/提交是最容易出错的一层，先单独测试，再接到运行路径。
2. **分支前缀 `aiide/`**：避免误建到用户分支命名空间。
3. **`commit_all` 容忍空提交**：Agent 可能没有改动，空提交应返回 false 而不是报错。
4. **不自动 merge**：隔离出来的分支先留给用户审查；自动合会在冲突时把原工作区弄脏。
