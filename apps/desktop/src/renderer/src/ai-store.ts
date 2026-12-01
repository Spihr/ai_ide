/**
 * M2 渲染侧状态：Provider / 模型配置 + 对话流。
 *
 * 与 `store.ts` 同构（单例 + `useSyncExternalStore`），但职责分开：
 * 编辑器状态与 AI 状态互不干扰，避免一次对话刷新把工作区面板一起重渲染。
 *
 * 事件来源是主进程转发的 `provider.changed` 与 `llm.*`；流式正文靠 `llm.delta`
 * 逐段追加，结束时以 `llm.finished` 收口。**不按 `stream_id` 过滤的事件一律丢弃**，
 * 否则上一轮被取消的流会把文字打进新一轮对话里。
 */

import { useSyncExternalStore } from 'react'

import {
  Methods,
  type AgentFinishedEvent,
  type AgentStartedEvent,
  type AgentStepEvent,
  type AgentToolCallEvent,
  type AgentToolResultEvent,
  type ChatMessage,
  type FinishReason,
  type LlmDeltaEvent,
  type LlmErrorEvent,
  type LlmFinishedEvent,
  type LlmStartedEvent,
  type LlmUsageEvent,
  type ModelInfo,
  type ModelRef,
  type ModelView,
  type ProviderProtocol,
  type ProviderView
} from '@ai-ide/shared-types'

import type { AiEvent, CredentialStatus } from '../../shared/ipc'
import { aiApi } from './ai-api'
import { handleAgentEvent, startRun } from './agent-store'
import {
  buildChatContext,
  chipEstimateText,
  chipLabel,
  contextKey,
  makeTokenEstimate,
  normalizePath,
  normalizeRange,
  rankCompletions,
  selectionLabel,
  toRelativePath,
  type ChipKind,
  type CompletionItem,
  type ContextChip,
  type LineRange,
  type TokenEstimate
} from './context-completion'
// M5：对话流与会话落盘之间的桥。方向是单向的（ai-store → bridge），
// 反向由 bridge 的回调通知 session-store，不走 import，避免两个 store 成环。
import { getActiveSessionId, persistChatMessage, releaseActiveSession } from './session-bridge'
import { getEditorState } from './store'
import { workspaceApi } from './workspace-api'

/** 协议错误码 → 人话提示（Rust `error.rs` 的 2xxx 分区）。 */
const ERROR_HINTS: Record<number, string> = {
  2001: '还没配置 Provider 或没选模型：先去「Provider」页填一个再发。',
  2002: '鉴权失败：API Key 不对或已失效，也可能它没有该模型的权限。',
  2003: '被上游限流：等一会儿再发，或减少并发。',
  2004: '上下文超出模型窗口：清空对话或换更大窗口的模型。',
  2005: '连不上上游：检查 base_url、网络与代理。'
}

/** 把错误码翻译成可读提示；未知码返回空串（由调用方决定是否回落到原 message）。 */
export function hintForErrorCode(code: number): string {
  return ERROR_HINTS[code] ?? ''
}

/** 从主进程抛上来的错误文本里抠出协议错误码，如 `[2002] ...`。 */
export function errorCodeFromMessage(message: string): number | null {
  const matched = /\[(-?\d+)\]/.exec(message)
  if (!matched) return null
  const code = Number(matched[1])
  return Number.isFinite(code) ? code : null
}

/** 对话时间线里一次工具调用的状态（M9）。 */
export interface ChatToolView {
  callId: string
  tool: string
  args: unknown
  risk: string
  status: 'running' | 'ok' | 'error'
  summary: string | null
  durationMs: number | null
  code: number | null
}

/** 对话气泡。`streaming` 表示这一条还在长，`error` 表示这一条以错误收尾。 */
export interface ChatBubble {
  role: 'user' | 'assistant'
  /**
   * 时间线条目的种类（M9）。缺省 `message`：普通文本气泡。
   * `tool` 是工具调用卡片，`run` 是一次 Agent 运行的头（目标 / 阶段 / 步数）。
   */
  kind?: 'message' | 'tool' | 'run'
  text: string
  status: 'done' | 'streaming' | 'error'
  /** 错误或附加说明（如「已取消」）。 */
  note: string | null
  /** 产生这条消息 / 运行的 Agent 实例；普通对话为 null。 */
  agentId?: string | null
  /** 归属运行；普通对话为 null。 */
  runId?: string | null
  /** `kind = run` 时的当前阶段。 */
  phase?: string | null
  /** `kind = run` 时的步数。 */
  steps?: number
  /** `kind = tool` 时的调用详情。 */
  tool?: ChatToolView
  /**
   * 这条气泡在库里的消息 id（M5）。
   *
   * 两个来源：历史回放时由 `MessageView` 带上；本轮实时对话则由落盘回执回填。
   * 为 null 表示「还没落盘 / 落盘失败」——此时不能作为分叉截断点，UI 要隐藏入口。
   */
  messageId?: string | null
}

export interface ProviderFormInput {
  id: string | null
  name: string
  protocol: ProviderProtocol
  base_url: string
  /** 留空表示「不改密钥」（沿用内核已存的那把）。 */
  api_key: string
  enabled: boolean
  timeout_ms: number | null
}

