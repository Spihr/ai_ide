/**
 * 目标面板（P4-01）：创建长期目标、查看轮次、暂停/恢复/继续。
 *
 * 续跑本身由 core 负责；这里的「继续」只是手动踢一次 `agent.start`，用于目标
 * 暂停后恢复，或用户想立刻再跑一轮。
 */

import { useEffect, useState } from 'react'

import type { BackgroundStats, GitChangesetResult, ScheduleView } from '@ai-ide/shared-types'

import { useAi } from '../ai-store'
import { startRun, useAgent } from '../agent-store'
import { backgroundApi } from '../background-api'
import { createGoal, refreshGoals, setGoalStatus, useGoals } from '../goal-store'
import { goalApi } from '../goal-api'
import { scheduleApi } from '../schedule-api'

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
  const [costBudget, setCostBudget] = useState('0')
  const [stats, setStats] = useState<BackgroundStats | null>(null)
  const [schedules, setSchedules] = useState<ScheduleView[]>([])
  const [scheduleGoalId, setScheduleGoalId] = useState('')
  const [scheduleTitle, setScheduleTitle] = useState('定时跑')
  const [scheduleMinutes, setScheduleMinutes] = useState('5')
  const [scheduleHint, setScheduleHint] = useState<string | null>(null)
  const [goalChangeset, setGoalChangeset] = useState<GitChangesetResult | null>(null)

  const loadSchedules = (): void => {
    void scheduleApi
      .list()
      .then((result) => {
        setSchedules(result.schedules)
        setScheduleHint(null)
      })
      .catch((error) => setScheduleHint(`读取定时任务失败：${String(error)}`))
  }

  useEffect(() => {
    void refreshGoals()
    loadSchedules()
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
    loadSchedules()
  }, [agent.runs.length])

  const create = (): void => {
    const rounds = Number(maxRounds)
    const steps = Number(maxSteps)
    const tokens = Number(tokenBudget)
    const cost = Number(costBudget)
    void createGoal({
      title,
      objective,
      maxRounds: Number.isFinite(rounds) && rounds > 0 ? Math.floor(rounds) : 3,
      maxSteps: Number.isFinite(steps) && steps > 0 ? Math.floor(steps) : 0,
      tokenBudget: Number.isFinite(tokens) && tokens > 0 ? Math.floor(tokens) : 0,
      costBudgetMicros:
        Number.isFinite(cost) && cost > 0 ? Math.round(cost * 1_000_000) : 0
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

  const createSchedule = (): void => {
    const goalId = scheduleGoalId || goals.goals[0]?.goal_id
    if (goalId === undefined) {
      setScheduleHint('先创建一个目标，再挂定时任务。')
      return
    }
    const minutes = Number(scheduleMinutes)
    const interval = Number.isFinite(minutes) && minutes >= 1 ? Math.floor(minutes * 60) : 300
    void scheduleApi
      .create({ goal_id: goalId, title: scheduleTitle, interval_seconds: interval })
      .then(() => loadSchedules())
      .catch((error) => setScheduleHint(`创建定时任务失败：${String(error)}`))
  }

  const toggleSchedule = (schedule: ScheduleView): void => {
    void scheduleApi
      .update({
        schedule_id: schedule.schedule_id,
        title: null,
        interval_seconds: null,
        enabled: !schedule.enabled,
        next_run_at_ms: null
      })
      .then(() => loadSchedules())
      .catch((error) => setScheduleHint(`更新定时任务失败：${String(error)}`))
  }

  const removeSchedule = (scheduleId: string): void => {
    void scheduleApi
      .remove(scheduleId)
      .then(() => loadSchedules())
      .catch((error) => setScheduleHint(`删除定时任务失败：${String(error)}`))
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
        <input
          className="ai-input"
          data-testid="goal-cost-budget"
          value={costBudget}
          inputMode="decimal"
          placeholder="费用预算 $（0 不限）"
          onChange={(event) => setCostBudget(event.target.value)}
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
                {goal.tokens_used}/{goal.token_budget || '∞'} tokens · $
                {(goal.cost_used_micros / 1_000_000).toFixed(4)}/
                {goal.cost_budget_micros === 0
                  ? '∞'
                  : `$${(goal.cost_budget_micros / 1_000_000).toFixed(2)}`}
              </span>              <span className="ai-note">{goal.objective}</span>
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
                <button
                  className="ai-button ai-button--tiny"
                  type="button"
                  data-testid={`goal-changeset-${goal.goal_id}`}
                  onClick={() => {
                    void goalApi
                      .changeset(goal.goal_id)
                      .then(setGoalChangeset)
                      .catch((error: unknown) =>
                        setScheduleHint(`读取目标变更集失败：${String(error)}`)
                      )
                  }}
                >
                  变更集
                </button>
              </div>
            </li>
          ))}
        </ul>
      )}

      <div className="ai-row" data-testid="schedule-create">
        <select
          className="ai-input"
          data-testid="schedule-goal"
          value={scheduleGoalId}
          onChange={(event) => setScheduleGoalId(event.target.value)}
        >
          <option value="">自动选第一个目标</option>
          {goals.goals.map((goal) => (
            <option key={goal.goal_id} value={goal.goal_id}>
              {goal.title}
            </option>
          ))}
        </select>
        <input
          className="ai-input"
          data-testid="schedule-title"
          value={scheduleTitle}
          placeholder="定时任务名"
          onChange={(event) => setScheduleTitle(event.target.value)}
        />
        <input
          className="ai-input"
          data-testid="schedule-minutes"
          value={scheduleMinutes}
          inputMode="numeric"
          placeholder="间隔（分钟）"
          onChange={(event) => setScheduleMinutes(event.target.value)}
        />
        <button
          className="ai-button ai-button--tiny"
          type="button"
          data-testid="schedule-add"
          onClick={createSchedule}
        >
          添加定时
        </button>
      </div>
      {scheduleHint !== null ? (
        <div className="ai-result ai-result--bad" data-testid="schedule-hint">
          {scheduleHint}
        </div>
      ) : null}
      {schedules.length === 0 ? (
        <div className="ai-note">还没有定时任务。</div>
      ) : (
        <ul className="ai-list" data-testid="schedule-list">
          {schedules.map((schedule) => {
            const goal = goals.goals.find((item) => item.goal_id === schedule.goal_id)
            return (
              <li className="ai-list__item" key={schedule.schedule_id}>
                <span className="ai-list__meta">
                  {schedule.title} · {goal?.title ?? schedule.goal_id} ·{' '}
                  {schedule.enabled ? '启用' : '停用'} · 每 {schedule.interval_seconds / 60} 分钟
                </span>
                <span className="ai-note">
                  下次：{new Date(schedule.next_run_at_ms).toLocaleString()}
                </span>
                <div className="ai-row">
                  <button
                    className="ai-button ai-button--tiny"
                    type="button"
                    onClick={() => toggleSchedule(schedule)}
                  >
                    {schedule.enabled ? '停用' : '启用'}
                  </button>
                  <button
                    className="ai-button ai-button--tiny"
                    type="button"
                    onClick={() => removeSchedule(schedule.schedule_id)}
                  >
                    删除
                  </button>
                </div>
              </li>
            )
          })}
        </ul>
      )}

      {goalChangeset !== null ? (
        <div className="ai-result" data-testid="goal-changeset">
          <div className="ai-note">
            目标变更集：{goalChangeset.files.length} 文件 · +
            {goalChangeset.total_additions}/-{goalChangeset.total_deletions} ·{' '}
            {goalChangeset.branches.length} 分支
          </div>
          {goalChangeset.runs.map((run) => (
            <details key={run.branch} className="ai-note">
              <summary>
                {run.branch} · {run.files.length} 文件 · +{run.total_additions}/-
                {run.total_deletions}
              </summary>
              <ul className="ai-list">
                {run.files.map((file) => (
                  <li key={file.path}>
                    {file.path} · +{file.additions}/-{file.deletions}
                  </li>
                ))}
              </ul>
            </details>
          ))}
        </div>
      ) : null}
    </div>
  )
}
