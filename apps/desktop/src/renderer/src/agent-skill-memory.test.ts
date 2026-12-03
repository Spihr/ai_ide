import { describe, expect, it } from 'vitest'

import { loadSkillForSession, saveSkillForSession, skillMemoryKey } from './agent-skill-memory'

function fakeStorage(): Pick<Storage, 'getItem' | 'setItem' | 'removeItem'> {
  const values = new Map<string, string>()
  return {
    getItem: (key) => values.get(key) ?? null,
    setItem: (key, value) => void values.set(key, value),
    removeItem: (key) => void values.delete(key)
  }
}

describe('会话级技能记忆', () => {
  it('按会话 id 分别存，互不串台', () => {
    const storage = fakeStorage()
    saveSkillForSession(storage, 's-1', 'review')
    saveSkillForSession(storage, 's-2', 'plugin__demo__review')
    expect(loadSkillForSession(storage, 's-1')).toBe('review')
    expect(loadSkillForSession(storage, 's-2')).toBe('plugin__demo__review')
    expect(skillMemoryKey('s-1')).not.toBe(skillMemoryKey('s-2'))
  })

  it('清空选择会删除键，没有会话时用 none 档', () => {
    const storage = fakeStorage()
    saveSkillForSession(storage, null, 'review')
    expect(loadSkillForSession(storage, null)).toBe('review')
    saveSkillForSession(storage, null, '   ')
    expect(loadSkillForSession(storage, null)).toBe('')
  })

  it('没有记录时返回空串，不编占位值', () => {
    expect(loadSkillForSession(fakeStorage(), 'missing')).toBe('')
  })
})