/** `@` 补全菜单状态：候选、选中项、失败原因都在这里。 */
export interface CompletionState {
  open: boolean
  /** `@` 后面那截查询串（不含 `@`，可能含目录前缀）。 */
  query: string
  items: CompletionItem[]
  activeIndex: number
  loading: boolean
  /** 拉候选失败时的可读原因（如「先打开一个工作区」）。 */
  error: string | null
}

function emptyCompletion(): CompletionState {
  return { open: false, query: '', items: [], activeIndex: 0, loading: false, error: null }
}

export interface AiState {
  providers: ProviderView[]
  models: ModelView[]
  /** 当前在设置页选中的 Provider（模型列表与对话模型都跟着它走）。 */
  activeProviderId: string | null
  credentials: CredentialStatus | null
  loading: boolean
  error: string | null
  test: { running: boolean; ok: boolean | null; text: string | null }
  /** 上游 `/models` 清单（`llm.list_models` 的结果），仅作添加提示。 */
  upstreamModels: ModelInfo[]
  selectedModel: ModelRef | null
  bubbles: ChatBubble[]
  streaming: boolean
  streamId: string | null
  usage: { promptTokens: number; completionTokens: number } | null
  finishReason: FinishReason | null
  /** 最近一条可读错误提示（异常路径呈现用）。 */
  hint: string | null
  /** 已选的上下文引用（chip）；数组顺序即注入顺序。 */
  chips: ContextChip[]
  completion: CompletionState
  /** 最近一次发送前的 token 估算（超限时含提示）。 */
  tokenEstimate: TokenEstimate | null
}

function initialState(): AiState {
  return {
    providers: [],
    models: [],
    activeProviderId: null,
    credentials: null,
    loading: false,
    error: null,
    test: { running: false, ok: null, text: null },
    upstreamModels: [],
    selectedModel: null,
    bubbles: [],
    streaming: false,
    streamId: null,
    usage: null,
    finishReason: null,
    hint: null,
    chips: [],
    completion: emptyCompletion(),
    tokenEstimate: null
  }
}

let state: AiState = initialState()

const listeners = new Set<() => void>()

function setState(patch: Partial<AiState>): void {
  state = { ...state, ...patch }
  for (const listener of listeners) listener()
}

export function getAiState(): AiState {
  return state
}

export function subscribeAi(listener: () => void): () => void {
  listeners.add(listener)
  return () => {
    listeners.delete(listener)
  }
}

export function useAi(): AiState {
  return useSyncExternalStore(subscribeAi, getAiState, getAiState)
}

/** 单测与「重启内核后重连」时重置，避免上一轮的流状态粘住。 */
export function resetAiState(): void {
  state = initialState()
  for (const listener of listeners) listener()
}

function describe(error: unknown): string {
  const message = error instanceof Error ? error.message : String(error)
  const code = errorCodeFromMessage(message)
  const hint = code !== null ? hintForErrorCode(code) : ''
  return hint.length > 0 && !message.includes(hint) ? `${message}｜${hint}` : message
}

// ---------------------------------------------------------------------------
// 上下文引用（M3 外壳侧）
// ---------------------------------------------------------------------------

/** 当前工作区句柄；引用必须归属某个工作区，没打开时只能提示用户。 */
function activeWorkspace(): { id: string; root: string } | null {
  const workspace = getEditorState().workspace
  return workspace ? { id: workspace.workspace_id, root: workspace.root } : null
}

/** 已选引用的去重键，用于「已经加进来的别再出现在候选里」。 */
function selectedKeys(): string[] {
  return state.chips.map((chip) => contextKey(chip.kind, chip.path, chip.range ?? null))
}

/**
 * 从内核取候选：目录靠 `workspace.tree` 列一层，文件靠 `search.files` 模糊匹配。
 *
 * 两者都是内核既有能力，外壳不自己遍历磁盘——这样补全看到的和文件树、搜索结果
 * 永远是同一份数据。`@src/` 这种带目录前缀的查询只列该目录，不再叠加全库模糊命中
 * （否则候选里会混进一堆看起来毫不相干的文件）。
 */
async function fetchCompletionItems(
  query: string
): Promise<{ items: CompletionItem[]; error: string | null }> {
  const workspace = activeWorkspace()
  if (!workspace) return { items: [], error: '先打开一个工作区，再用 @ 引用文件或文件夹。' }

  const slash = query.lastIndexOf('/')
  const dirPrefix = slash >= 0 ? query.slice(0, slash) : null
  const nameQuery = slash >= 0 ? query.slice(slash + 1) : query

  try {
    // `@/xx` 这种以斜杠开头的查询等价于从根开始（目录前缀为空串时回落到根）。
    const treePath = dirPrefix !== null && dirPrefix.length > 0 ? dirPrefix : undefined
    const treePromise = workspaceApi.tree(workspace.id, treePath, 1)
    const searchPromise =
      dirPrefix === null && nameQuery.trim().length > 0
        ? workspaceApi.searchFiles(workspace.id, nameQuery)
        : Promise.resolve(null)

    const [tree, search] = await Promise.all([treePromise, searchPromise])

    const items: CompletionItem[] = []
    for (const entry of tree.entries) {
      if (entry.ignored) continue
      // `symlink` / `other` 按文件对待：能不能读交给内核判断，补全只负责列出来。
      const kind: ChipKind = entry.kind === 'dir' ? 'folder' : 'file'
      const path = toRelativePath(entry.path, workspace.root)
      if (path.length === 0) continue
      items.push({ kind, path, label: entry.name })
    }
    // `search.files` 的 `path` 已经是相对工作区根的路径，直接用。
    for (const match of search?.matches ?? []) {
      items.push({ kind: 'file', path: normalizePath(match.path), label: chipLabel(match.path) })
    }
    return { items, error: null }
  } catch (error) {
    return { items: [], error: describe(error) }
  }
}

