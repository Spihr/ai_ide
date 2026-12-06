import { describe, expect, it } from 'vitest'

import type { SkillInfo } from '@ai-ide/shared-types'

import { parseSkillCommand } from './agent-skill-command'

const SKILLS: SkillInfo[] = [
  { id: 'review', name: 'Review', description: '审查清单', source: 'workspace' },
  {
    id: 'plugin__demo__review',
    name: 'Plugin Review',
    description: '插件审查',
    source: 'plugin',
    pluginId: 'demo'
  }
]

describe('/skill 文本命令', () => {
  it('普通目标原样返回，不误判', () => {
    expect(parseSkillCommand('  看 README  ', SKILLS)).toEqual({
      skillId: null,
      goal: '  看 README  ',
      error: null
    })
  })

  it('解析技能 id 并剥掉命令前缀', () => {
    expect(parseSkillCommand('/skill review 看 README', SKILLS)).toEqual({
      skillId: 'review',
      goal: '看 README',
      error: null
    })
    expect(parseSkillCommand('/skill plugin__demo__review 审一下', SKILLS).skillId).toBe(
      'plugin__demo__review'
    )
  })

  it('未知 id 报错并列出可用项', () => {
    const parsed = parseSkillCommand('/skill nope 看 README', SKILLS)
    expect(parsed.error).toContain('未知技能 nope')
    expect(parsed.error).toContain('review')
  })

  it('缺 id / 缺目标都给出用法', () => {
    expect(parseSkillCommand('/skill', SKILLS).error).toContain('用法')
    expect(parseSkillCommand('/skill review', SKILLS).error).toContain('还要写目标')
  })

  it('没有可用技能时不编 id', () => {
    expect(parseSkillCommand('/skill review 看', []).error).toContain('没有可用技能')
  })
})
