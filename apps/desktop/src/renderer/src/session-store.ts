/**
 * M5 渲染侧状态：会话列表 / 当前会话的消息 / 审计回执。
 *
 * 与 `ai-store` 分工：`ai-store` 管「正在发生的这一轮对话」（流式正文、用量、
 * 引用 chip），这里管「已经落盘的历史」。两者靠 `session-bridge` 单向衔接：
 *
 * - 这里改「当前会话」→ 写桥的 `activeSessionId`；
 * - 桥自动建会话 → 回调这里插入列表；
 * - 点开一条历史 → 把消息折成气泡灌回 `ai-store`（`loadBubbles`）。
 *
 * 仪表盘式的克制：所有动作都返回布尔表示「是否真的做成了」，失败原因落到
 * `hint`，UI 只负责显示，不再自己拼错误文案。
 */

import { useSyncExternalStore } from 'react'

import type {
  AuditEventView,
  MessageSearchHit,
  MessageView,
  SessionExportFormat,
  SessionView
} from '@ai-ide/shared-types'

import { loadBubbles, getAiState, type ChatBubble } from './ai-store'
import {
  DEFAULT_MESSAGE_PAGE,
  DEFAULT_SEARCH_PAGE,
  DEFAULT_SESSION_TITLE,
  sessionApi
} from './session-api'
import {
  clearPersistError,
  releaseActiveSession,
  setActiveSessionId,
  setSessionBridgeHooks
} from './session-bridge'
import { getEditorState } from './store'

/** 会话列表一次拉多少条：与 `session.list` 的缺省分页一致。 */
const SESSION_PAGE = 50
/** 审计面板只看最近这些条：它是「刚才发生了什么」的回执，不是全量账本。 */
const AUDIT_PAGE = 20

/**
 * 审计范围。插件事件（授权 / 调用）不挂会话，按会话过滤永远读不到——所以视图
 * 必须能切到全局。
 */
export type AuditScope = 'session' | 'global'

export interface SessionState {
  sessions: SessionView[]
  total: number
  /** 标题过滤词；空串表示不过滤。 */
  query: string
  currentId: string | null
  current: SessionView | null
  messages: MessageView[]
  messagesTotal: number
  /** 正文检索词；空串表示「没在检索」。 */
  messageQuery: string
  /** 正文检索命中（最近的在前）。 */
  messageHits: MessageSearchHit[]
  messageHitsTotal: number
  /** 检索进行中：与「翻页加载中」分开，否则翻页会清空结果列表。 */
  searching: boolean
  searchLoadingMore: boolean
  audit: AuditEventView[]
  auditTotal: number
  /** 审计范围：本会话 / 全局（插件事件只在这里出现）。 */
  auditScope: AuditScope
  /** 审计类别过滤；`null` 表示不筛。 */
  auditKind: string | null
  /** 列表首次加载 / 刷新中。 */
  loading: boolean
  /** 「加载更多」进行中：与首屏 `loading` 分开，否则翻页会把整列表打成占位文案。 */
  loadingMore: boolean
  /** 审计分页加载中。 */
  auditLoading: boolean
  /** 某个会话动作（切换 / 导出 / 分叉 / 删除）进行中：UI 据此禁用按钮。 */
  busy: boolean
  hint: string | null
  error: string | null
}

function initialState(): SessionState {
  return {
    sessions: [],
    total: 0,
    query: '',
    currentId: null,
    current: null,
    messages: [],
    messagesTotal: 0,
    messageQuery: '',
    messageHits: [],
    messageHitsTotal: 0,
    searching: false,
    searchLoadingMore: false,
    audit: [],
    auditTotal: 0,
    auditScope: 'session',
    auditKind: null,
    loading: false,
    loadingMore: false,
    auditLoading: false,
    busy: false,
    hint: null,
    error: null
  }
}

let state: SessionState = initialState()
const listeners = new Set<() => void>()

function setState(patch: Partial<SessionState>): void {
  state = { ...state, ...patch }
  for (const listener of listeners) listener()
}

export function getSessionState(): SessionState {
  return state
}

export function subscribeSessions(listener: () => void): () => void {
  listeners.add(listener)
  return () => {
    listeners.delete(listener)
  }
}

export function useSessions(): SessionState {
  return useSyncExternalStore(subscribeSessions, getSessionState, getSessionState)
}

/** 单测与「重启内核后重连」时重置。 */
export function resetSessionState(): void {
  state = initialState()
  for (const listener of listeners) listener()
}

