/**
 * 运行 token 用量展示（P4-04）。
 *
 * 内核把 usage 存成 JSON 对象 `{input_tokens, output_tokens, total_tokens}`，
 * 但历史行可能是 null / 缺字段 / 旧格式。这里集中解析，缺值就返回 null，
 * 不在 UI 里编 0。
 */

export interface RunTokenUsage {
  inputTokens: number
  outputTokens: number
  totalTokens: number
}

function count(value: unknown): number | null {
  return typeof value === 'number' && Number.isFinite(value) && value >= 0
    ? Math.floor(value)
    : null
}

export function parseRunUsage(usage: unknown): RunTokenUsage | null {
  if (usage === null || typeof usage !== 'object') return null
  const record = usage as Record<string, unknown>
  const input = count(record.input_tokens)
  const output = count(record.output_tokens)
  const total = count(record.total_tokens) ?? (input !== null && output !== null ? input + output : null)
  if (total === null) return null
  return {
    inputTokens: input ?? 0,
    outputTokens: output ?? 0,
    totalTokens: total
  }
}

export function formatTokenUsage(usage: unknown): string | null {
  const parsed = parseRunUsage(usage)
  if (parsed === null || parsed.totalTokens === 0) return null
  return `${parsed.totalTokens} tokens（in ${parsed.inputTokens} / out ${parsed.outputTokens}）`
}