/** 补全请求序号：慢回来的旧结果不许覆盖新结果。 */
let completionSeq = 0

/**
 * 打开 / 刷新补全菜单。
 *
 * 同一个 query 重复调用直接返回：`onKeyUp` 会在「上下键选择」之后再调一次，
 * 重新拉取会把用户刚选中的那一项打回第一项。
 */
export async function openCompletion(query: string): Promise<void> {
  if (
    state.completion.open &&
    state.completion.query === query &&
    state.completion.items.length > 0
  ) {
    return
  }
  completionSeq += 1
  const seq = completionSeq
  setState({
    completion: { open: true, query, items: [], activeIndex: 0, loading: true, error: null }
  })

  const { items, error } = await fetchCompletionItems(query)
  // 结果回来时用户可能已经继续打字（甚至关掉了菜单）：旧结果一律丢弃。
  if (seq !== completionSeq || !state.completion.open) return

  setState({
    completion: {
      open: true,
      query,
      items: rankCompletions(items, query.slice(query.lastIndexOf('/') + 1), {
        exclude: selectedKeys()
      }),
      activeIndex: 0,
      loading: false,
      error
    }
  })
}

/** 关闭补全菜单（光标离开 `@` 触发区 / Escape / 接受候选 / 发送后）。 */
export function closeCompletion(): void {
  const { open, items, error } = state.completion
  if (!open && items.length === 0 && error === null) return
  setState({ completion: emptyCompletion() })
}

/** 上下移动选中项；走到头绕回另一头（菜单只有几条，循环比卡住好用）。 */
export function moveCompletion(delta: number): void {
  const { open, items, activeIndex } = state.completion
  if (!open || items.length === 0) return
  const next = (activeIndex + delta + items.length) % items.length
  setState({ completion: { ...state.completion, activeIndex: next } })
}

/** 鼠标悬停到某项：让键盘与鼠标共用同一个「选中项」。 */
export function setCompletionActive(index: number): void {
  const { open, items, activeIndex } = state.completion
  if (!open || items.length === 0) return
  const next = Math.max(0, Math.min(index, items.length - 1))
  if (next === activeIndex) return
  setState({ completion: { ...state.completion, activeIndex: next } })
}

/** 确认当前候选：生成 chip 并关菜单；没有候选时返回 null（调用方不要动草稿）。 */
export function acceptCompletion(): ContextChip | null {
  const { open, items, activeIndex } = state.completion
  const item = open ? items[activeIndex] : undefined
  if (!item) return null
  const chip: ContextChip = { kind: item.kind, path: item.path, label: item.label }
  addChip(chip)
  closeCompletion()
  return chip
}

/**
 * 加入一条引用；同类型同路径同区间视为重复，返回是否真的新增。
 *
 * `selection` 引用必须有合法行区间：行号是这条引用唯一的内容线索，缺了就只能整文件注入，
 * 与用户「只发这几行」的意图不符——所以这种引用直接拒收，而不是悄悄降级成整文件。
 */
export function addChip(chip: ContextChip): boolean {
  const path = normalizePath(chip.path)
  if (path.length === 0) return false
  const range = chip.kind === 'selection' ? normalizeRange(chip.range ?? null) : null
  if (chip.kind === 'selection' && !range) return false

  const key = contextKey(chip.kind, path, range)
  if (state.chips.some((item) => contextKey(item.kind, item.path, item.range ?? null) === key)) {
    return false
  }

  const fallbackLabel = range ? selectionLabel(path, range) : chipLabel(path)
  const next: ContextChip = {
    kind: chip.kind,
    path,
    label: chip.label.length > 0 ? chip.label : fallbackLabel
  }
  if (range) next.range = range
  setState({
    chips: [...state.chips, next],
    // 引用变了，上一次的 token 估算就过期了：留着会拿旧数字误导用户。
    tokenEstimate: null
  })
  return true
}

/** 点 chip 上的 × 移除一条引用；选区引用要连行区间一起给（同一文件可以有好几条）。 */
export function removeChip(kind: ChipKind, path: string, range?: LineRange | null): void {
  const key = contextKey(kind, path, range ?? null)
  const chips = state.chips.filter(
    (chip) => contextKey(chip.kind, chip.path, chip.range ?? null) !== key
  )
  if (chips.length === state.chips.length) return
  setState({ chips, tokenEstimate: null })
}

export function clearChips(): void {
  if (state.chips.length === 0) return
  setState({ chips: [], tokenEstimate: null })
}

// ---------------------------------------------------------------------------
// 编辑器侧引用（当前文件 / 选区）
// ---------------------------------------------------------------------------

