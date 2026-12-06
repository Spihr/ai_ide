/**
 * 目标 API（P4-01）：外壳只做创建 / 列表 / 状态更新。
 */

import {
  Methods,
  type GitChangesetResult,
  type GoalCreateParams,
  type GoalListResult,
  type GoalUpdateParams,
  type GoalView
} from '@ai-ide/shared-types'

function request<T>(method: string, params?: unknown): Promise<T> {
  return window.aiide.request(method, params) as Promise<T>
}

export const goalApi = {
  list: (status?: string): Promise<GoalListResult> =>
    request<GoalListResult>(Methods.goal.list, {
      status: status ?? null,
      limit: 100
    }),
  create: (params: GoalCreateParams): Promise<GoalView> =>
    request<GoalView>(Methods.goal.create, params),
  update: (params: GoalUpdateParams): Promise<GoalView> =>
    request<GoalView>(Methods.goal.update, params),
  changeset: (goalId: string): Promise<GitChangesetResult> =>
    request<GitChangesetResult>(Methods.goal.changeset, { goal_id: goalId })
}
