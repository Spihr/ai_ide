import { renderToStaticMarkup } from 'react-dom/server'
import { describe, expect, it } from 'vitest'

import { MarkdownView } from './markdown'

describe('markdown', () => {
  it('renders CommonMark headings, lists, code and quote', () => {
    const html = renderToStaticMarkup(
      <MarkdownView
        source={'# 标题\n\n- 一\n- 二\n\n> 引用\n\n```ts\nconst a = 1\n```'}
      />
    )
    expect(html).toContain('<h1>标题</h1>')
    expect(html).toContain('<ul>')
    expect(html).toContain('<li>一</li>')
    expect(html).toContain('<blockquote>')
    expect(html).toContain('<code class="language-ts">const a = 1')
  })

  it('supports GFM tables and task lists', () => {
    const html = renderToStaticMarkup(
      <MarkdownView
        source={'| 列 | 值 |\n| --- | --- |\n| a | 1 |\n\n- [x] 完成\n- [ ] 未完成'}
      />
    )
    expect(html).toContain('<table>')
    expect(html).toContain('<th>列</th>')
    expect(html).toContain('type="checkbox"')
  })

  it('renders inline marks without executing html', () => {
    const html = renderToStaticMarkup(
      <MarkdownView
        source={
          '## 结论\n\n**粗体** 与 `code`，还有 [官网](https://example.com)\n\n<script>alert(1)</script>'
        }
      />
    )
    expect(html).toContain('<h2>结论</h2>')
    expect(html).toContain('<strong>粗体</strong>')
    expect(html).toContain('<code>code</code>')
    expect(html).toContain('href="https://example.com"')
    expect(html).not.toContain('<script>')
  })

  it('drops javascript links', () => {
    const html = renderToStaticMarkup(
      <MarkdownView source={'[坏链接](javascript:alert(1))'} />
    )
    expect(html).not.toContain('href="javascript:')
  })
})