/** 编辑器当前能提供的引用：活动文件（相对工作区根）+ 选区行号。 */
interface EditorRefSource {
  /** 相对工作区根、以 `/` 分隔。 */
  path: string
  /** 编辑器里真的选中了内容时才有值。 */
  range: LineRange | null
}

/** `toRelativePath` 没能相对化时会原样返回绝对路径，这里用形状把它认出来。 */
function looksAbsolute(path: string): boolean {
  return path.startsWith('/') || /^[a-zA-Z]:\//.test(path)
}

/**
 * 读编辑器侧引用源。
 *
 * 三条「不给」的规矩：
 * 1. 没打开工作区 / 没活动文件 → 没有引用可言；
 * 2. 活动文件落在工作区外 → 不给：内核按工作区根展开路径，工作区外的文件只能靠绝对路径
 *    越界，那是内核要报错的东西，不该由外壳悄悄塞进 chip；
 * 3. 行号只取编辑器上报的真实值，外壳不读文件正文、更不推断行号。
 */
function editorRefSource(): EditorRefSource | null {
  const editor = getEditorState()
  const workspace = editor.workspace
  const absPath = editor.activePath
  if (!workspace || !absPath) return null

  const path = toRelativePath(absPath, workspace.root)
  if (path.length === 0 || looksAbsolute(path)) return null

  const selection = editor.selection
  const range =
    selection && normalizePath(selection.path) === normalizePath(absPath)
      ? normalizeRange({ startLine: selection.startLine, endLine: selection.endLine })
      : null
  return { path, range }
}

/**
 * 拿不到引用源时给一句对得上的话。
 *
 * 不分清「没打开文件」和「文件在工作区外」的话，用户会照着「先打开一个文件」的提示
 * 反复打开同一个（工作区外的）文件，却永远加不进来。
 */
function refBlockHint(what: string): string {
  const editor = getEditorState()
  if (editor.workspace && editor.activePath) {
    return `当前文件不在工作区内：对话只能引用工作区内的文件，无法加入${what}。`
  }
  return `编辑器里还没有打开的文件：先打开一个文件，再引用${what}。`
}

/** 把编辑器里的活动文件作为 `current_file` 引用加入 chip。 */
export function addCurrentFileRef(): boolean {
  const source = editorRefSource()
  if (!source) {
    setState({ hint: refBlockHint('当前文件') })
    return false
  }
  const label = chipLabel(source.path)
  if (!addChip({ kind: 'current_file', path: source.path, label })) {
    setState({ hint: `「${label}」已经在引用里了。` })
    return false
  }
  setState({ hint: null })
  return true
}

/** 把编辑器当前选区（行号区间）作为 `selection` 引用加入 chip。 */
export function addSelectionRef(): boolean {
  const source = editorRefSource()
  if (!source) {
    setState({ hint: refBlockHint('选区') })
    return false
  }
  if (!source.range) {
    setState({ hint: '编辑器里没有选中内容：选中要引用的代码段（行号会一并带上）再试。' })
    return false
  }
  const label = selectionLabel(source.path, source.range)
  if (!addChip({ kind: 'selection', path: source.path, label, range: source.range })) {
    setState({ hint: `「${label}」已经在引用里了。` })
    return false
  }
  setState({ hint: null })
  return true
}

function modelViewOf(modelRef: ModelRef): ModelView | undefined {
  return state.models.find(
    (model) => model.provider_id === modelRef.provider_id && model.model_id === modelRef.model_id
  )
}

/** 模型窗口；模型没声明时为 null（此时只报估算值，不判超限）。 */
function contextWindowOf(modelRef: ModelRef): number | null {
  const window = modelViewOf(modelRef)?.caps.context_window ?? null
  return typeof window === 'number' && window > 0 ? window : null
}

/**
 * 发送前估算：消息走 `messages` 口径，引用片段走 `texts` 口径（协议里 `texts` 就是
 * 给「还没组装成消息的引用片段」用的）。
 *
 * 这里估的是**引用本身**的开销，不是被引用文件的体积——外壳不读正文，真实注入量由内核
 * 按预算裁剪。它的价值只有一个：在发出去之前先告诉用户「这次大概撑爆窗口了」，别等上游
 * 用 2004 把整轮对话打回来。所以取不到就静默放弃，绝不因为它失败而挡住发送。
 */
async function estimateTokens(
  messages: ChatMessage[],
  chips: ContextChip[]
): Promise<TokenEstimate | null> {
  const modelRef = state.selectedModel
  if (!modelRef) return null
  try {
    const result = await aiApi.countTokens({
      model_ref: modelRef,
      messages,
      // 引用片段按 chip 顺序排：`texts` 的口径就是「还没组装成消息的引用片段」。
      // 选区引用长短不一，描述里要带行区间，交给 `chipEstimateText` 拼。
      texts: chips.map((chip) => chipEstimateText(chip))
    })
    const tokens =
      typeof result?.tokens === 'number' && Number.isFinite(result.tokens) ? result.tokens : 0
    const view = modelViewOf(modelRef)
    return makeTokenEstimate(
      tokens,
      contextWindowOf(modelRef),
      view?.display_name ?? view?.model_id ?? null
    )
  } catch {
    return null
  }
}

// ---------------------------------------------------------------------------
// Provider / 模型
// ---------------------------------------------------------------------------

