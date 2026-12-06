/**
 * CommonMark 渲染（P5-01 文档详情）。
 *
 * 用 `react-markdown`（remark 解析器）保证 CommonMark 完整性，再挂 `remark-gfm`
 * 支持表格、任务列表、删除线、自动链接。安全边界：
 *
 * - 不启用 `rehype-raw`，原始 HTML 不会变成 DOM；
 * - 链接只允许 http(s)、`/`、`#`，其它协议按纯文本渲染；
 * - 外链统一 `target=_blank` + `rel=noreferrer`。
 */

import type { ReactElement } from 'react'
import ReactMarkdown, { type Components } from 'react-markdown'
import remarkGfm from 'remark-gfm'

function safeHref(href: string | undefined): string | null {
  const value = (href ?? '').trim()
  if (value.startsWith('https://') || value.startsWith('http://')) return value
  if (value.startsWith('/') || value.startsWith('#')) return value
  return null
}

const components: Components = {
  a({ href, children }) {
    const safe = safeHref(href)
    if (safe === null) return <span>{children}</span>
    return (
      <a href={safe} target="_blank" rel="noreferrer">
        {children}
      </a>
    )
  }
}

export function MarkdownView({ source }: { source: string }): ReactElement {
  return (
    <div className="ai-markdown" data-testid="markdown-view">
      <ReactMarkdown remarkPlugins={[remarkGfm]} components={components}>
        {source}
      </ReactMarkdown>
    </div>
  )
}
