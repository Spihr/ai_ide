/**
 * P4-01 外壳侧自动续跑的判定（纯函数）。
 *
 * 只在「本次运行成功结束、带 goalId、目标仍 active 且未到 max_rounds」时返回
 * 下一次的 goal；其它情况（失败/取消/暂停/已完成/没关联）一律不续。
 */

import type { GoalView } from '@ai-ide/shared-types'

export interface FinishedRunForGoal {
  runId: string
  goalId?: string
  status: 'running' | 'done'
  outcome: string | null
}

export function nextGoalRun(
  run: FinishedRunForGoal,
  goals: GoalView[]
): GoalView | null {
  if (run.status !== 'done' || run.outcome !== 'completed' || run.goalId === undefined) {
    return null
  }
  const goal = goals.find((item) => item.goal_id === run.goalId)
  if (goal === undefined) return null
  if (goal.status !== 'active') return null
  if (goal.rounds >= goal.max_rounds) return null
  return goal
}
