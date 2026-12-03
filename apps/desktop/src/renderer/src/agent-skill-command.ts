/**
 * Agent 目标输入里的 `/skill` 文本命令（P3 epic）。
 *
 * 语法：`/skill <id> <目标>`。命令只影响本次启动的 `skill_id` 与目标文本，不去
 * 改全局状态；未知 id 直接报错并列出可用 id，避免把拼错的 id 静默发给内核。
 */

import type { SkillInfo } from '@ai-ide/shared-types'

export interface ParsedSkillCommand {
  /** 命令选中的技能 id；没写命令时为 `null`。 */
  skillId: string | null
  /** 去掉命令前缀后的目标。 */
  goal: string
  /** 解析失败时的人话提示；成功为 `null`。 */
  error: string | null
}

export function parseSkillCommand(input: string, skills: SkillInfo[]): ParsedSkillCommand {
  const trimmed = input.trim()
  if (!trimmed.startsWith('/skill')) {
    return { skillId: null, goal: input, error: null }
  }
  const rest = trimmed.slice('/skill'.length).trim()
  if (rest.length === 0) {
    return {
      skillId: null,
      goal: input,
      error: '用法：/skill <技能 id> <目标>，例如 /skill review 看 README'
    }
  }
  const space = rest.search(/\s/)
  const id = space === -1 ? rest : rest.slice(0, space)
  const goal = space === -1 ? '' : rest.slice(space + 1).trim()
  const known = skills.find((skill) => skill.id === id)
  if (known === undefined) {
    const available = skills.map((skill) => skill.id).join('、')
    return {
      skillId: null,
      goal: input,
      error:
        available.length === 0
          ? `没有可用技能，无法解析 /skill ${id}`
          : `未知技能 ${id}；可用：${available}`
    }
  }
  if (goal.length === 0) {
    return {
      skillId: known.id,
      goal: '',
      error: `已选技能 ${known.id}，但还要写目标：/skill ${known.id} <目标>`
    }
  }
  return { skillId: known.id, goal, error: null }
}
