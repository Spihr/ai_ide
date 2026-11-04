/**
 * MCP 配置表单 ↔ `McpServerDraft` 的纯函数层。
 *
 * 为什么单独一个文件而不是塞进面板组件：这一层是「用户手写的东西能不能变成一份
 * 合法配置」的唯一判定点。面板只负责把 `ok: false` 的 reason 显示出来，所有校验
 * 规则都在这里，也在这里被单测钉住。
 *
 * 三条与内核一致的硬约束（写在这里是因为面板必须**先**拦住，不能等内核回 `8008`）：
 *
 * 1. **`name` 不能含空白和 `__`**：它是 `mcpServers` 的 key，同时会被拼进
 *    `mcp__<server>__<tool>` 这个命名空间；带 `__` 的名字会让工具的命名空间解析
 *    拆错位置，带空白则到处都要引号。
 * 2. **`stdio` 必须有 `command`；`http` / `sse` / `streamable-http` 必须有 `url`**：
 *    这是内核装载时唯一的「这条能不能跑」判据，缺了就是一条死配置。
 * 3. **不该出现的字段要清掉**：`stdio` 条目里留着上一次填的 `url`、或者 HTTP 条目
 *    里留着 `command`，内核要么忽略要么按 `command` 优先推错 transport。保存时按
 *    transport 归一化，文件里只留该有的键。
 */

import type { McpServerDraft } from '@ai-ide/shared-types'

/** `mcp.json` 里 `type` 的合法取值（空串表示文件里不写 `type`，由 command/url 推）。 */
export const MCP_TRANSPORTS = ['stdio', 'http', 'sse', 'streamable-http'] as const

export type McpTransport = (typeof MCP_TRANSPORTS)[number]

/**
 * 表单态：一律用字符串保存用户输入。
 *
 * 不用数组 / 对象存 `args` / `env`，是因为用户正在编辑的东西经常是**半句话**——
 * 一行还没写完就被 `split('\n')` 抖成数组，光标位置与空行都会变形。文本原样留着，
 * 只在保存那一刻解析。
 */
export interface McpServerForm {
  name: string
  transport: string
  command: string
  argsText: string
  envText: string
  cwd: string
  url: string
  headersText: string
  disabled: boolean
}

export function isStdioTransport(transport: string): boolean {
  return transport === '' || transport === 'stdio'
}

export function emptyServerForm(transport: string = 'stdio'): McpServerForm {
  return {
    name: '',
    transport,
    command: '',
    argsText: '',
    envText: '',
    cwd: '',
    url: '',
    headersText: '',
    disabled: false
  }
}

/** 把文件里的一条配置摊成表单。`${ENV}` 原样保留（读的就是原文）。 */
export function formOfServer(draft: McpServerDraft): McpServerForm {
  return {
    name: draft.name,
    transport: draft.transport,
    command: draft.command ?? '',
    argsText: draft.args.join('\n'),
    envText: formatKeyValues(draft.env),
    cwd: draft.cwd ?? '',
    url: draft.url ?? '',
    headersText: formatKeyValues(draft.headers),
    disabled: draft.disabled
  }
}

/** `Key → Value` 映射 → 每行一条 `Key=Value`（空值写成 `Key=`，与用户手写习惯一致）。 */
export function formatKeyValues(map: { [key: string]: string | undefined }): string {
  return Object.keys(map)
    .sort()
    .map((key) => `${key}=${map[key] ?? ''}`)
    .join('\n')
}

/** 逐行去空行、去首尾空白；`args` 用它（参数里的空格在行内，不在行首尾）。 */
export function parseLines(text: string): string[] {
  const lines: string[] = []
  for (const line of text.split(/\r?\n/)) {
    const trimmed = line.trim()
    if (trimmed.length > 0) lines.push(trimmed)
  }
  return lines
}

/**
 * 每行 `KEY=VALUE` 解析成映射。
 *
 * 三条取舍：
 * - 只按**第一个** `=` 切：`TOKEN=abc==` 这种 base64 尾巴不能被吃掉；
 * - 值里的 `${ENV}` 原样留着——展开是内核在装载时做的事，面板不回填明文；
 * - 空 KEY 视为写错（`=abc` 没有意义），直接报错并指出行号，让用户能定位。
 */
