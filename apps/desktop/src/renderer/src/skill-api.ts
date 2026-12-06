/**
 * 技能 API（P5-03）：列表与详情。
 */

import {
  Methods,
  type SkillDetail,
  type SkillListResult
} from '@ai-ide/shared-types'

function request<T>(method: string, params?: unknown): Promise<T> {
  return window.aiide.request(method, params) as Promise<T>
}

export const skillApi = {
  list: (): Promise<SkillListResult> => request<SkillListResult>(Methods.skill.list),
  get: (skillId: string): Promise<SkillDetail> =>
    request<SkillDetail>(Methods.skill.get, { skill_id: skillId })
}
