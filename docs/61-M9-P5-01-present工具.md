# M9 P5-01 实施记录：present 工具与 document 产物

> 日期：2026-12-06
> 范围：P5-01 第二刀（模型主动发布文档产物）

## 1. 已完成

| 项 | 交付 |
|---|---|
| 工具 | `present(title, content)`：核心注册表追加，`read_only=true` |
| 产物 | 写入当前 run 的 `AgentArtifact { kind:"document", title, content }` |
| 协议 | `AgentArtifact.content: Option<String>`（serde default，旧数据兼容） |
| 放行 | `present` 加入本轮 extra read tools，权限闸门不问；不写磁盘 |
| UI | document artifact 带「查看文档」按钮，展开正文 |
| 测试 | mock 上游调 `present` → `agent.get` 的 artifacts 含 document 标题/正文 |

## 2. 验证

| 项 | 结果 |
|---|---|
| `cargo test -p ai-ide-core --test agent_flow` | **17 passed** |
| `cargo test -p ai-ide-protocol --lib` | 398 passed |
| `cargo test -p ai-ide-core --lib` | 247 passed |
| `pnpm typecheck` / `pnpm lint` / `pnpm test` / `pnpm build` | 通过 / 通过 / 728 passed / 通过 |
| `cargo fmt --check` / `clippy -D warnings` | 通过 / 0 error |

## 3. 边界

- **只在 lead（全量过滤）可用**：`coder` 等显式白名单预设没有 `present`，会回 4106。
- 正文只进 `agent_run.artifacts` JSON，不落独立文档表，无法跨 run 查询/搜索。
- 没有 Markdown 渲染，只有 `pre` 原样文本。
- 工具没有写文件；文档不在工作区，不进 git/worktree。
- 没有产物版本、更新、删除；同一 run 多次 `present` 会产生多条。
- 运行列表摘要不含 artifacts，需 `agent.get`。

## 4. 下一刀

- 把 `present` 加入 coder 等预设白名单。
- Markdown 渲染 + 文档详情页。
- document 持久化到独立表，支持跨 run 检索。
- 与 P5-02 跨 run 变更集/交付物打包。
