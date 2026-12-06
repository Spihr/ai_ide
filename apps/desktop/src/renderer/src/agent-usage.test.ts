import { describe, expect, it } from 'vitest'

import { formatTokenUsage, parseRunUsage } from './agent-usage'

describe('运行 token 用量', () => {
  it('解析三项；total 缺失时用 in+out', () => {
    expect(parseRunUsage({ input_tokens: 10, output_tokens: 5 })).toEqual({
      inputTokens: 10,
      outputTokens: 5,
      totalTokens: 15
    })
    expect(parseRunUsage({ input_tokens: 10, output_tokens: 5, total_tokens: 99 })?.totalTokens).toBe(
      99
    )
  })

  it('null / 非对象 / 没有总数返回 null', () => {
    expect(parseRunUsage(null)).toBeNull()
    expect(parseRunUsage('15')).toBeNull()
    expect(parseRunUsage({ input_tokens: 10 })).toBeNull()
  })

  it('总数为 0 不显示，避免噪声', () => {
    expect(formatTokenUsage({ input_tokens: 0, output_tokens: 0 })).toBeNull()
    expect(formatTokenUsage({ input_tokens: 10, output_tokens: 5 })).toContain('15 tokens')
  })
})
