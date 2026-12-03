import { describe, expect, it } from 'vitest'

import type { GoalView } from '@ai-ide/shared-types'

import { nextGoalRun } from './goal-auto'

const GOAL: GoalView = {
  goal_id: 'g-1',
  title: '目标',
  objective: '做完',
  status: 'active',
  session_id: null,
  workspace_path: null,
  max_rounds: 2,
  rounds: 0,
  last_run_id: null,
  created_at_ms: 1,
  updated_at_ms: 1
}

const RUN = { runId: 'r-1', goalId: 'g-1', status: 'done' as const, outcome: 'completed' }

describe('goal 自动续跑判定', () => {
  it('成功、active、未到上限才续', () => {
    expect(nextGoalRun(RUN, [GOAL])?.goal_id).toBe('g-1')
  })

  it('失败/取消/未结束都不续', () => {
    expect(nextGoalRun({ ...RUN, outcome: 'failed' }, [GOAL])).toBeNull()
    expect(nextGoalRun({ ...RUN, outcome: 'cancelled' }, [GOAL])).toBeNull()
    expect(nextGoalRun({ ...RUN, status: 'running' }, [GOAL])).toBeNull()
  })

  it('暂停/完成/到上限/没关联都不续', () => {
    expect(nextGoalRun(RUN, [{ ...GOAL, status: 'paused' }])).toBeNull()
    expect(nextGoalRun(RUN, [{ ...GOAL, status: 'completed' }])).toBeNull()
    expect(nextGoalRun(RUN, [{ ...GOAL, rounds: 2 }])).toBeNull()
    expect(nextGoalRun({ ...RUN, goalId: undefined }, [GOAL])).toBeNull()
  })
})
