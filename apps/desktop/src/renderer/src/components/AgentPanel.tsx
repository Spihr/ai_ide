/**
 * Agent 面板（M4 外壳侧）：发起运行 + 权限询问的裁决入口。
 *
 * 这一块是**审批 UI 的闭环点**：内核在需要用户点头时发
 * `agent.approval_required`，卡片必须带着「它打算干什么」的全部信息（工具名、
 * 参数原文、风险等级、为什么要问）出现在这里，用户按下裁决后经
 * `agent.decide` 回去，运行才继续。
 *
 * 引用复用对话面板已经挑好的 chip（输入框下方那一排）：同一个工作区里
 * 「我要它看这几个文件」这件事只该挑一次，不该在两个面板里各挑一遍。
 * 权限覆盖（`permissions_override`）在这里**没有入口**——策略由内核的闸门决定，
 * 外壳不提供绕过闸门的开关。
 */

import { useCallback, useEffect, useState } from 'react'

import type {
  AgentMode,
  AgentRunStatus,
  GitChangesetResult,
  SkillDetail,
  SkillInfo
} from '@ai-ide/shared-types'

import { useAi } from '../ai-store'
import { loadSkillForSession, saveSkillForSession } from '../agent-skill-memory'
import { parseSlashCommand } from '../agent-slash-command'
import { agentApi } from '../agent-api'
import { formatTokenUsage } from '../agent-usage'
import { changesetToCsv, changesetToMarkdown } from '../changeset-export'
import { restoreCheckpoint } from '../checkpoint-store'
import { gitApi } from '../git-api'
import { MarkdownView } from '../markdown'
import { runApprovals, startRun, stopRun, useAgent } from '../agent-store'
import { skillApi } from '../skill-api'
import { useSessions } from '../session-store'
import { AgentTeamPanel } from './AgentTeamPanel'
import { GoalPanel } from './GoalPanel'

const OUTCOME_TEXT: Record<AgentRunStatus, string> = {
  completed: '已完成',
  failed: '失败',
  cancelled: '已取消',
  running: '运行中',
  interrupted: '已中断'
}

const PHASE_TEXT: Record<string, string> = {
  thinking: '思考中',
  tool: '执行工具',
  final: '收尾中'
}

const TOOL_STATUS_TEXT: Record<string, string> = {
  running: '执行中',
  ok: '成功',
  error: '失败'
}

function downloadText(filename: string, text: string, mime: string): void {
  const blob = new Blob([text], { type: mime })
  const url = URL.createObjectURL(blob)
  const anchor = document.createElement('a')
  anchor.href = url
  anchor.download = filename
  anchor.click()
  URL.revokeObjectURL(url)
}

