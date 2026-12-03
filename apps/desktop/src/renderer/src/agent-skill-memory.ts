/**
 * 技能选择的会话级记忆（P3 epic）。
 *
 * 只存在本机 `localStorage`：技能选择是外壳偏好，不是会话正文；内核的
 * `skill.list` 仍然是唯一真相，缓存里若出现已删除的技能 id，面板会回落到
 * 「不使用技能」。
 */

const PREFIX = 'aiide.agent.skill:'

export function skillMemoryKey(sessionId: string | null): string {
  return `${PREFIX}${sessionId ?? 'none'}`
}

export function loadSkillForSession(
  storage: Pick<Storage, 'getItem'>,
  sessionId: string | null
): string {
  return storage.getItem(skillMemoryKey(sessionId)) ?? ''
}

export function saveSkillForSession(
  storage: Pick<Storage, 'setItem' | 'removeItem'>,
  sessionId: string | null,
  skillId: string
): void {
  const key = skillMemoryKey(sessionId)
  if (skillId.trim().length === 0) {
    storage.removeItem(key)
    return
  }
  storage.setItem(key, skillId)
}
