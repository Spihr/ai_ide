# Changelog

## 0.3.0 — 2026-12-06

M9 收口版本：长任务/后台、worktree 隔离、交付物、跨 run 变更集与生态元数据。

### Added

- **目标与后台**：`goal.*`、`agent.start.goal_id`、自动续跑、重启恢复、轮次/步数/token/费用预算、目标面板。
- **定时任务**：`schedule.*`、15s worker、60s 调度租约、目标面板管理。
- **worktree 隔离**：`agent.start.worktree`、`aiide/run-*` 分支、artifact、diff 预览、显式合并、合并后清理、过期 TTL 清理。
- **交付物**：checkpoint/worktree/document 三类 artifact；`present` 工具；react-markdown + GFM 文档详情。
- **变更集**：`git.changeset`、按 run 展开、单文件 diff、Markdown/CSV 导出、`goal.changeset` 目标聚合。
- **生态元数据**：插件 `author/homepage/license/icon/tags`；技能 `source/pluginId`；`skill.get` 技能详情。
- **协议**：115 个已接线方法（原 105 → 115）。

### Changed

- `AgentArtifact` 增 `content`。
- `AgentRun` 增 `goal_id`，`AgentRunView` 同步。
- `PluginSummary` 增市场元数据字段。
- `SkillInfo` 增 `source` 与 `pluginId`。
- 前端新增依赖 `react-markdown`、`remark-gfm`。

### Fixed

- 调度任务多实例重复触发（租约）。
- worktree 合并后残留分支/工作树（合并成功清理）。
- 检查点产物未进入 `agent_run.artifacts`。

### Verification

- 协议 405、core 247、agent_flow 17、plugin 68、store/git 通过。
- 前端 42 文件 734 项、typecheck/lint/build 通过。
- `cargo fmt --check` / `clippy -D warnings` 通过。

详见 [`docs/70-0.3.0发布说明.md`](./docs/70-0.3.0发布说明.md)。