export async function refreshProviders(): Promise<void> {
  setState({ loading: true })
  try {
    const result = await aiApi.listProviders()
    const providers = result.providers ?? []
    const activeProviderId =
      state.activeProviderId && providers.some((item) => item.id === state.activeProviderId)
        ? state.activeProviderId
        : (providers[0]?.id ?? null)
    setState({ providers, activeProviderId, loading: false, error: null })
    await refreshModels(activeProviderId)
  } catch (error) {
    setState({ loading: false, error: describe(error) })
  }
}

export async function refreshModels(providerId: string | null): Promise<void> {
  if (!providerId) {
    setState({ models: [], selectedModel: null })
    return
  }
  try {
    const result = await aiApi.listModels(providerId)
    const models = result.models ?? []
    const keepSelected =
      state.selectedModel && state.selectedModel.provider_id === providerId
        ? state.selectedModel
        : null
    setState({
      models,
      selectedModel: keepSelected ?? (models[0] ? { provider_id: models[0].provider_id, model_id: models[0].model_id } : null)
    })
  } catch (error) {
    setState({ models: [], error: describe(error) })
  }
}

export function selectProvider(providerId: string | null): void {
  setState({ activeProviderId: providerId, upstreamModels: [], test: { running: false, ok: null, text: null } })
  void refreshModels(providerId)
}

/** 新建或更新 Provider，成功后刷新清单。返回是否成功。 */
export async function saveProvider(input: ProviderFormInput): Promise<boolean> {
  setState({ loading: true, error: null })
  try {
    const trimmedKey = input.api_key.trim()
    const result = await aiApi.upsertProvider({
      id: input.id,
      name: input.name.trim(),
      protocol: input.protocol,
      base_url: input.base_url.trim(),
      api_key: trimmedKey.length > 0 ? trimmedKey : null,
      headers: {},
      enabled: input.enabled,
      timeout_ms: input.timeout_ms
    })
    setState({ loading: false, activeProviderId: result.provider_id })
    await refreshProviders()
    return true
  } catch (error) {
    setState({ loading: false, error: describe(error) })
    return false
  }
}

export async function removeProvider(providerId: string): Promise<boolean> {
  setState({ loading: true, error: null })
  try {
    await aiApi.deleteProvider(providerId)
    if (state.activeProviderId === providerId) setState({ activeProviderId: null })
    await refreshProviders()
    return true
  } catch (error) {
    setState({ loading: false, error: describe(error) })
    return false
  }
}

/** 连接测试用的内联配置：来自表单当前值，允许「没保存也先试一次」。 */
export interface ProviderTestDraft {
  protocol: ProviderProtocol
  base_url: string
  api_key?: string | null
}

export async function testProvider(
  providerId: string | null,
  draft?: ProviderTestDraft
): Promise<void> {
  setState({ test: { running: true, ok: null, text: null } })
  try {
    const result = await aiApi.testProvider(
      providerId,
      draft === undefined
        ? undefined
        : {
            protocol: draft.protocol,
            base_url: draft.base_url,
            api_key: draft.api_key ?? null
          }
    )
    setState({
      test: {
        running: false,
        ok: result.ok,
        text: result.ok
          ? `连接成功：${result.latency_ms}ms，发现 ${result.models_found} 个模型`
          : (result.message ?? '连接失败（上游未给出原因）')
      }
    })
  } catch (error) {
    const message = describe(error)
    const code = errorCodeFromMessage(message)
    const hint = code !== null ? hintForErrorCode(code) : ''
    setState({ test: { running: false, ok: false, text: hint.length > 0 ? hint : message } })
  }
}

export async function fetchUpstreamModels(providerId: string): Promise<void> {
  try {
    const result = await aiApi.listUpstreamModels(providerId)
    setState({ upstreamModels: result.models ?? [], error: null })
  } catch (error) {
    setState({ upstreamModels: [], error: describe(error) })
  }
}

export async function addModel(providerId: string, modelId: string, displayName: string): Promise<boolean> {
  setState({ error: null })
  try {
    await aiApi.upsertModel({
      provider_id: providerId,
      model_id: modelId.trim(),
      display_name: displayName.trim().length > 0 ? displayName.trim() : null,
      caps: null,
      params: null
    })
    await refreshModels(providerId)
    return true
  } catch (error) {
    setState({ error: describe(error) })
    return false
  }
}

export async function removeModel(modelPk: string): Promise<boolean> {
  try {
    await aiApi.deleteModel(modelPk)
    await refreshModels(state.activeProviderId)
    return true
  } catch (error) {
    setState({ error: describe(error) })
    return false
  }
}

export function selectModel(modelRef: ModelRef | null): void {
  // 换了模型，上下文窗口跟着变：上一次的估算与超限判定都得作废。
  setState({ selectedModel: modelRef, tokenEstimate: null })
}

// ---------------------------------------------------------------------------
// 对话
// ---------------------------------------------------------------------------

function patchLastAssistant(patch: (bubble: ChatBubble) => ChatBubble): ChatBubble[] {
  const bubbles = [...state.bubbles]
  for (let index = bubbles.length - 1; index >= 0; index -= 1) {
    const bubble = bubbles[index]
    if (bubble && bubble.role === 'assistant' && (bubble.kind ?? 'message') === 'message') {
      bubbles[index] = patch(bubble)
      return bubbles
    }
  }
  return bubbles
}

