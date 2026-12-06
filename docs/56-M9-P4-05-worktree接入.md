# M9 P4-05 实施记录：运行接入 worktree

> 日期：2026-12-06
> 范围：P4-05 第二刀（`agent.start.worktree` 真正在隔离工作树里跑）

## 1. 已完成

| 项 | 交付 |
|---|---|
| 协议 | `agent.start.worktree: bool`（默认 false） |
| 创建 | 运行开始前 `git worktree add -b aiide/run-<run8> <temp>/ai-ide-worktrees/<name>-<run8> HEAD` |
| 工作区 | 用 worktree 路径经 `WorkspaceManager::open` 注册成独立 `Workspace`，本次运行的工具/规则/检查点都落在它上面 |
| 回退 | 创建失败（非 git 仓库 / git 不可用）只 warn，回落原工作区，不阻断运行 |
| 提交 | 运行结束（成功/失败/取消）对 worktree `commit_all("aiide run <id>")`，提交到 `aiide/run-*` 分支 |
| 原工作区 | 完全不动；测试断言 `README.md` 仍是 `original` |
| artifact | 运行结束写 `AgentArtifact { kind:"worktree", id/title: aiide/run-* }`，运行卡片显示隔离分支 |
| UI | Agent 面板「隔离运行」勾选，透传 `worktree` |
| 测试 | `worktree_isolation_keeps_original_clean`：git repo + write 工具 + `worktree:true`，断言原文件不变、分支存在、分支内容为 worktree 改动、`agent.get` 回 worktree artifact |

## 2. 验证

| 项 | 结果 |
|---|---|
| `cargo test -p ai-ide-core --test agent_flow` | **15 passed**（含 worktree 隔离） |
| `cargo test -p ai-ide-git --lib worktree` | 3 passed |
| `pnpm typecheck` / `pnpm test` / `pnpm build` | 通过 / 728 passed / 通过 |
| `cargo fmt --check` / `clippy -D warnings` | 通过 / 0 error |

## 3. 边界

- **没有合并**：分支 `aiide/run-*` 留给用户合并/审查；没有 merge 入口与冲突处理。
- **artifact 只有分支名**：没有 diff 文件清单，也没有点击合并动作。
- **没有 UI 开关**：Agent 面板已有「隔离运行」勾选；目标/定时任务没有。
- **自动续跑不继承**：`worktree` 在 goal 续跑参数里是 false；每轮不会自动再建 worktree。
- **临时目录不清理**：`%TEMP%/ai-ide-worktrees` 会累积；没有过期回收。
- 只在 git 仓库有效；非 git 仓库自动回落。
- 写工具仍要过权限闸门；测试用 `permissions_override.allow_tools` 放行。

## 4. 下一刀

- 目标/面板的 worktree 开关。
- 运行结束把 `aiide/run-*` 写进 artifacts，团队视图可点。
- 合并到原分支的显式动作（用户确认后 merge）。
- 过期 worktree 清理。
