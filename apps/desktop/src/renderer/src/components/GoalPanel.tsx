/**
 * 目标面板（P4-01）：创建长期目标、查看轮次、暂停/恢复/继续。
 *
 * 续跑本身由 core 负责；这里的「继续」只是手动踢一次 `agent.start`，用于目标
 * 暂停后恢复，或用户想立刻再跑一轮。
 */

import { useEffect, useState } from 'react'

import type { BackgroundStats } from '@ai-ide/shared-types'

import { useAi } from '../ai-store'
import { startRun, useAgent } from '../agent-store'
import { backgroundApi } from '../background-api'
import { createGoal, refreshGoals, setGoalStatus, useGoals } from '../goal-store'

const STATUS_TEXT: Record<string, string> = {
  active: '进行中',
  paused: '已暂停',
  completed: '已完成',
  blocked: '受阻'
}

export function GoalPanel(): React.JSX.Element {
  const goals = useGoals()
  const ai = useAi()
  const agent = useAgent()
  const [title, setTitle] = useState('')
  const [objective, setObjective] = useState('')
  const [maxRounds, setMaxRounds] = useState('3')
  const [maxSteps, setMaxSteps] = useState('0')
  const [tokenBudget, setTokenBudget] = useState('0')
  const [stats, setStats] = useState<BackgroundStats | null>(null)

  useEffect(() => {
    void refreshGoals()
  }, [])

  useEffect(() => {
    const load = (): void => {
      void backgroundApi
        .stats()
        .then(setStats)
        .catch(() => setStats(null))
    }
    load()
    const timer = setInterval(load, 3000)
    return () => clearInterval(timer)
  }, [])

  useEffect(() => {
    // 运行结束后轮次可能变化：顺带刷新一次；失败不影响运行。
    void refreshGoals()
  }, [agent.runs.length])

  const create = (): void => {
    const rounds = Number(maxRounds)
    const steps = Number(maxSteps)
    const tokens = Number(tokenBudget)
    void createGoal({
      title,
      objective,
      maxRounds: Number.isFinite(rounds) && rounds > 0 ? Math.floor(rounds) : 3,
      maxSteps: Number.isFinite(steps) && steps > 0 ? Math.floor(steps) : 0,
      tokenBudget: Number.isFinite(tokens) && tokens > 0 ? Math.floor(tokens) : 0
    }).then((ok) => {
      if (ok) {
        setTitle('')
        setObjective('')
      }
    })
  }

  const continueGoal = (goalId: string, goalObjective: string): void => {
    if (ai.selectedModel === null) return
    void startRun({
      goal: goalObjective,
      modelRef: ai.selectedModel,
      chips: [],
      profileId: 'lead',
      goalId
    }).then(() => refreshGoals())
  }

  return (
    <div className="agent-run" data-testid="goal-panel">
      <div className="agent-run__head">
        <span className="agent-run__goal">长期目标</span>
        <span className="ai-note">{goals.loading ? '刷新中…' : `${goals.goals.length} 个`}</span>
        <span className="ai-note" data-testid="background-stats">
          {stats === null ? '后台：—' : `后台：排队 ${stats.queued} / 运行 ${stats.running}`}
        </span>
      </div>
      <div className="ai-row">
        <input
          className="ai-input"
          data-testid="goal-title"
          value={title}
          placeholder="标题"
          onChange={(event) => setTitle(event.target.value)}
        />
        <input
          className="ai-input"
          data-testid="goal-objective"
          value={objective}
          placeholder="目标正文（每轮续跑都用它）"
          onChange={(event) => setObjective(event.target.value)}
        />
        <input
          className="ai-input"
          data-testid="goal-max-rounds"
          value={maxRounds}
          inputMode="numeric"
          placeholder="轮次上限"
          onChange={(event) => setMaxRounds(event.target.value)}
        />
        <input
          className="ai-input"
          data-testid="goal-max-steps"
          value={maxSteps}
          inputMode="numeric"
          placeholder="总步数预算（0 不限）"
          onChange={(event) => setMaxSteps(event.target.value)}
        />
        <input
          className="ai-input"
          data-testid="goal-token-budget"
          value={tokenBudget}
          inputMode="numeric"
          placeholder="token 预算（0 不限）"
          onChange={(event) => setTokenBudget(event.target.value)}
        />
        <button
          className="ai-button ai-button--primary"
          type="button"
          data-testid="goal-create"
          disabled={title.trim().length === 0 || objective.trim().length === 0}
          onClick={create}
        >
          创建
        </button>
      </div>
      {goals.hint !== null ? (
        <div className="ai-result ai-result--bad" data-testid="goal-hint">
          {goals.hint}
        </div>
      ) : null}
      {goals.goals.length === 0 ? (
        <div className="ai-note">还没有目标。创建后可以按轮次自动续跑。</div>
      ) : (
        <ul className="ai-list" data-testid="goal-list">
          {goals.goals.map((goal) => (
            <li className="ai-list__item" key={goal.goal_id} data-goal-id={goal.goal_id}>
              <span className="ai-list__meta">
                {goal.title} · {STATUS_TEXT[goal.status] ?? goal.status} · {goal.rounds}/
                {goal.max_rounds} 轮 · {goal.steps_used}/{goal.max_steps || '∞'} 步 ·{' '}
                {goal.tokens_used}/{goal.token_budget || '∞'} tokens
              </span>
              <span className="ai-note">{goal.objective}</span>
              <div className="ai-row">
                {goal.status === 'active' ? (
                  <button
                    className="ai-button ai-button--tiny"
                    type="button"
                    data-testid={`goal-pause-${goal.goal_id}`}
                    onClick={() => void setGoalStatus(goal.goal_id, 'paused')}
                  >
                    暂停
                  </button>
                ) : null}
                {goal.status === 'paused' ? (
                  <button
                    className="ai-button ai-button--tiny"
                    type="button"
                    data-testid={`goal-resume-${goal.goal_id}`}
                    onClick={() => void setGoalStatus(goal.goal_id, 'active')}
                  >
                    恢复
                  </button>
                ) : null}
                {goal.status === 'active' && goal.rounds < goal.max_rounds ? (
                  <button
                    className="ai-button ai-button--tiny ai-button--primary"
                    type="button"
                    data-testid={`goal-continue-${goal.goal_id}`}
                    disabled={ai.selectedModel === null}
                    onClick={() => continueGoal(goal.goal_id, goal.objective)}
                  >
                    继续
                  </button>
                ) : null}
              </div>
            </li>
          ))}
        </ul>
      )}
    </div>
  )
}
