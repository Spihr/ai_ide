/**
 * 目标面板状态（P4-01）：列表 / 创建 / 暂停恢复。
 *
 * 只做外壳侧缓存；真正的轮次推进与续跑在 core。失败统一落一条 hint，不抛给组件。
 */

import { useSyncExternalStore } from 'react'

import type { GoalView } from '@ai-ide/shared-types'

import { goalApi } from './goal-api'

export interface GoalState {
  goals: GoalView[]
  loading: boolean
  hint: string | null
}

let state: GoalState = { goals: [], loading: false, hint: null }
const listeners = new Set<() => void>()

function emit(): void {
  for (const listener of listeners) listener()
}

function setState(patch: Partial<GoalState>): void {
  state = { ...state, ...patch }
  emit()
}

export function useGoals(): GoalState {
  return useSyncExternalStore(
    (listener) => {
      listeners.add(listener)
      return () => listeners.delete(listener)
    },
    () => state
  )
}

export async function refreshGoals(): Promise<void> {
  setState({ loading: true })
  try {
    const result = await goalApi.list()
    setState({ goals: result.goals, loading: false, hint: null })
  } catch (error) {
    setState({ loading: false, hint: `读取目标失败：${String(error)}` })
  }
}

export async function createGoal(input: {
  title: string
  objective: string
  maxRounds: number
  maxSteps: number
  tokenBudget: number
  costBudgetMicros: number
}): Promise<boolean> {
  try {
    await goalApi.create({
      title: input.title,
      objective: input.objective,
      session_id: null,
      workspace_path: null,
      max_rounds: input.maxRounds,
      max_steps: input.maxSteps,
      token_budget: input.tokenBudget,
      cost_budget_micros: input.costBudgetMicros
    })
    await refreshGoals()
    return true
  } catch (error) {
    setState({ hint: `创建目标失败：${String(error)}` })
    return false
  }
}

export async function setGoalStatus(goalId: string, status: string): Promise<boolean> {
  try {
    await goalApi.update({
      goal_id: goalId,
      title: null,
      objective: null,
      status,
      max_rounds: null,
      max_steps: null,
      token_budget: null,
      cost_budget_micros: null
    })
    await refreshGoals()
    return true
  } catch (error) {
    setState({ hint: `更新目标失败：${String(error)}` })
    return false
  }
}
