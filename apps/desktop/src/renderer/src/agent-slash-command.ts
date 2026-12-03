/**
 * Agent 目标输入里的统一 slash 命令（P3 epic）。
 *
 * 目前支持 `/skill` / `/plan` / `/team` / `/stop` / `/help`。解析是纯函数：只决定
 * 「这次要执行什么」，不直接改 store；停止/启动由面板按 `kind` 分派。
 */

import type { SkillInfo } from '@ai-ide/shared-types'

import { parseSkillCommand } from './agent-skill-command'

export type SlashKind = 'none' | 'skill' | 'plan' | 'team' | 'stop' | 'help'

export interface ParsedSlashCommand {
  kind: SlashKind
  /** 剥掉命令后的目标；`stop` / `help` 为空。 */
  goal: string
  /** `/skill` 命中的技能 id。 */
  skillId: string | null
  /** 本次运行使用的预设；`/plan` → plan、`/team` → lead，其余 null。 */
  profileId: string | null
  error: string | null
  /** `/help` 的帮助正文；其它为 null。 */
  help: string | null
}

export const SLASH_HELP = [
  '可用命令：',
  '/skill <技能 id> <目标>  加载技能并启动',
  '/plan <目标>           以 plan 预设启动',
  '/team <目标>           以 lead 预设启动团队',
  '/stop                  停止所有运行中的 Agent',
  '/help                  显示这份帮助'
].join('\n')

const COMMANDS = ['skill', 'plan', 'team', 'stop', 'help'] as const

function onlyGoal(rest: string, name: string, command: string): ParsedSlashCommand {
  const goal = rest.trim()
  if (goal.length === 0) {
    return {
      kind: 'none',
      goal: '',
      skillId: null,
      profileId: null,
      error: `用法：/${command} <目标>`,
      help: null
    }
  }
  return {
    kind: name as SlashKind,
    goal,
    skillId: null,
    profileId: name === 'plan' ? 'plan' : 'lead',
    error: null,
    help: null
  }
}

export function parseSlashCommand(input: string, skills: SkillInfo[]): ParsedSlashCommand {
  const trimmed = input.trim()
  if (!trimmed.startsWith('/')) {
    return {
      kind: 'none',
      goal: input,
      skillId: null,
      profileId: null,
      error: null,
      help: null
    }
  }
  const space = trimmed.search(/\s/)
  const name = (space === -1 ? trimmed.slice(1) : trimmed.slice(1, space)).toLowerCase()
  const rest = space === -1 ? '' : trimmed.slice(space + 1)

  if (name === 'help') {
    return {
      kind: 'help',
      goal: '',
      skillId: null,
      profileId: null,
      error: null,
      help: SLASH_HELP
    }
  }
  if (name === 'stop') {
    if (rest.trim().length > 0) {
      return {
        kind: 'none',
        goal: '',
        skillId: null,
        profileId: null,
        error: '/stop 不接受参数',
        help: null
      }
    }
    return {
      kind: 'stop',
      goal: '',
      skillId: null,
      profileId: null,
      error: null,
      help: null
    }
  }
  if (name === 'plan' || name === 'team') {
    return onlyGoal(rest, name, name)
  }
  if (name === 'skill') {
    const parsed = parseSkillCommand(`/skill ${rest}`.trimEnd(), skills)
    return {
      kind: parsed.error === null ? 'skill' : 'none',
      goal: parsed.goal,
      skillId: parsed.skillId,
      profileId: null,
      error: parsed.error,
      help: null
    }
  }

  const known = COMMANDS.map((command) => `/${command}`).join('、')
  return {
    kind: 'none',
    goal: input,
    skillId: null,
    profileId: null,
    error: `未知命令 /${name}；可用：${known}`,
    help: null
  }
}