/** 免碰撞的流 id：时间戳 + 随机后缀，`llm.cancel` 靠它定位这条流。 */
export function newStreamId(): string {
  return `stream-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 8)}`
}

export async function sendMessage(text: string): Promise<boolean> {
  const content = text.trim()
  if (content.length === 0) return false
  if (!state.selectedModel) {
    setState({ hint: ERROR_HINTS[2001] ?? null, error: '请先选择模型' })
    return false
  }
  if (state.streaming) {
    setState({ hint: '上一条还在生成中，先等它结束或点「停止」。' })
    return false
  }

  const streamId = newStreamId()
  // 这一条消息引用的是「发送那一刻的 chips」：之后用户再加删 chip 不该影响已经发出的消息。
  const chips = state.chips
  const messages: ChatMessage[] = [
    ...state.bubbles
      .filter(
        (bubble) =>
          bubble.status !== 'error' &&
          (bubble.kind ?? 'message') === 'message' &&
          bubble.text.trim().length > 0
      )
      .map<ChatMessage>((bubble) => ({
        role: bubble.role,
        content: bubble.text,
        attachments: [],
        tool_calls: [],
        tool_call_id: null
      })),
    { role: 'user', content, attachments: [], tool_calls: [], tool_call_id: null }
  ]

  setState({
    bubbles: [
      ...state.bubbles,
      { role: 'user', text: content, status: 'done', note: null },
      { role: 'assistant', text: '', status: 'streaming', note: null }
    ],
    streamId,
    streaming: true,
    hint: null,
    error: null,
    usage: null,
    finishReason: null,
    // 先清掉上一轮的估算：这一条消息的内容已经变了，留着旧数字就是误导。
    tokenEstimate: null
  })

  // 发送前估一次：超限时提前说一声，别等上游用 2004 把整轮对话打回来。
  //
  // M5：先落盘再发流。顺序不能反——`llm.chat_stream` 要带上 `session_id`，而会话是
  // 「第一条消息」落盘时由桥自动建的；先发流就会带一个 null 的会话 id，这轮对话在
  // 库里就没有归属。落盘失败（返回 false）不挡发送：屏幕上已经有这条消息了，
  // 让它发出去比为了历史完整而拦住用户更合理。
  const persisted = await persistChatMessage('user', content, state.selectedModel)
  if (persisted.messageId !== null) attachMessageId('user', content, persisted.messageId)

  const estimate = await estimateTokens(messages, chips)
  if (estimate) setState({ tokenEstimate: estimate })

  try {
    const ack = await aiApi.chatStream({
      stream_id: streamId,
      session_id: getActiveSessionId(),
      model_ref: state.selectedModel,
      messages,
      tools: [],
      tool_choice: null,
      params: null,
      // chips 为空时 `context` 为 null：内核不注入任何内容，行为与 M2 一致。
      context: buildChatContext(chips, activeWorkspace()?.id ?? null)
    })
    // 协议约定内核原样回执调用方给的 `stream_id`（`llm.chat_stream` 的时序是
    // 「先回 id 再开流」），这里仍然以回执为准对齐一次：万一哪天内核改成自己生成
    // id，事件过滤才不会因为「本地的 id 对不上」把所有正文都丢掉。
    if (ack?.stream_id && ack.stream_id !== streamId) {
      setState({ streamId: ack.stream_id })
    }
    return true
  } catch (error) {
    const message = describe(error)
    setState({
      streaming: false,
      streamId: null,
      hint: message,
      bubbles: patchLastAssistant((bubble) => ({ ...bubble, status: 'error', note: message }))
    })
    return false
  }
}

/**
 * Agent 模式的发送入口（M9 P0）。
 *
 * 与 `sendMessage` 的分工：Chat 走 `llm.chat_stream`，正文由外壳落库；Agent 走
 * `agent.start`，用户消息由内核代写，外壳只把气泡先画出来。不要去调
 * `persistChatMessage`——那会在库里留下两条一样的用户消息。
 */
export async function sendAgentTurn(text: string): Promise<boolean> {
  const content = text.trim()
  if (content.length === 0) return false
  if (!state.selectedModel) {
    setState({ hint: ERROR_HINTS[2001] ?? null, error: '请先选择模型' })
    return false
  }

  setState({
    bubbles: [...state.bubbles, { role: 'user', text: content, status: 'done', note: null }],
    hint: null,
    error: null
  })

  return startRun({
    goal: content,
    modelRef: state.selectedModel,
    chips: state.chips
  })
}

export async function cancelStream(): Promise<boolean> {
  const streamId = state.streamId
  if (!streamId) return false
  try {
    await aiApi.cancelStream(streamId)
    // 内核对取消**不发** `llm.finished`（用户自己按的停止不是故障），所以这里必须
    // 本地收口；否则「生成中…」会一直挂着，发送按钮永远保持禁用。
    setState({
      streaming: false,
      streamId: null,
      bubbles: patchLastAssistant((bubble) => ({
        ...bubble,
        status: 'done',
        note: bubble.text.trim().length > 0 ? '已取消' : '已取消（未产出内容）'
      }))
    })
    // M5：取消前已经生成出来的正文仍然要落盘——那是用户真实拿到的内容，
    // 只因为中途按了停止就丢掉，历史里这一段会变成一个空洞。
    persistLastAssistant()
    return true
  } catch (error) {
    setState({ hint: describe(error) })
    return false
  }
}