export function AgentPanel(): React.JSX.Element {
  const agent = useAgent()
  const ai = useAi()
  const sessions = useSessions()
  const [goal, setGoal] = useState('')
  const [mode, setMode] = useState<AgentMode>('agent')
  const [maxSteps, setMaxSteps] = useState('')
  const [skills, setSkills] = useState<SkillInfo[]>([])
  const [skillId, setSkillId] = useState('')
  const [worktree, setWorktree] = useState(false)
  const [mergeHint, setMergeHint] = useState<string | null>(null)
  const [mergeConflicts, setMergeConflicts] = useState<string[]>([])
  const [worktreeDiff, setWorktreeDiff] = useState<string | null>(null)
  const [documentContent, setDocumentContent] = useState<string | null>(null)
  const [documentTitle, setDocumentTitle] = useState('文档')
  const [changeset, setChangeset] = useState<GitChangesetResult | null>(null)
  const [skillDetail, setSkillDetail] = useState<SkillDetail | null>(null)
  const [commandError, setCommandError] = useState<string | null>(null)
  const [commandNotice, setCommandNotice] = useState<string | null>(null)

  const loadSkills = useCallback(() => {
    void agentApi
      .listSkills()
      .then((result) => setSkills(result.skills))
      .catch(() => setSkills([]))
  }, [])

  useEffect(() => {
    loadSkills()
  }, [loadSkills])

  useEffect(() => {
    // 插件安装/卸载/状态变化都可能改技能目录：内核广播时顺手重拉。
    // 旧版 preload 没有这个订阅入口时退化为手动「刷新」按钮。
    const subscribe = window.aiide?.onPluginStateChanged
    if (subscribe === undefined) return
    return subscribe(() => loadSkills())
  }, [loadSkills])

  useEffect(() => {
    // 切换会话时恢复该会话上次选的技能；这是与外部存储同步，不是派生状态。
    // eslint-disable-next-line react-hooks/set-state-in-effect
    setSkillId(loadSkillForSession(window.localStorage, sessions.currentId))
  }, [sessions.currentId])

  const currentSkillId =
    skillId.length > 0 &&
    (skills.length === 0 || skills.some((skill) => skill.id === skillId))
      ? skillId
      : ''

  const start = (): void => {
    const command = parseSlashCommand(goal, skills)
    if (command.help !== null) {
      setCommandError(null)
      setCommandNotice(command.help)
      return
    }
    if (command.error !== null) {
      setCommandNotice(null)
      setCommandError(command.error)
      return
    }
    setCommandError(null)
    setCommandNotice(null)
    if (command.kind === 'stop') {
      const active = agent.runs.filter((run) => run.status === 'running')
      for (const run of active) void stopRun(run.runId)
      setGoal('')
      setCommandNotice(
        active.length === 0 ? '当前没有运行中的 Agent。' : `已请求停止 ${active.length} 个运行。`
      )
      return
    }
    const skillForRun = command.skillId ?? currentSkillId
    const parsed = Number(maxSteps.trim())
    // 空 / 非法 / 非正数一律当「不设上限」交给内核默认值，不在这里编一个数字出来。
    const limit =
      maxSteps.trim() === '' || !Number.isFinite(parsed) || parsed <= 0 ? null : Math.floor(parsed)
    void startRun({
      goal: command.goal,
      modelRef: ai.selectedModel,
      chips: ai.chips,
      mode,
      maxSteps: limit,
      profileId: command.profileId,
      skillId: skillForRun || null,
      worktree
    }).then((ok) => {
      // 只在这一条真的发出去了之后才清空目标：失败时把用户写的东西留着，
      // 否则他要凭记忆重打一遍。
      if (ok) {
        setGoal('')
        if (command.skillId !== null) {
          setSkillId(command.skillId)
          saveSkillForSession(window.localStorage, sessions.currentId, command.skillId)
        }
      }
    })
  }

  const worktreeBranches = Array.from(
    new Set(
      agent.runs.flatMap((run) =>
        (run.artifacts ?? [])
          .filter((artifact) => artifact.kind === 'worktree')
          .map((artifact) => artifact.id)
      )
    )
  )

  return (
    <div className="ai-section" data-testid="agent-panel">
      <h3 className="ai-section__title">Agent 运行</h3>

      <AgentTeamPanel />
      <GoalPanel />

      <textarea
        className="ai-input ai-textarea"
        data-testid="agent-goal"
        value={goal}
        placeholder="这次要完成什么？支持 /skill、/plan、/team、/stop、/help"
        onChange={(event) => setGoal(event.target.value)}
      />

      <div className="ai-row">
        <select
          className="ai-input"
          data-testid="agent-mode"
          value={mode}
          onChange={(event) => setMode(event.target.value as AgentMode)}
        >
          <option value="agent">agent（可调工具）</option>
          <option value="chat">chat（只对话）</option>
          <option value="inline">inline（编辑器内联）</option>
        </select>
        <input
          className="ai-input ai-input--narrow"
          data-testid="agent-max-steps"
          value={maxSteps}
          inputMode="numeric"
          placeholder="步数上限"
          title="留空用内核默认上限"
          onChange={(event) => setMaxSteps(event.target.value)}
        />
        <select
          className="ai-input"
          data-testid="agent-skill"
          value={currentSkillId}
          disabled={skills.length === 0}
          title="首轮注入一个技能正文（工作区或插件贡献）"
          onChange={(event) => {
            const next = event.target.value
            setSkillId(next)
            saveSkillForSession(window.localStorage, sessions.currentId, next)
          }}
        >
          <option value="">不使用技能</option>
          {skills.map((skill) => (
            <option key={skill.id} value={skill.id}>
              {skill.name}
              {skill.source === 'plugin' ? '（插件）' : ''}
            </option>
          ))}
        </select>
        <button
          className="ai-button ai-button--tiny"
          type="button"
          data-testid="agent-skill-refresh"
          title="重新读取工作区与插件贡献的技能（安装/卸载插件后点这里）"
          onClick={loadSkills}
        >
          刷新
        </button>
        <button
          className="ai-button ai-button--tiny"
          type="button"
          data-testid="agent-skill-detail"
          disabled={skillId === ''}
          onClick={() => {
            if (skillId === '') return
            void skillApi
              .get(skillId)
              .then(setSkillDetail)
              .catch((error: unknown) => setMergeHint(`读取技能详情失败：${String(error)}`))
          }}
        >
          技能详情
        </button>
        <label className="ai-note" title="在独立 git worktree 中运行，结束后提交到 aiide/run-* 分支">
          <input
            type="checkbox"
            data-testid="agent-worktree"
            checked={worktree}
            onChange={(event) => setWorktree(event.target.checked)}
          />{' '}
          隔离运行
        </label>
        <button
          className="ai-button ai-button--primary"
          type="button"
          data-testid="agent-start"
          disabled={ai.selectedModel === null || goal.trim().length === 0}
          onClick={start}
        >
          启动
        </button>
      </div>

      <div className="ai-note" data-testid="agent-refs-note">
        {ai.selectedModel === null ? '先在上方对话区选一个模型。' : `模型：${ai.selectedModel.model_id}`}
        {ai.chips.length > 0 ? ` · 携带 ${ai.chips.length} 条引用（取自对话区的引用列表）` : ''}
      </div>

      {commandNotice !== null ? (
        <div className="ai-note" data-testid="agent-command-notice" style={{ whiteSpace: 'pre-wrap' }}>
          {commandNotice}
        </div>
      ) : null}

      {commandError !== null ? (
        <div className="ai-result ai-result--bad" data-testid="agent-command-error">
          {commandError}
        </div>
      ) : null}

      {mergeConflicts.length > 0 ? (
        <div className="ai-result ai-result--bad" data-testid="agent-merge-conflicts">
          <div>合并冲突（解决后再提交，或放弃合并）：</div>
          <ul className="ai-list">
            {mergeConflicts.map((file) => (
              <li key={file}>{file}</li>
            ))}
          </ul>
          <button
            className="ai-button ai-button--tiny"
            type="button"
            data-testid="agent-merge-abort"
            onClick={() => {
              void gitApi
                .abortMerge(null)
                .then(() => {
                  setMergeConflicts([])
                  setMergeHint('已放弃合并')
                })
                .catch((error: unknown) => setMergeHint(`放弃合并失败：${String(error)}`))
            }}
          >
            放弃合并
          </button>
        </div>
      ) : null}

      {skillDetail !== null ? (
        <section className="ai-document" data-testid="agent-skill-detail-panel">
          <div className="ai-row">
            <strong>{skillDetail.name}</strong>
            <span className="ai-note">
              {skillDetail.source === 'plugin'
                ? `插件 ${skillDetail.plugin_id ?? ''}`
                : '工作区技能'}
            </span>
            <button
              className="ai-button ai-button--tiny"
              type="button"
              data-testid="agent-skill-detail-close"
              onClick={() => setSkillDetail(null)}
            >
              关闭
            </button>
          </div>
          <div className="ai-note">{skillDetail.description}</div>
          <MarkdownView source={skillDetail.body} />
        </section>
      ) : null}

      {documentContent !== null ? (
        <section className="ai-document" data-testid="agent-document-detail">
          <div className="ai-row">
            <strong>{documentTitle}</strong>
            <button
              className="ai-button ai-button--tiny"
              type="button"
              data-testid="agent-document-close"
              onClick={() => setDocumentContent(null)}
            >
              关闭
            </button>
          </div>
          <MarkdownView source={documentContent} />
        </section>
      ) : null}

      {worktreeDiff !== null ? (
        <pre className="ai-note" data-testid="agent-worktree-diff" style={{ whiteSpace: 'pre-wrap' }}>
          {worktreeDiff}
        </pre>
      ) : null}

      {mergeHint !== null ? (
        <div className="ai-note" data-testid="agent-merge-hint">
          {mergeHint}
        </div>
      ) : null}

      {worktreeBranches.length > 0 ? (
        <div className="ai-row">
          <button
            className="ai-button ai-button--tiny"
            type="button"
            data-testid="agent-changeset"
            onClick={() => {
              void gitApi
                .changeset({ workspaceId: null, branches: worktreeBranches })
                .then(setChangeset)
                .catch((error: unknown) => setMergeHint(`读取变更集失败：${String(error)}`))
            }}
          >
            跨 run 变更集
          </button>
          {changeset !== null ? (
            <span className="ai-note" data-testid="agent-changeset-total">
              {changeset.files.length} 文件 · +{changeset.total_additions}/-
              {changeset.total_deletions}
            </span>
          ) : null}
          {changeset !== null ? (
            <>
              <button
                className="ai-button ai-button--tiny"
                type="button"
                data-testid="agent-changeset-md"
                onClick={() =>
                  downloadText(
                    'changeset.md',
                    changesetToMarkdown(changeset),
                    'text/markdown;charset=utf-8'
                  )
                }
              >
                导出 MD
              </button>
              <button
                className="ai-button ai-button--tiny"
                type="button"
                data-testid="agent-changeset-csv"
                onClick={() =>
                  downloadText(
                    'changeset.csv',
                    changesetToCsv(changeset),
                    'text/csv;charset=utf-8'
                  )
                }
              >
                导出 CSV
              </button>
            </>
          ) : null}
        </div>
      ) : null}
      {changeset !== null && changeset.files.length > 0 ? (
        <table className="ai-note" data-testid="agent-changeset-files">
          <thead>
            <tr>
              <th>文件</th>
              <th>+</th>
              <th>-</th>
              <th>分支</th>
            </tr>
          </thead>
          <tbody>
            {changeset.files.map((file) => (
              <tr key={file.path}>
                <td>{file.path}</td>
                <td>{file.additions}</td>
                <td>{file.deletions}</td>
                <td>{file.branches.length}</td>
              </tr>
            ))}
          </tbody>
        </table>
      ) : null}

      {changeset !== null
        ? changeset.runs.map((run) => (
            <details key={run.branch} className="ai-note" data-testid="agent-changeset-run">
              <summary>
                {run.branch} · {run.files.length} 文件 · +{run.total_additions}/-
                {run.total_deletions}
              </summary>
              <ul className="ai-list">
                {run.files.map((file) => (
                  <li key={file.path}>
                    <button
                      className="ai-button ai-button--tiny"
                      type="button"
                      data-testid="agent-changeset-file"
                      onClick={() => {
                        void gitApi
                          .diffBranch({
                            workspaceId: null,
                            branch: run.branch,
                            path: file.path
                          })
                          .then((result) => {
                            setWorktreeDiff(
                              result.diff.length === 0 ? '（该文件没有差异）' : result.diff
                            )
                          })
                          .catch((error: unknown) =>
                            setMergeHint(`读取文件 diff 失败：${String(error)}`)
                          )
                      }}
                    >
                      {file.path}
                    </button>{' '}
                    +{file.additions}/-{file.deletions}
                  </li>
                ))}
              </ul>
            </details>
          ))
        : null}

      {agent.hint !== null ? (
        <div className="ai-result ai-result--bad" data-testid="agent-hint">
          {agent.hint}
        </div>
      ) : null}

      {agent.runs.length === 0 ? (
        <div className="ai-note">还没有运行。写下目标并按下「启动」。</div>
      ) : (
        agent.runs.map((run) => (
          <div className="agent-run" key={run.runId} data-testid="agent-run">
            <div className="agent-run__head">
              <span className="agent-run__goal" title={run.goal}>
                {run.goal}
              </span>
              {formatTokenUsage(run.usage) !== null ? (
                <span className="ai-note" data-testid="agent-run-tokens">
                  {formatTokenUsage(run.usage)}
                </span>
              ) : null}
              {run.artifacts?.map((artifact) => (
                <span
                  className="ai-note"
                  key={`${artifact.kind}:${artifact.id}`}
                  data-testid="agent-run-artifact"
                  data-kind={artifact.kind}
                >
                  {artifact.title}
                  {artifact.kind === 'checkpoint' ? (
                    <button
                      className="ai-button ai-button--tiny"
                      type="button"
                      data-testid="agent-restore-checkpoint"
                      onClick={() => {
                        if (!window.confirm(`恢复检查点 ${artifact.id}？当前工作区改动会被覆盖。`)) {
                          return
                        }
                        void restoreCheckpoint(artifact.id).then((ok) => {
                          setMergeHint(ok ? `已恢复检查点 ${artifact.id}` : '恢复检查点失败')
                        })
                      }}
                    >
                      恢复
                    </button>
                  ) : null}
                  {artifact.kind === 'document' ? (
                    <button
                      className="ai-button ai-button--tiny"
                      type="button"
                      data-testid="agent-view-document"
                      onClick={() => {
                        setDocumentTitle(artifact.title)
                        setDocumentContent(artifact.content ?? '（无正文）')
                      }}
                    >
                      查看文档
                    </button>
                  ) : null}
                  {artifact.kind === 'worktree' ? (
                    <>
                      <button
                        className="ai-button ai-button--tiny"
                        type="button"
                        data-testid="agent-diff-worktree"
                        onClick={() => {
                          void gitApi
                            .diffBranch({ workspaceId: null, branch: artifact.id })
                            .then((result) => {
                              setWorktreeDiff(
                                result.diff.length === 0 ? '（分支没有差异）' : result.diff
                              )
                            })
                            .catch((error: unknown) => setMergeHint(`读取 diff 失败：${String(error)}`))
                        }}
                      >
                        查看 diff
                      </button>
                      <button
                      className="ai-button ai-button--tiny"
                      type="button"
                      data-testid="agent-merge-worktree"
                      onClick={() => {
                        void gitApi
                          .mergeBranch({
                            workspaceId: null,
                            branch: artifact.id,
                            message: `merge ${artifact.id}`
                          })
                          .then((result) => {
                            setMergeConflicts(result.conflicts)
                            setMergeHint(
                              result.merged
                                ? result.cleaned
                                  ? `已合并并清理 ${artifact.id}`
                                  : `已合并 ${artifact.id}`
                                : `合并冲突：${result.conflicts.join('、')}`
                            )
                          })
                          .catch((error: unknown) => setMergeHint(`合并失败：${String(error)}`))
                      }}
                    >
                      合并
                    </button>
                    </>
                  ) : null}
                </span>
              ))}
              <span className="agent-run__status" data-testid="agent-run-status">
                {run.status === 'running'
                  ? run.stopping
                    ? '停止中…'
                    : '运行中…'
                  : OUTCOME_TEXT[run.outcome ?? 'completed']}
              </span>
            </div>
            <div className="ai-note" data-testid="agent-run-agent">
              {run.profileId} · {run.agentId}
              {run.status === 'running' && run.phase !== null
                ? ` · ${PHASE_TEXT[run.phase] ?? run.phase}`
                : ''}
            </div>
            <div className="ai-note">
              已走 {run.steps} 步 · {run.runId}
            </div>
            {run.tools.length > 0 ? (
              <div className="ai-list" data-testid="agent-run-tools">
                {run.tools.map((tool) => (
                  <div className="ai-note" key={tool.callId} data-testid="agent-tool">
                    {tool.tool} · {TOOL_STATUS_TEXT[tool.status] ?? tool.status}
                    {tool.durationMs !== null ? ` · ${tool.durationMs}ms` : ''}
                    {tool.code !== null ? ` · ${tool.code}` : ''}
                    {tool.summary !== null ? ` · ${tool.summary.slice(0, 120)}` : ''}
                  </div>
                ))}
              </div>
            ) : null}
            {run.summary !== null ? <div className="ai-note">{run.summary}</div> : null}
            {run.status === 'running' ? (
              <div className="ai-row">
                <button
                  className="ai-button"
                  type="button"
                  data-testid="agent-stop"
                  disabled={run.stopping}
                  onClick={() => void stopRun(run.runId)}
                >
                  {run.stopping ? '停止中…' : '停止'}
                </button>
              </div>
            ) : null}
          </div>
        ))
      )}

      {runApprovals(agent).length > 0 ? (
        <div className="ai-note" data-testid="agent-approval-count">
          待裁决 {runApprovals(agent).length} 项，请在常驻审批浮层处理（任何视图下都可见）。
        </div>
      ) : null}
    </div>
  )
}
