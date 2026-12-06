# M9 P5-01 实施记录：完整 CommonMark

> 日期：2026-12-06
> 范围：P5-01 文档渲染升级

## 1. 已完成

| 项 | 交付 |
|---|---|
| 解析器 | `react-markdown@10`（remark/CommonMark），替换手写子集 |
| 扩展 | `remark-gfm@4`：表格、任务列表、删除线、自动链接 |
| 安全 | 不启用 `rehype-raw`；原始 HTML 不执行；链接只允许 http(s)、`/`、`#` |
| 样式 | 表格边框/单元格、代码块、引用、标题 |
| 测试 | 标题/列表/引用/代码、GFM 表格与任务列表、HTML 不执行、`javascript:` 链接丢弃 |

## 2. 验证

| 项 | 结果 |
|---|---|
| `pnpm test` | 41 文件 **732 项全过** |
| `pnpm typecheck` / `pnpm lint` / `pnpm build` | 通过 / 通过 / 通过 |
| 渲染测试 | `<table>` / `type="checkbox"` / 代码语言 class 均出现 |

## 3. 边界

- **CommonMark + GFM，不是全部扩展**：没有数学公式、脚注定义的自定义渲染、Mermaid。
- 代码高亮仍无（只有 `language-*` class）。
- 原始 HTML 被当文本/忽略，不支持内嵌 HTML。
- 链接协议白名单：http(s)、`/`、`#`；`mailto:` 等被按文本显示。
- 依赖体积增加：renderer 产物约 9.7 MB（含既有 Monaco 等）；未做按需加载。

## 4. 下一刀

- 代码高亮（`rehype-highlight` 或 shiki）。
- Mermaid / 数学公式按需。
- 文档独立表与导出。
- P5-02 跨 run 变更集。
