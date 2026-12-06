/**
 * 定时任务 API（P4-03）：列表 / 创建 / 启停 / 删除。
 */

import {
  Methods,
  type ScheduleCreateParams,
  type ScheduleDeleteResult,
  type ScheduleListResult,
  type ScheduleUpdateParams,
  type ScheduleView
} from '@ai-ide/shared-types'

function request<T>(method: string, params?: unknown): Promise<T> {
  return window.aiide.request(method, params) as Promise<T>
}

export const scheduleApi = {
  list: (): Promise<ScheduleListResult> =>
    request<ScheduleListResult>(Methods.schedule.list, { limit: 100 }),
  create: (params: ScheduleCreateParams): Promise<ScheduleView> =>
    request<ScheduleView>(Methods.schedule.create, params),
  update: (params: ScheduleUpdateParams): Promise<ScheduleView> =>
    request<ScheduleView>(Methods.schedule.update, params),
  remove: (scheduleId: string): Promise<ScheduleDeleteResult> =>
    request<ScheduleDeleteResult>(Methods.schedule.delete, { schedule_id: scheduleId })
}
