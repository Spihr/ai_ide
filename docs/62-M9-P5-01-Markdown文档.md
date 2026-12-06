# M9 P5-01 实施记录：Markdown 渲染与文档详情

> 日期：2026-12-06
> 范围：P5-01 第三刀（document 产物可读）

## 1. 已完成

| 项 | 交付 |
|---|---|
| 渲染器 | `markdown.tsx`：标题 / 段落 / 有序无序列表 / 引用 / 围栏代码 / 粗体 / 斜体 / 行内代码 / 链接 |
| 安全 | 全部走 React 文本节点，不用 `dangerouslySetInnerHTML`；`javascript:` 链接被丢弃 |
| 详情 | 运行卡片 document artifact 点「查看文档」→ 标题 + 关闭 + Markdown 正文 |
| 样式 | `.ai-document` / `.ai-markdown` 基础排版 |
| 测试 | `markdown.test.tsx`：块解析、HTML 转义、`javascript:` 链接丢弃 |

## 2. 验证

| 项 | 结果 |
|---|---|
| `pnpm test` | 41 文件 **731 项全过** |
| `pnpm typecheck` / `pnpm lint` / `pnpm build` | 通过 / 通过 / 通过 |
| `cargo test -p ai-ide-core --test agent_flow` | 17 passed |
| `cargo test -p ai-ide-protocol --lib` | 398 passed |

## 3. 边界

- **不是完整 CommonMark**：不支持表格、图片、任务列表、脚注、HTML 块。
- 代码围栏不做语法高亮，只保留语言信息（未使用）。
- 链接只允许 http(s)、`/`、`#`；其它协议按纯文本显示。
- 文档详情是内联面板，不是独立窗口/路由；同一时刻只展开一篇。
- 文档仍未持久化到独立表，只存在 `agent_run.artifacts`。

## 4. 下一刀

- 表格/任务列表等常用扩展。
- 代码高亮。
- document 独立表 + 跨 run 检索/导出。
- P5-02 跨 run 变更集。