export function clearChat(): void {
  setState({
    bubbles: [],
    usage: null,
    finishReason: null,
    hint: null,
    streaming: false,
    streamId: null,
    // 只清「这一轮对话」的东西：输入框里的草稿与已选引用留着——点「新对话」通常是
    // 想换个话题，不是想丢掉刚挑好的文件。
    tokenEstimate: null
  })
  // M5：「清空对话」= 开一段新对话，不是删历史。解除与会话的绑定，下一条消息落盘时
  // 由桥自动建新会话；已落盘的历史留在库里，随时能在会话列表里翻回来。
  releaseActiveSession()
}

/**
 * 用一段已落盘的历史替换对话面板里的气泡（M5 打开历史会话 / 分叉后回放）。
 *
 * 这里必须把流状态一并归零：回放历史时如果还挂着一个 `streamId`，那条旧流的
 * `llm.delta` 会继续往这条历史会话的最后一个气泡里灌字。
 */
export function loadBubbles(bubbles: ChatBubble[]): void {
  setState({
    bubbles,
    streaming: false,
    streamId: null,
    usage: null,
    finishReason: null,
    hint: null,
    error: null,
    tokenEstimate: null
  })
}

// ---------------------------------------------------------------------------
// 事件接入
// ---------------------------------------------------------------------------

/**
 * 把刚收口的那条 assistant 正文落盘（M5）。
 *
 * 取「最后一条 assistant 气泡」而不是攒一个流缓冲区：气泡就是用户看到的东西，
 * 落盘的内容必须与屏幕一致，多一条通路就会出现「历史里有、屏幕上没有」。
 */
function persistLastAssistant(): void {
  const last = [...state.bubbles].reverse().find((bubble) => bubble.role === 'assistant')
  if (!last) return
  const usage = state.usage
    ? { prompt_tokens: state.usage.promptTokens, completion_tokens: state.usage.completionTokens }
    : null
  void persistChatMessage('assistant', last.text, state.selectedModel, usage).then((outcome) => {
    if (outcome.messageId !== null) attachMessageId('assistant', last.text, outcome.messageId)
  })
}

/**
 * 把落盘回执里的 message id 贴回气泡（M5 消息级分叉的锚点）。
 *
 * 匹配方式：从尾部往前找「同角色且还没有 id」的第一条。不能按下标定位——落盘是
 * 异步的，这期间用户可能已经发了下一轮，下标早就漂了；文本也参与匹配是最后一道
 * 保险（同角色连续两条时不会贴错）。
 */
function attachMessageId(role: 'user' | 'assistant', text: string, messageId: string): void {
  const bubbles = [...state.bubbles]
  for (let index = bubbles.length - 1; index >= 0; index -= 1) {
    const bubble = bubbles[index]
    if (bubble === undefined) continue
    if (bubble.role !== role || (bubble.messageId ?? null) !== null) continue
    if (bubble.text !== text) continue
    bubbles[index] = { ...bubble, messageId }
    setState({ bubbles })
    return
  }
}

/** 更新时间线里的某次运行头。 */
function patchRunBubble(runId: string, patch: Partial<ChatBubble>): void {
  setState({
    bubbles: state.bubbles.map((bubble) =>
      bubble.kind === 'run' && bubble.runId === runId ? { ...bubble, ...patch } : bubble
    )
  })
}

/** 更新时间线里的某张工具卡片。 */
function patchToolBubble(callId: string, patch: Partial<ChatToolView>): void {
  setState({
    bubbles: state.bubbles.map((bubble) =>
      bubble.kind === 'tool' && bubble.tool?.callId === callId
        ? { ...bubble, tool: { ...bubble.tool, ...patch } }
        : bubble
    )
  })
}

/**
 * 把 Agent 事件折进对话时间线（M9 P0-08）。
 *
 * Agent 运行与普通对话共用 `bubbles`：一条运行头 + 若干工具卡 + 收尾摘要。
 * 历史回放由 `session-store` 从库里的 assistant.tool_calls / role=tool 还原；
 * 这里是实时路径，两个来源共用同一个渲染结构。
 */