export function parseKeyValues(
  text: string
): { ok: true; value: Record<string, string> } | { ok: false; reason: string } {
  const value: Record<string, string> = {}
  const lines = text.split(/\r?\n/)
  for (let index = 0; index < lines.length; index += 1) {
    const raw = lines[index] ?? ''
    const line = raw.trim()
    if (line.length === 0) continue

    const at = line.indexOf('=')
    if (at < 0) {
      return { ok: false, reason: `第 ${index + 1} 行不是 KEY=VALUE 的形式：${line}` }
    }
    const key = line.slice(0, at).trim()
    if (key.length === 0) {
      return { ok: false, reason: `第 ${index + 1} 行缺 KEY：${line}` }
    }
    value[key] = line.slice(at + 1).trim()
  }
  return { ok: true, value }
}

/** Server 名能不能用作 key / 命名空间的一段。合法返回 `null`。 */
export function serverNameProblem(name: string): string | null {
  const trimmed = name.trim()
  if (trimmed.length === 0) return 'Server 名不能为空。'
  if (/\s/.test(trimmed)) return 'Server 名里不能有空格——它要拼进 `mcp__<server>__<tool>`。'
  if (trimmed.includes('__')) {
    return 'Server 名里不能有连续下划线 `__`：命名空间靠它分隔，会解析到错的工具上。'
  }
  return null
}

/**
 * 表单 → 待写盘的一条配置。
 *
 * 按 `transport` 归一化：stdio 只留 command / args / env / cwd，HTTP 系只留 url /
 * headers。这样「从 stdio 改成 http」不会在文件里留一份带 `command` 的 HTTP 条目
 * ——那会让内核按 command 推回 stdio，用户改了却像没改。
 */
export function buildServerDraft(
  form: McpServerForm
): { ok: true; value: McpServerDraft } | { ok: false; reason: string } {
  const name = form.name.trim()
  const nameProblem = serverNameProblem(name)
  if (nameProblem !== null) return { ok: false, reason: nameProblem }

  const transport = form.transport.trim()
  if (transport !== '' && !(MCP_TRANSPORTS as readonly string[]).includes(transport)) {
    return {
      ok: false,
      reason: `transport 只能是 ${MCP_TRANSPORTS.join(' / ')}（或留空由内核推断），收到「${transport}」。`
    }
  }

  if (isStdioTransport(transport)) {
    const command = form.command.trim()
    if (command.length === 0) {
      return { ok: false, reason: 'stdio 类型必须填 command（要启动的可执行文件）。' }
    }
    const env = parseKeyValues(form.envText)
    if (!env.ok) return { ok: false, reason: `环境变量：${env.reason}` }
    const cwd = form.cwd.trim()

    return {
      ok: true,
      value: {
        name,
        transport,
        command,
        args: parseLines(form.argsText),
        env: env.value,
        ...(cwd.length === 0 ? {} : { cwd }),
        headers: {},
        disabled: form.disabled
      }
    }
  }

  const url = form.url.trim()
  if (url.length === 0) {
    return { ok: false, reason: `${transport} 类型必须填 url。` }
  }
  if (!/^https?:\/\//i.test(url)) {
    return { ok: false, reason: `url 要以 http:// 或 https:// 开头，收到「${url}」。` }
  }
  const headers = parseKeyValues(form.headersText)
  if (!headers.ok) return { ok: false, reason: `请求头：${headers.reason}` }

  return {
    ok: true,
    value: {
      name,
      transport,
      args: [],
      env: {},
      url,
      headers: headers.value,
      disabled: form.disabled
    }
  }
}

/** 列表里那一行摘要：说清「它是什么、怎么跑起来的」。 */
export function summarizeServer(draft: McpServerDraft): string {
  if (isStdioTransport(draft.transport)) {
    const command = draft.command ?? ''
    if (command.length === 0) return 'stdio · （缺 command）'
    const args = draft.args.length > 0 ? ` ${draft.args.join(' ')}` : ''
    return `stdio · ${command}${args}`
  }
  return `${draft.transport} · ${draft.url ?? '（缺 url）'}`
}
