/**
 * P1-07：只读团队视图。
 *
 * 数据只来自 `agent.list`（刷新）与 `agent.*` 事件（实时），不额外拉取工具明细；
 * 因此这里刻意**没有**停止 / 重跑 / 改配置的按钮——操作留到 P2-08，先把「谁在跑、
 * 跑到哪、卡在哪」看明白。
 */

import { useMemo, useState } from 'react'

import { useAi } from '../ai-store'
import { refreshRuns, startRun, stopRun, useAgent, type AgentRun } from '../agent-store'

const STATUS_TEXT: Record<AgentRun['status'], string> = {
  running: '运行中',
  done: '已结束'
}

function shortGoal(goal: string): string {
  const text = goal.trim().replace(/\s+/g, ' ')
  return text.length > 72 ? `${text.slice(0, 72)}…` : text || '（无目标）'
}

function RunRow({
  run,
  depth,
  selected,
  approvals,
  onSelect
}: {
  run: AgentRun
  depth: number
  selected: boolean
  approvals: number
  onSelect: () => void
}): React.JSX.Element {
  return (
    <button
      type="button"
      className={`team-row${selected ? ' team-row--selected' : ''}`}
      style={{ paddingLeft: `${10 + depth * 18}px` }}
      data-testid="team-row"
      onClick={onSelect}
    >
      <span className={`team-row__dot team-row__dot--${run.status}`} />
      <span className="team-row__agent">{run.agentId}</span>
      <span className="team-row__goal">{shortGoal(run.goal)}</span>
      <span className="team-row__meta">
        {STATUS_TEXT[run.status]} · {run.steps} 步
        {approvals > 0 ? ` · 待裁决 ${approvals}` : ''}
      </span>
    </button>
  )
}

export function AgentTeamPanel(): React.JSX.Element {
  const agent = useAgent()
  const ai = useAi()
  const [selectedId, setSelectedId] = useState<string | null>(null)
  const [refreshing, setRefreshing] = useState(false)

  const childrenOf = useMemo(() => {
    const map = new Map<string, AgentRun[]>()
    for (const run of agent.runs) {
      const parent = run.parentRunId ?? null
      if (parent === null) continue
      const list = map.get(parent) ?? []
      list.push(run)
      map.set(parent, list)
    }
    return map
  }, [agent.runs])

  const roots = agent.runs.filter((run) => (run.parentRunId ?? null) === null)
  const selected = agent.runs.find((run) => run.runId === selectedId) ?? roots[0] ?? null

  const refresh = async (): Promise<void> => {
    setRefreshing(true)
    await refreshRuns()
    setRefreshing(false)
  }

  const renderTree = (run: AgentRun, depth: number): React.JSX.Element[] => {
    const rows = [
      <RunRow
        key={run.runId}
        run={run}
        depth={depth}
        selected={selected?.runId === run.runId}
        approvals={agent.approvals.filter((item) => item.runId === run.runId).length}
        onSelect={() => setSelectedId(run.runId)}
      />
    ]
    for (const child of childrenOf.get(run.runId) ?? []) {
      rows.push(...renderTree(child, depth + 1))
    }
    return rows
  }

  return (
    <section className="team-panel" data-testid="agent-team-panel">
      <div className="team-panel__head">
        <h4 className="ai-section__subtitle">团队</h4>
        <button
          className="ai-button ai-button--tiny"
          type="button"
          data-testid="team-refresh"
          disabled={refreshing}
          onClick={() => void refresh()}
        >
          {refreshing ? '刷新中…' : '刷新'}
        </button>
      </div>

      {agent.runs.length === 0 ? (
        <div className="ai-note">还没有运行。Lead 派出子 Agent 后，这里会出现运行树。</div>
      ) : (
        <div className="team-panel__tree">{roots.flatMap((run) => renderTree(run, 0))}</div>
      )}

      {selected ? (
        <div className="team-detail" data-testid="team-detail">
          <div className="team-detail__title">
            {selected.agentId}
            <span className="team-detail__status">{STATUS_TEXT[selected.status]}</span>
          </div>
          <div className="team-detail__goal">{selected.goal}</div>
          <div className="team-detail__meta">
            预设 {selected.profileId} · {selected.steps} 步
            {selected.phase ? ` · ${selected.phase}` : ''}
            {selected.parentRunId ? ` · 父 ${selected.parentRunId.slice(0, 8)}` : ' · 根运行'}
          </div>
          {selected.tools.length > 0 ? (
            <ul className="team-detail__tools">
              {selected.tools.map((tool) => (
                <li key={tool.callId}>
                  {tool.tool} ·{' '}
                  {tool.status === 'ok' ? '成功' : tool.status === 'error' ? '失败' : '执行中'}
                  {tool.durationMs !== null ? ` · ${tool.durationMs}ms` : ''}
                  {tool.summary ? ` — ${tool.summary.slice(0, 80)}` : ''}
                </li>
              ))}
            </ul>
          ) : null}
          {selected.plan && selected.plan.length > 0 ? (
            <ul className="team-detail__tools" data-testid="team-plan">
              {selected.plan.map((task) => (
                <li key={task.id}>
                  {task.status === 'done' ? '✓' : task.status === 'in_progress' ? '▶' : '·'}{' '}
                  {task.title}
                  {task.owner ? `（${task.owner}）` : ''}
                </li>
              ))}
            </ul>
          ) : null}
          {selected.artifacts && selected.artifacts.length > 0 ? (
            <ul className="team-detail__tools" data-testid="team-artifacts">
              {selected.artifacts.map((artifact) => (
                <li key={artifact.id}>
                  {artifact.kind} · {artifact.title}
                  {artifact.path ? ` · ${artifact.path}` : ''}
                </li>
              ))}
            </ul>
          ) : null}
          <div className="team-detail__actions">
            {selected.status === 'running' ? (
              <button
                className="ai-button ai-button--tiny"
                type="button"
                data-testid="team-stop"
                disabled={selected.stopping}
                onClick={() => void stopRun(selected.runId)}
              >
                {selected.stopping ? '停止中…' : '停止'}
              </button>
            ) : (
              <button
                className="ai-button ai-button--tiny"
                type="button"
                data-testid="team-rerun"
                onClick={() => {
                  void startRun({
                    goal: selected.goal,
                    modelRef: ai.selectedModel,
                    chips: [],
                    profileId: selected.profileId
                  })
                }}
              >
                重跑
              </button>
            )}
          </div>
          {selected.summary ? <div className="team-detail__summary">{selected.summary}</div> : null}
        </div>
      ) : null}
    </section>
  )
}