export function handleAgentTimeline(event: AiEvent): void {
  const { method, params } = event

  if (method === Methods.event.agentStarted) {
    const started = params as AgentStartedEvent
    if (state.bubbles.some((bubble) => bubble.kind === 'run' && bubble.runId === started.run_id)) {
      return
    }
    setState({
      bubbles: [
        ...state.bubbles,
        {
          role: 'assistant',
          kind: 'run',
          text: started.goal,
          status: 'streaming',
          note: null,
          agentId: started.agent_id,
          runId: started.run_id,
          phase: null,
          steps: 0
        }
      ]
    })
    return
  }

  if (method === Methods.event.agentStep) {
    const step = params as AgentStepEvent
    const run = state.bubbles.find(
      (bubble) => bubble.kind === 'run' && bubble.runId === step.run_id
    )
    if (!run) return
    patchRunBubble(step.run_id, {
      phase: step.phase,
      steps: Math.max(run.steps ?? 0, step.step)
    })
    return
  }

  if (method === Methods.event.agentToolCall) {
    const call = params as AgentToolCallEvent
    setState({
      bubbles: [
        ...state.bubbles,
        {
          role: 'assistant',
          kind: 'tool',
          text: '',
          status: 'streaming',
          note: null,
          agentId: null,
          runId: call.run_id,
          tool: {
            callId: call.call_id,
            tool: call.tool,
            args: call.args,
            risk: call.risk,
            status: 'running',
            summary: null,
            durationMs: null,
            code: null
          }
        }
      ]
    })
    return
  }

  if (method === Methods.event.agentToolResult) {
    const result = params as AgentToolResultEvent
    patchToolBubble(result.call_id, {
      status: result.ok ? 'ok' : 'error',
      summary: result.summary,
      durationMs: result.duration_ms,
      code: result.code
    })
    return
  }

  if (method === Methods.event.agentFinished) {
    const done = params as AgentFinishedEvent
    const run = state.bubbles.find(
      (bubble) => bubble.kind === 'run' && bubble.runId === done.run_id
    )
    if (!run) return
    patchRunBubble(done.run_id, {
      status: done.status === 'completed' ? 'done' : 'error',
      phase: null,
      steps: done.steps
    })
    const summary = done.summary?.trim() ?? ''
    if (summary.length > 0) {
      setState({
        bubbles: [
          ...state.bubbles,
          {
            role: 'assistant',
            kind: 'message',
            text: summary,
            status: 'done',
            note: null,
            agentId: run.agentId ?? null,
            runId: done.run_id
          }
        ]
      })
    }
  }
}

/** 处理一条主进程转发的 M2 事件。导出以便单测直接驱动。 */
export function handleAiEvent(event: AiEvent): void {
  const { method, params } = event

  if (method === Methods.event.providerChanged) {
    void refreshProviders()
    return
  }

  // M4：`agent.*` 全家交给 agent 状态那一侧（运行表 + 待裁决队列）。放在这里分流的
  // 理由是**订阅只有一条**——`initAi()` 在进程启动时订阅一次并常驻，Agent 面板
  // 与对话面板各自订阅会得到两倍的 `window.aiide` 监听器，事件也就发两份。
  if (method.startsWith('agent.')) {
    handleAgentTimeline(event)
    handleAgentEvent(event)
    return
  }

  if (!method.startsWith('llm.')) return

  const payload = params as { stream_id?: string }
  // 只认当前这条流：被取消/过期的流不能往新对话里灌字。`state.streamId` 为 null
  // 表示「此刻没有在途的流」，那么带 stream_id 的事件一律丢弃（慢一步的 `llm.delta`
  // 可能在 `llm.finished` 之后才到，放进来会污染上一条气泡）。
  if (payload?.stream_id && payload.stream_id !== state.streamId) return

  switch (method) {
    case Methods.event.llmStarted: {
      const started = params as LlmStartedEvent
      setState({ streamId: started.stream_id, streaming: true, hint: null })
      return
    }
    case Methods.event.llmDelta: {
      const delta = params as LlmDeltaEvent
      setState({
        bubbles: patchLastAssistant((bubble) => ({ ...bubble, text: bubble.text + delta.text }))
      })
      return
    }
    case Methods.event.llmUsage: {
      const usage = params as LlmUsageEvent
      setState({
        usage: { promptTokens: usage.prompt_tokens, completionTokens: usage.completion_tokens }
      })
      return
    }
    case Methods.event.llmFinished: {
      const finished = params as LlmFinishedEvent
      setState({
        streaming: false,
        streamId: null,
        finishReason: finished.finish_reason,
        bubbles: patchLastAssistant((bubble) => ({ ...bubble, status: 'done' }))
      })
      // M5：这一轮收口了，把正文落盘（含上游用量）。空正文不写——纯空回复入库
      // 只会让历史里多一个空气泡。
      persistLastAssistant()
      return
    }
    case Methods.event.llmError: {
      const failure = params as LlmErrorEvent
      const hint = hintForErrorCode(failure.code)
      const text = hint.length > 0 ? hint : failure.message
      setState({
        streaming: false,
        streamId: null,
        hint: text,
        bubbles: patchLastAssistant((bubble) => ({ ...bubble, status: 'error', note: text }))
      })
      return
    }
    default:
      // `llm.reasoning` / `llm.tool_call` 暂不呈现（M2 不做推理与工具面板）。
      return
  }
}

let unsubscribe: (() => void) | null = null

/**
 * 订阅主进程事件并拉一次初值。
 *
 * 这里**总是**先退订再重订：`window.aiide` 可能在「内核重启 / 页面重载 / 测试里换了
 * 桩」之后指向另一份 preload，只靠 `unsubscribe` 是否为空做幂等，会让守卫在事件源
 * 换过之后误判「已经订阅过了」，于是新数据源的事件全丢——表现就是对话一直停在
 * 「生成中」，正文一个字也不进来。
 */
export function initAi(): void {
  disposeAi()
  unsubscribe = window.aiide.onAiEvent(handleAiEvent)
  void window.aiide
    .getCredentialStatus()
    .then((credentials) => setState({ credentials }))
    .catch(() => undefined)
  void refreshProviders()
}

export function disposeAi(): void {
  unsubscribe?.()
  unsubscribe = null
}
