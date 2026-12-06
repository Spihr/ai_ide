import { renderToStaticMarkup } from 'react-dom/server'
import { describe, expect, it } from 'vitest'

import { MarkdownView, parseMarkdown } from './markdown'

describe('markdown', () => {
  it('splits headings, list, quote and fenced code', () => {
    const blocks = parseMarkdown(
      '# 标题\n\n- 一\n- 二\n\n> 引用\n\n```ts\nconst a = 1\n```'
    )
    expect(blocks.map((block) => block.kind)).toEqual([
      'heading',
      'list',
      'quote',
      'code'
    ])
  })

  it('renders inline marks without executing html', () => {
    const html = renderToStaticMarkup(
      <MarkdownView source={'## 结论\n\n**粗体** 与 `code`，还有 [官网](https://example.com)\n\n<script>alert(1)</script>'} />
    )
    expect(html).toContain('<h2>结论</h2>')
    expect(html).toContain('<strong>粗体</strong>')
    expect(html).toContain('<code>code</code>')
    expect(html).toContain('href="https://example.com"')
    expect(html).toContain('&lt;script&gt;')
    expect(html).not.toContain('<script>')
  })

  it('drops javascript links', () => {
    const html = renderToStaticMarkup(
      <MarkdownView source={'[坏链接](javascript:alert(1))'} />
    )
    expect(html).not.toContain('href="javascript:')
    expect(html).toContain('[坏链接](javascript:alert(1))')
  })
})
