/**
 * 目标 API（P4-01）：外壳只做只读列表；创建/更新走后续目标面板。
 */

import { Methods, type GoalListResult } from '@ai-ide/shared-types'

function request<T>(method: string, params?: unknown): Promise<T> {
  return window.aiide.request(method, params) as Promise<T>
}

export const goalApi = {
  list: (status?: string): Promise<GoalListResult> =>
    request<GoalListResult>(Methods.goal.list, {
      status: status ?? null,
      limit: 100
    })
}