function describe(error: unknown): string {
  return error instanceof Error ? error.message : String(error)
}

/** 文件系统的非法字符：标题会直接进导出文件名，不清理就是保存失败。 */
function safeFileName(title: string): string {
  const cleaned = title
    .replace(/[\\/:*?"<>|]/g, ' ')
    .replace(/\s+/g, ' ')
    .trim()
  return cleaned.length > 0 ? cleaned.slice(0, 80) : DEFAULT_SESSION_TITLE
}

/**
 * 消息 → 气泡。
 *
 * `system` / `tool` 不进对话面板（提示词上下文与工具回执不是「谁说了什么」），
 * 空正文的 assistant 也跳过：它是「这轮没答出内容」的残留，回放时只会显示一个
 * 空气泡，看着像渲染坏了。
 */
export function bubblesOf(messages: MessageView[]): ChatBubble[] {
  const bubbles: ChatBubble[] = []
  for (const message of messages) {
    if (message.role === 'system') continue

    // 工具结果是「某张卡的结果」，不单独成气泡：按 tool_call_id 回填。
    if (message.role === 'tool') {
      const callId = message.tool_call_id ?? ''
      if (callId.length === 0) continue
      for (let index = bubbles.length - 1; index >= 0; index -= 1) {
        const bubble = bubbles[index]
        if (bubble?.kind !== 'tool' || bubble.tool?.callId !== callId) continue
        const tool = bubble.tool
        if (tool === undefined) continue
        bubbles[index] = {
          ...bubble,
          status: 'done',
          tool: {
            ...tool,
            status: 'ok',
            summary: message.content
          }
        }
        break
      }
      continue
    }

    if (message.role === 'user') {
      if (message.content.trim().length === 0) continue
      bubbles.push({
        role: 'user',
        text: message.content,
        status: 'done',
        note: null,
        messageId: message.message_id
      })
      continue
    }

    // assistant：正文进气泡；tool_calls 各生成一张工具卡。
    if (message.content.trim().length > 0) {
      bubbles.push({
        role: 'assistant',
        text: message.content,
        status: 'done',
        note: null,
        messageId: message.message_id,
        agentId: message.agent_id ?? null,
        runId: message.run_id ?? null
      })
    }
    for (const call of message.tool_calls) {
      bubbles.push({
        role: 'assistant',
        kind: 'tool',
        text: '',
        status: 'streaming',
        note: null,
        messageId: message.message_id,
        agentId: message.agent_id ?? null,
        runId: message.run_id ?? null,
        tool: {
          callId: call.id,
          tool: call.name,
          args: parseToolArgs(call.arguments),
          risk: 'medium',
          status: 'running',
          summary: null,
          durationMs: null,
          code: null
        }
      })
    }
  }
  return bubbles
}

/** 工具参数是模型给的 JSON 字符串；坏的参数原样留着，卡片至少能显示它。 */
function parseToolArgs(raw: string): unknown {
  try {
    return JSON.parse(raw) as unknown
  } catch {
    return raw
  }
}

/** 清空「当前会话」的一切：选中态、消息、对话面板里的气泡。 */
function resetCurrent(): void {
  setState({ currentId: null, current: null, messages: [], messagesTotal: 0, audit: [], auditTotal: 0 })
  loadBubbles([])
}

// ---------------------------------------------------------------------------
// 列表
// ---------------------------------------------------------------------------

/**
 * 拉会话列表。
 *
 * **故意不按 `workspace_id` 过滤**：会话一旦按工作区过滤，切个工作区就像「历史全丢了」；
 * 跨工作区会话更是根本看不到。列表项里带上 `workspace_path`，由 UI 显示目录名区分即可。
 */
export async function refreshSessions(query = state.query): Promise<boolean> {
  setState({ loading: true, loadingMore: false, error: null })
  try {
    const result = await sessionApi.list({
      workspace_id: null,
      query: query.trim().length > 0 ? query.trim() : null,
      limit: SESSION_PAGE,
      offset: 0
    })
    const sessions = result.sessions ?? []
    // 当前会话可能因为过滤词被筛掉了：选中态保留，但列表里已经没有它，
    // 这里不动选中态（用户只是搜了一下，不该把正在看的对话丢掉）。
    setState({ sessions, total: result.total ?? sessions.length, query, loading: false })
    return true
  } catch (error) {
    setState({ loading: false, error: describe(error) })
    return false
  }
}

/** 设置标题过滤词并重拉列表（输入即搜，防抖交给 UI）。 */
export function setSessionQuery(query: string): void {
  void refreshSessions(query)
}

/**
 * 列表翻页：把下一页追加到现有列表尾部。
 *
 * offset 直接用 `sessions.length`——列表恒为「从 0 开始的连续页」，中间没有删洞；
 * 期间若别的窗口删了会话导致重复，按 id 去重兜住（重复项比漏项更难看出错）。
 * `total` 是内核在**同一过滤条件**下数出来的，所以「已加载 >= total」就是到底了。
 */
export async function loadMoreSessions(): Promise<boolean> {
  if (state.loading || state.loadingMore) return false
  const offset = state.sessions.length
  if (offset >= state.total) return false
  setState({ loadingMore: true, error: null })
  try {
    const query = state.query.trim()
    const result = await sessionApi.list({
      workspace_id: null,
      query: query.length > 0 ? query : null,
      limit: SESSION_PAGE,
      offset
    })
    const known = new Set(state.sessions.map((item) => item.session_id))
    const extra = (result.sessions ?? []).filter((item) => !known.has(item.session_id))
    setState({
      loadingMore: false,
      sessions: [...state.sessions, ...extra],
      total: result.total ?? state.total
    })
    return true
  } catch (error) {
    setState({ loadingMore: false, error: describe(error) })
    return false
  }
}

// ---------------------------------------------------------------------------
// 当前会话
// ---------------------------------------------------------------------------

/**
 * 打开一条会话：拉**最近一屏**消息、设为活动会话、把历史灌回对话面板。
 *
 * 不拉全量：长会话动辄几千条，一次 `session.get` 会把 IPC 和渲染都拖住。这里用
 * `tail = true` 只取末尾 `DEFAULT_MESSAGE_PAGE` 条，更早的用「加载更早」按需补。
 * `messagesTotal` 仍取会话真实总数，UI 靠它判断还有没有更早的。
 */
export async function selectSession(sessionId: string): Promise<boolean> {
  if (state.busy) return false
  setState({ busy: true, error: null })
  try {
    const [detail, page] = await Promise.all([
      sessionApi.get(sessionId, false),
      sessionApi.messages(sessionId, DEFAULT_MESSAGE_PAGE, 0, true)
    ])
    const messages = page.messages ?? []
    clearPersistError()
    setState({
      busy: false,
      currentId: sessionId,
      current: detail.session,
      messages,
      messagesTotal: page.total ?? messages.length,
      hint: null
    })
    setActiveSessionId(sessionId)
    loadBubbles(bubblesOf(messages))
    void refreshAudit(sessionId)
    return true
  } catch (error) {
    setState({ busy: false, error: describe(error) })
    return false
  }
}

/** 当前会话还有没有更早的消息没加载。 */
export function hasEarlierMessages(current: SessionState = state): boolean {
  return current.currentId !== null && current.messages.length < current.messagesTotal
}

/**
 * 「加载更早」：把上一页更早的消息拼到现有窗口**前面**。
 *
 * offset 直接用已加载条数——窗口恒为「从末尾往前连续的若干页」，中间没有洞。内核
 * 返回的页仍是时间正序，所以拼接是 `[...更早, ...已加载]`。按 `message_id` 去重：
 * 翻页期间若有新消息追加，窗口会整体后移，重复项比漏项更难被发现。
 */
export async function loadEarlierMessages(): Promise<boolean> {
  const sessionId = state.currentId
  if (sessionId === null || state.busy || !hasEarlierMessages()) return false
  setState({ busy: true, error: null })
  try {
    const page = await sessionApi.messages(
      sessionId,
      DEFAULT_MESSAGE_PAGE,
      state.messages.length,
      true
    )
    // 会话在这期间被切走了：结果作废，别把别人的消息拼进来。
    if (state.currentId !== sessionId) {
      setState({ busy: false })
      return false
    }
    const known = new Set(state.messages.map((message) => message.message_id))
    const earlier = (page.messages ?? []).filter((message) => !known.has(message.message_id))
    if (earlier.length === 0) {
      // 内核说还有、却给了空页：把总数收敛到已加载，避免「加载更早」点了没反应。
      setState({ busy: false, messagesTotal: state.messages.length })
      return false
    }
    const messages = [...earlier, ...state.messages]
    setState({ busy: false, messages, messagesTotal: page.total ?? state.messagesTotal })
    loadBubbles(bubblesOf(messages))
    return true
  } catch (error) {
    setState({ busy: false, error: describe(error) })
    return false
  }
}

/**
 * 新建会话并选中。
 *
 * 标题交给内核生成（`新会话`），而不是外壳造一个「新会话 1/2/3」：用户发第一条消息后
 * 会话标题不会自动改，所以宁可保持一个中性名字，让用户自己改名。
 */
export async function createSession(): Promise<boolean> {
  if (state.busy) return false
  setState({ busy: true, error: null })
  try {
    const workspace = getEditorState().workspace
    const created = await sessionApi.create({
      title: null,
      workspace_id: workspace?.workspace_id ?? null,
      model_ref: getAiState().selectedModel
    })
    clearPersistError()
    setState({
      busy: false,
      sessions: [created.session, ...state.sessions.filter((item) => item.session_id !== created.session_id)],
      total: state.total + 1,
      currentId: created.session_id,
      current: created.session,
      messages: [],
      messagesTotal: 0,
      audit: [],
      auditTotal: 0,
      hint: null
    })
    setActiveSessionId(created.session_id)
    loadBubbles([])
    return true
  } catch (error) {
    setState({ busy: false, error: describe(error) })
    return false
  }
}

/**
 * 开始一段新对话（不清库）。
 *
 * 「清空对话」的语义是「换个话题」，不是「删掉历史」——所以这里只是解除绑定，
 * 下一条消息落盘时由桥自动建一个新会话。想真删要用 `deleteSession`。
 */
export function startNewChat(): void {
  clearPersistError()
  resetCurrent()
  releaseActiveSession()
  setActiveSessionId(null)
}

/** 改名。空标题没有意义，直接拒。 */
export async function renameSession(sessionId: string, title: string): Promise<boolean> {
  const trimmed = title.trim()
  if (trimmed.length === 0) {
    setState({ hint: '会话标题不能为空。' })
    return false
  }
  setState({ busy: true, error: null })
  try {
    const updated = await sessionApi.update({ session_id: sessionId, title: trimmed, model_ref: null })
    setState({
      busy: false,
      hint: null,
      sessions: state.sessions.map((item) => (item.session_id === sessionId ? updated : item)),
      current: state.currentId === sessionId ? updated : state.current
    })
    return true
  } catch (error) {
    setState({ busy: false, error: describe(error) })
    return false
  }
}

/**
 * 删除会话。
 *
 * 删的如果是当前会话，面板要立刻退回到「没有选中」——留着一个已删除会话的标题
 * 和消息，用户下一条消息会追加进一个已经不存在的 id（内核报 not found）。
 */
export async function deleteSession(sessionId: string): Promise<boolean> {
  setState({ busy: true, error: null })
  try {
    const result = await sessionApi.remove([sessionId])
    const deletingCurrent = state.currentId === sessionId
    setState({
      busy: false,
      hint: `已删除 ${result.deleted} 个会话。`,
      sessions: state.sessions.filter((item) => item.session_id !== sessionId),
      total: Math.max(0, state.total - result.deleted)
    })
    if (deletingCurrent) {
      resetCurrent()
      setActiveSessionId(null)
    }
    return true
  } catch (error) {
    setState({ busy: false, error: describe(error) })
    return false
  }
}

/**
 * 导出会话。
 *
 * 落点只能由系统保存对话框产生（主进程 `dialog:pick-save-path`）：外壳能提供的
 * 只有默认文件名与扩展名。用户取消对话框时静默返回 false，不当作错误。
 */
export async function exportSession(
  sessionId: string,
  format: SessionExportFormat
): Promise<boolean> {
  const session = state.sessions.find((item) => item.session_id === sessionId) ?? state.current
  const title = session?.title ?? DEFAULT_SESSION_TITLE
  const extension = format === 'json' ? 'json' : 'md'
  setState({ busy: true, error: null })
  try {
    const outPath = await window.aiide.pickSavePath(`${safeFileName(title)}.${extension}`, [extension])
    if (!outPath) {
      setState({ busy: false })
      return false
    }
    const result = await sessionApi.exportSession(sessionId, format, outPath)
    setState({
      busy: false,
      hint: `已导出 ${result.messages} 条消息到 ${result.path}（${result.bytes} 字节）。`
    })
    return true
  } catch (error) {
    setState({ busy: false, error: describe(error) })
    return false
  }
}

/**
 * 从某条消息分叉出新会话。
 *
 * 走一遍 `selectSession` 而不是信任 `fork` 的返回值：分叉结果只带回新会话快照与
 * 消息条数，正文还得拉一次；顺手也让「活动会话 id」与气泡同步，不留半截状态。
 */
export async function forkSession(
  sessionId: string,
  fromMessageId: string | null = null
): Promise<boolean> {
  if (state.busy) return false
  setState({ busy: true, error: null })
  try {
    const forked = await sessionApi.fork(sessionId, fromMessageId, null)
    setState({
      busy: false,
      sessions: [
        forked.session,
        ...state.sessions.filter((item) => item.session_id !== forked.new_session_id)
      ],
      total: state.total + 1
    })
    const selected = await selectSession(forked.new_session_id)
    // 提示要等切换完成后才写：`selectSession` 成功时会清 `hint`，
    // 先写就会被自己清掉，用户看不到「分叉成功」这条回执。
    if (selected) {
      setState({ hint: `已分叉出「${forked.session.title}」，复制 ${forked.messages} 条消息。` })
    }
    return selected
  } catch (error) {
    setState({ busy: false, error: describe(error) })
    return false
  }
}

// ---------------------------------------------------------------------------
// 消息检索
// ---------------------------------------------------------------------------

/**
 * 检索消息正文（`session_id = null` 表示跨会话）。
 *
 * 和标题过滤（`list` 的 `query`）是两件事：那个只筛会话列表、且同样会搜正文，
 * 但拿不到「第几条消息、片段长什么样」。这里返回的是消息级命中，能直接跳到那一轮。
 * 空词等于「清空检索结果」，不发请求——内核会把它当参数错误。
 */
export async function searchMessages(
  query: string,
  sessionId: string | null = null
): Promise<boolean> {
  const trimmed = query.trim()
  if (trimmed.length === 0) {
    setState({ messageQuery: '', messageHits: [], messageHitsTotal: 0, searching: false })
    return false
  }
  setState({ messageQuery: trimmed, searching: true, error: null })
  try {
    const result = await sessionApi.searchMessages({
      query: trimmed,
      session_id: sessionId,
      limit: DEFAULT_SEARCH_PAGE,
      offset: 0
    })
    // 输入框已经改成别的词时，这一批结果作废（输入即搜，慢请求会晚到）。
    if (state.messageQuery !== trimmed) {
      setState({ searching: false })
      return false
    }
    setState({
      searching: false,
      messageHits: result.hits ?? [],
      messageHitsTotal: result.total ?? 0
    })
    return true
  } catch (error) {
    setState({ searching: false, messageHits: [], messageHitsTotal: 0, error: describe(error) })
    return false
  }
}

/** 检索结果翻页：按 `message_id` 去重后追加。 */
export async function loadMoreMessageHits(sessionId: string | null = null): Promise<boolean> {
  if (state.searching || state.searchLoadingMore) return false
  if (state.messageHits.length >= state.messageHitsTotal) return false
  const trimmed = state.messageQuery
  if (trimmed.length === 0) return false
  setState({ searchLoadingMore: true, error: null })
  try {
    const result = await sessionApi.searchMessages({
      query: trimmed,
      session_id: sessionId,
      limit: DEFAULT_SEARCH_PAGE,
      offset: state.messageHits.length
    })
    if (state.messageQuery !== trimmed) {
      setState({ searchLoadingMore: false })
      return false
    }
    const known = new Set(state.messageHits.map((hit) => hit.message_id))
    const extra = (result.hits ?? []).filter((hit) => !known.has(hit.message_id))
    setState({
      searchLoadingMore: false,
      messageHits: [...state.messageHits, ...extra],
      messageHitsTotal: result.total ?? state.messageHitsTotal
    })
    return true
  } catch (error) {
    setState({ searchLoadingMore: false, error: describe(error) })
    return false
  }
}

/** 清空检索：结果与输入词一起清，避免「看到旧结果却以为搜的是新词」。 */
export function clearMessageSearch(): void {
  if (state.messageQuery === '' && state.messageHits.length === 0) return
  setState({ messageQuery: '', messageHits: [], messageHitsTotal: 0, searching: false })
}

// ---------------------------------------------------------------------------
// 审计
// ---------------------------------------------------------------------------

/** 拉当前会话的审计回执；`session_id` 为空时看全局（含跨会话事件）。 */
export async function refreshAudit(sessionId: string | null = state.currentId): Promise<boolean> {
  try {
    const result = await sessionApi.auditList({
      ...auditQuery(sessionId),
      limit: AUDIT_PAGE,
      offset: 0
    })
    setState({ audit: result.events ?? [], auditTotal: result.total ?? 0 })
    return true
  } catch (error) {
    setState({ audit: [], auditTotal: 0, error: describe(error) })
    return false
  }
}

/**
 * 审计查询的「范围 + 类别」两组条件。
 *
 * 插件事件（`plugin.capability_changed` / `plugin.call` / `plugin.lifecycle`）**不挂
 * 在任何会话上**——授权与调用是全局账本，所以按会话过滤永远看不到它们。视图因此
 * 提供两档范围：本会话，或全局（含插件）。
 */
function auditQuery(sessionId: string | null): { session_id: string | null; kind: string | null } {
  const scoped = state.auditScope === 'session'
  return {
    session_id: scoped ? (sessionId ?? null) : null,
    kind: state.auditKind
  }
}

/** 切换审计范围（本会话 / 全部含插件）并立即重拉第一页。 */
export async function setAuditScope(scope: AuditScope): Promise<boolean> {
  if (state.auditScope === scope) return true
  setState({ auditScope: scope, audit: [], auditTotal: 0 })
  return refreshAudit()
}

/**
 * 切换审计类别过滤（`null` = 不筛）。
 *
 * 筛插件事件时必须把范围切到全局：本会话里根本没有那几行，筛完只会是空列表，
 * 用户会以为「插件没记审计」。
 */
export async function setAuditKind(kind: string | null): Promise<boolean> {
  const next = kind === null || kind.trim().length === 0 ? null : kind
  const needGlobal = next !== null && next.startsWith('plugin.')
  if (state.auditKind === next && !(needGlobal && state.auditScope === 'session')) return true
  setState({
    auditKind: next,
    auditScope: needGlobal ? 'global' : state.auditScope,
    audit: [],
    auditTotal: 0
  })
  return refreshAudit()
}

/**
 * 审计翻页。审计是**追加式的账本**（新的在最前），翻页期间来了新事件会让 offset
 * 窗口错位；这里按 `event_id` 去重，重复条目不会再插一遍。
 */
export async function loadMoreAudit(): Promise<boolean> {
  if (state.auditLoading) return false
  const offset = state.audit.length
  if (offset >= state.auditTotal) return false
  setState({ auditLoading: true, error: null })
  try {
    const result = await sessionApi.auditList({
      ...auditQuery(state.currentId),
      limit: AUDIT_PAGE,
      offset
    })
    const known = new Set(state.audit.map((event) => event.event_id))
    const extra = (result.events ?? []).filter((event) => !known.has(event.event_id))
    setState({
      auditLoading: false,
      audit: [...state.audit, ...extra],
      auditTotal: result.total ?? state.auditTotal
    })
    return true
  } catch (error) {
    setState({ auditLoading: false, error: describe(error) })
    return false
  }
}

/** 清掉一次性提示（UI 关闭提示条时调用）。 */
export function dismissSessionHint(): void {
  if (state.hint === null && state.error === null) return
  setState({ hint: null, error: null })
}

// ---------------------------------------------------------------------------
// 初始化
// ---------------------------------------------------------------------------

let bridgeBound = false

/**
 * 绑定桥的回调并拉一次初值。
 *
 * `bridgeBound` 只防「同一份模块重复 init」；`window.aiide` 换代（内核重启 / 页面
 * 重载）不影响这里——桥的回调是模块级的，不挂在任何 preload 对象上。
 */
export function initSessions(): void {
  if (!bridgeBound) {
    setSessionBridgeHooks({
      onSessionCreated: (session) => {
        // 桥在发第一条消息时自动建的会话：插到列表头并设为当前，用户不必手动刷新。
        setState({
          sessions: [session, ...state.sessions.filter((item) => item.session_id !== session.session_id)],
          total: state.total + 1,
          currentId: session.session_id,
          current: session,
          messages: [],
          messagesTotal: 0,
          audit: [],
          auditTotal: 0,
          hint: null,
          error: null
        })
      },
      onSessionReleased: () => {
        resetCurrent()
      },
      onPersistError: (message) => {
        setState({ hint: message })
      }
    })
    bridgeBound = true
  }
  void refreshSessions()
}
