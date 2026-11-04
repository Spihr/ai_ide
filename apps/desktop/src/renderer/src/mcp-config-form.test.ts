/**
 * MCP 配置表单纯函数测试。
 *
 * 这一层是「用户手写的东西 → 一份合法配置」的唯一关卡，所以每条规则都单独钉：
 * 校验漏一条，用户得到的是内核回来的 `8008`，而那句话解释不了「哪一行填错了」。
 */

import { describe, expect, it } from 'vitest'

import type { McpServerDraft } from '@ai-ide/shared-types'

import {
  buildServerDraft,
  emptyServerForm,
  formOfServer,
  formatKeyValues,
  isStdioTransport,
  parseKeyValues,
  parseLines,
  serverNameProblem,
  summarizeServer
} from './mcp-config-form'

function draft(patch: Partial<McpServerDraft> = {}): McpServerDraft {
  return {
    name: 'fs',
    transport: 'stdio',
    command: 'cmd',
    args: ['/C', 'npx', '--yes', 'server-filesystem'],
    env: { TOKEN: '${TOKEN}', EMPTY: '' },
    headers: {},
    disabled: false,
    ...patch
  }
}

describe('行解析', () => {
  it('args 按行切、去首尾空白、丢空行', () => {
    expect(parseLines('  /C \n\n npx\n  --yes  \n')).toEqual(['/C', 'npx', '--yes'])
    expect(parseLines('')).toEqual([])
  })

  it('env 按第一个等号切，值里的等号保留', () => {
    const parsed = parseKeyValues('TOKEN=abc==\nPATH=/usr/bin')
    expect(parsed).toEqual({ ok: true, value: { TOKEN: 'abc==', PATH: '/usr/bin' } })
    // 空值合法（等于「设成空串」），别当成写错。
    expect(parseKeyValues('EMPTY=')).toEqual({ ok: true, value: { EMPTY: '' } })
  })

  it('缺等号 / 缺 KEY 都报行号', () => {
    const missingEquals = parseKeyValues('TOKEN')
    expect(missingEquals.ok).toBe(false)
    if (!missingEquals.ok) expect(missingEquals.reason).toContain('第 1 行')

    const missingKey = parseKeyValues('OK=1\n=abc')
    expect(missingKey.ok).toBe(false)
    if (!missingKey.ok) expect(missingKey.reason).toContain('第 2 行')
  })

  it('formatKeyValues 与 parseKeyValues 往返一致', () => {
    const text = formatKeyValues({ B: '2', A: '1' })
    expect(text).toBe('A=1\nB=2')
    expect(parseKeyValues(text)).toEqual({ ok: true, value: { A: '1', B: '2' } })
  })
})

describe('Server 名校验', () => {
  it('空、含空格、含双下划线都不行', () => {
    expect(serverNameProblem('  ')).toContain('不能为空')
    expect(serverNameProblem('my fs')).toContain('空格')
    // 命名空间是 `mcp__<server>__<tool>`：名字里再来一个 `__` 就拆错位置了。
    expect(serverNameProblem('a__b')).toContain('__')
  })

  it('普通名字与单个下划线放行', () => {
    expect(serverNameProblem('fs')).toBeNull()
    expect(serverNameProblem('my_fs')).toBeNull()
  })
})

