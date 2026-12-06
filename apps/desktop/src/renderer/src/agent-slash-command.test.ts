import { describe, expect, it } from 'vitest'

import type { SkillInfo } from '@ai-ide/shared-types'

import { parseSlashCommand, SLASH_HELP } from './agent-slash-command'

const SKILLS: SkillInfo[] = [
  { id: 'review', name: 'Review', description: '审查清单', source: 'workspace' }
]

describe('统一 slash 命令', () => {
  it('普通输入不是命令', () => {
    expect(parseSlashCommand('看 README', SKILLS).kind).toBe('none')
  })

  it('/help 返回帮助且不启动', () => {
    const parsed = parseSlashCommand('/help', SKILLS)
    expect(parsed.kind).toBe('help')
    expect(parsed.help).toBe(SLASH_HELP)
    expect(parsed.error).toBeNull()
  })

  it('/plan 与 /team 带预设，缺目标报用法', () => {
    expect(parseSlashCommand('/plan 拆任务', SKILLS)).toMatchObject({
      kind: 'plan',
      goal: '拆任务',
      profileId: 'plan'
    })
    expect(parseSlashCommand('/team 并行查', SKILLS)).toMatchObject({
      kind: 'team',
      goal: '并行查',
      profileId: 'lead'
    })
    expect(parseSlashCommand('/plan', SKILLS).error).toContain('用法')
  })

  it('/stop 无参数；带参数报错', () => {
    expect(parseSlashCommand('/stop', SKILLS).kind).toBe('stop')
    expect(parseSlashCommand('/stop now', SKILLS).error).toContain('不接受参数')
  })

  it('/skill 复用技能解析', () => {
    expect(parseSlashCommand('/skill review 看 README', SKILLS)).toMatchObject({
      kind: 'skill',
      skillId: 'review',
      goal: '看 README'
    })
    expect(parseSlashCommand('/skill nope 看', SKILLS).error).toContain('未知技能')
  })

  it('未知命令列出可用项', () => {
    const parsed = parseSlashCommand('/deploy x', SKILLS)
    expect(parsed.error).toContain('未知命令 /deploy')
    expect(parsed.error).toContain('/skill')
  })
})
