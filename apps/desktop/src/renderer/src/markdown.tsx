/**
 * 轻量 Markdown 渲染（P5-01 文档详情）。
 *
 * 不引第三方渲染器：只支持文档里最常用的块（标题/段落/列表/引用/代码围栏）与
 * 行内（粗体/斜体/行内代码/链接）。所有文本都走 React 文本节点，不用
 * `dangerouslySetInnerHTML`，所以模型产出的 HTML 不会被当标签执行。
 */

import type { ReactElement, ReactNode } from 'react'

export type MarkdownBlock =
  | { kind: 'heading'; level: number; text: string }
  | { kind: 'paragraph'; text: string }
  | { kind: 'code'; lang: string; text: string }
  | { kind: 'list'; ordered: boolean; items: string[] }
  | { kind: 'quote'; text: string }

const HEADING = /^(#{1,6})\s+(.*)$/
const UL = /^[-*]\s+(.*)$/
const OL = /^\d+\.\s+(.*)$/
const QUOTE = /^>\s?(.*)$/
const FENCE = /^```(\w*)\s*$/

/** 把 Markdown 切成块；未闭合的代码围栏按到文末处理。 */
export function parseMarkdown(source: string): MarkdownBlock[] {
  const lines = source.replace(/\r\n?/g, '\n').split('\n')
  const blocks: MarkdownBlock[] = []
  let index = 0
  while (index < lines.length) {
    const line = lines[index] ?? ''
    if (line.trim() === '') {
      index += 1
      continue
    }
    const fence = FENCE.exec(line.trim())
    if (fence !== null) {
      const lang = fence[1] ?? ''
      const body: string[] = []
      index += 1
      while (index < lines.length && (lines[index] ?? '').trim() !== '```') {
        body.push(lines[index] ?? '')
        index += 1
      }
      if (index < lines.length) index += 1
      blocks.push({ kind: 'code', lang, text: body.join('\n') })
      continue
    }
    const heading = HEADING.exec(line)
    if (heading !== null) {
      blocks.push({
        kind: 'heading',
        level: heading[1]?.length ?? 1,
        text: heading[2]?.trim() ?? ''
      })
      index += 1
      continue
    }
    if (QUOTE.test(line)) {
      const body: string[] = []
      while (index < lines.length) {
        const quote = QUOTE.exec(lines[index] ?? '')
        if (quote === null) break
        body.push(quote[1] ?? '')
        index += 1
      }
      blocks.push({ kind: 'quote', text: body.join('\n') })
      continue
    }
    if (UL.test(line) || OL.test(line)) {
      const ordered = OL.test(line)
      const items: string[] = []
      while (index < lines.length) {
        const item = ordered ? OL.exec(lines[index] ?? '') : UL.exec(lines[index] ?? '')
        if (item === null) break
        items.push(item[1]?.trim() ?? '')
        index += 1
      }
      blocks.push({ kind: 'list', ordered, items })
      continue
    }
    const paragraph: string[] = [line]
    index += 1
    while (index < lines.length) {
      const next = lines[index] ?? ''
      if (
        next.trim() === '' ||
        HEADING.test(next) ||
        FENCE.test(next.trim()) ||
        QUOTE.test(next) ||
        UL.test(next) ||
        OL.test(next)
      ) {
        break
      }
      paragraph.push(next)
      index += 1
    }
    blocks.push({ kind: 'paragraph', text: paragraph.join('\n') })
  }
  return blocks
}

const INLINE = /(`[^`]+`|\*\*[^*]+\*\*|\*[^*]+\*|\[[^\]]+\]\([^)]+\))/g

function safeHref(href: string): string | null {
  const value = href.trim()
  if (value.startsWith('https://') || value.startsWith('http://')) return value
  if (value.startsWith('/') || value.startsWith('#')) return value
  return null
}

/** 行内标记；返回 React 节点，不拼 HTML 字符串。 */
export function renderInline(text: string, keyPrefix: string): ReactNode[] {
  const nodes: ReactNode[] = []
  let last = 0
  let seq = 0
  for (const match of text.matchAll(INLINE)) {
    const start = match.index ?? 0
    if (start > last) nodes.push(text.slice(last, start))
    const token = match[0]
    const key = `${keyPrefix}-${seq++}`
    if (token.startsWith('`')) {
      nodes.push(<code key={key}>{token.slice(1, -1)}</code>)
    } else if (token.startsWith('**')) {
      nodes.push(<strong key={key}>{token.slice(2, -2)}</strong>)
    } else if (token.startsWith('*')) {
      nodes.push(<em key={key}>{token.slice(1, -1)}</em>)
    } else {
      const link = /^\[([^\]]+)\]\(([^)]+)\)$/.exec(token)
      const href = link === null ? null : safeHref(link[2] ?? '')
      nodes.push(
        href === null || link === null ? (
          token
        ) : (
          <a key={key} href={href} target="_blank" rel="noreferrer">
            {link[1]}
          </a>
        )
      )
    }
    last = start + token.length
  }
  if (last < text.length) nodes.push(text.slice(last))
  return nodes
}

/** 渲染一整篇 Markdown。 */
export function MarkdownView({ source }: { source: string }): ReactElement {
  return (
    <div className="ai-markdown" data-testid="markdown-view">
      {parseMarkdown(source).map((block, index) => {
        const key = `block-${index}`
        switch (block.kind) {
          case 'heading': {
            const Tag = `h${Math.min(block.level, 6)}` as 'h1'
            return <Tag key={key}>{renderInline(block.text, key)}</Tag>
          }
          case 'code':
            return (
              <pre key={key}>
                <code>{block.text}</code>
              </pre>
            )
          case 'list': {
            const Tag = block.ordered ? 'ol' : 'ul'
            return (
              <Tag key={key}>
                {block.items.map((item, itemIndex) => (
                  <li key={`${key}-${itemIndex}`}>{renderInline(item, `${key}-${itemIndex}`)}</li>
                ))}
              </Tag>
            )
          }
          case 'quote':
            return <blockquote key={key}>{renderInline(block.text, key)}</blockquote>
          default:
            return <p key={key}>{renderInline(block.text, key)}</p>
        }
      })}
    </div>
  )
}