describe('表单 → 配置', () => {
  it('stdio 必须填 command', () => {
    const result = buildServerDraft({ ...emptyServerForm('stdio'), name: 'fs' })
    expect(result.ok).toBe(false)
    if (!result.ok) expect(result.reason).toContain('command')
  })

  it('stdio 条目只留 stdio 字段，空 cwd 不写进文件', () => {
    const result = buildServerDraft({
      ...emptyServerForm('stdio'),
      name: 'fs',
      command: '  cmd ',
      argsText: '/C\nnpx\n--yes\npkg',
      envText: 'TOKEN=${TOKEN}',
      cwd: '   ',
      // 上一次填过的 HTTP 字段：保存时必须丢掉。
      url: 'https://leftover.example',
      headersText: 'X=1'
    })

    expect(result.ok).toBe(true)
    if (result.ok) {
      expect(result.value).toEqual({
        name: 'fs',
        transport: 'stdio',
        command: 'cmd',
        args: ['/C', 'npx', '--yes', 'pkg'],
        env: { TOKEN: '${TOKEN}' },
        headers: {},
        disabled: false
      })
      expect('cwd' in result.value).toBe(false)
      expect('url' in result.value).toBe(false)
    }
  })

  it('HTTP 条目清掉 command / args / env / cwd', () => {
    const result = buildServerDraft({
      ...emptyServerForm('http'),
      name: 'remote',
      url: ' https://example.com/mcp ',
      headersText: 'Authorization=Bearer ${TOKEN}',
      command: 'npx',
      argsText: 'leftover',
      envText: 'A=1',
      cwd: 'C:\\tmp'
    })

    expect(result.ok).toBe(true)
    if (result.ok) {
      expect(result.value).toEqual({
        name: 'remote',
        transport: 'http',
        args: [],
        env: {},
        url: 'https://example.com/mcp',
        headers: { Authorization: 'Bearer ${TOKEN}' },
        disabled: false
      })
    }
  })

  it('URL 缺协议头会被拦住——内核只认 http(s)', () => {
    const result = buildServerDraft({ ...emptyServerForm('sse'), name: 'x', url: 'example.com/mcp' })
    expect(result.ok).toBe(false)
    if (!result.ok) expect(result.reason).toContain('http://')
  })

  it('transport 非法值直接报出允许范围', () => {
    const result = buildServerDraft({ ...emptyServerForm('websocket'), name: 'x' })
    expect(result.ok).toBe(false)
    if (!result.ok) expect(result.reason).toContain('streamable-http')
  })

  it('transport 留空表示「文件里不写 type」，仍按 stdio 校验 command', () => {
    const withCommand = buildServerDraft({ ...emptyServerForm(''), name: 'x', command: 'node' })
    expect(withCommand.ok).toBe(true)
    if (withCommand.ok) expect(withCommand.value.transport).toBe('')

    const withoutCommand = buildServerDraft({ ...emptyServerForm(''), name: 'x' })
    expect(withoutCommand.ok).toBe(false)
  })

  it('disabled 原样透传（停用不等于删掉）', () => {
    const result = buildServerDraft({
      ...emptyServerForm('stdio'),
      name: 'fs',
      command: 'cmd',
      disabled: true
    })
    expect(result.ok).toBe(true)
    if (result.ok) expect(result.value.disabled).toBe(true)
  })
})

describe('配置 → 表单', () => {
  it('回填 args / env / cwd，且 ${ENV} 保持原样', () => {
    const form = formOfServer(draft({ cwd: 'C:\\work' }))
    expect(form.argsText).toBe('/C\nnpx\n--yes\nserver-filesystem')
    expect(form.envText).toBe('EMPTY=\nTOKEN=${TOKEN}')
    expect(form.cwd).toBe('C:\\work')
    expect(form.transport).toBe('stdio')
  })

  it('回填再保存不丢字段（改名除外）', () => {
    const form = formOfServer(draft({ cwd: 'C:\\work' }))
    const rebuilt = buildServerDraft(form)
    expect(rebuilt.ok).toBe(true)
    if (rebuilt.ok) expect(rebuilt.value).toEqual(draft({ cwd: 'C:\\work' }))
  })
})

describe('列表摘要', () => {
  it('stdio 显示命令与参数，HTTP 显示 url', () => {
    expect(summarizeServer(draft())).toContain('cmd /C npx')
    expect(summarizeServer(draft({ transport: 'http', url: 'https://x/mcp' }))).toContain('https://x/mcp')
  })

  it('缺关键字段时如实说缺，而不是显示空行', () => {
    expect(summarizeServer(draft({ command: undefined }))).toContain('缺 command')
    expect(summarizeServer(draft({ transport: 'http' }))).toContain('缺 url')
  })

  it('isStdioTransport 把空串也算 stdio（文件里省略 type 的老写法）', () => {
    expect(isStdioTransport('')).toBe(true)
    expect(isStdioTransport('stdio')).toBe(true)
    expect(isStdioTransport('http')).toBe(false)
  })
})
