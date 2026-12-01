/** 应用外壳：标题栏 + 活动栏 + 侧栏 + 编辑器区 + 状态栏。 */

import { useEffect, useState } from 'react'

import type { CoreStatus } from '../../shared/ipc'
import { disposeAi, initAi } from './ai-store'
import { initAgents } from './agent-store'
import { ActivityBar } from './components/ActivityBar'
import { ApprovalOverlay } from './components/ApprovalOverlay'
import { AiPanel } from './components/AiPanel'
import { CheckpointPanel } from './components/CheckpointPanel'
import { CodeEditor } from './components/CodeEditor'
import { CommandPalette } from './components/CommandPalette'
import { EditorTabs } from './components/EditorTabs'
import { FileTree } from './components/FileTree'
import { GitPanel } from './components/GitPanel'
import { InlineEditOverlay } from './components/InlineEditOverlay'
import { LspBridge } from './components/LspBridge'
import { McpPanel } from './components/McpPanel'
import { PermissionPanel } from './components/PermissionPanel'
import { PluginPanel } from './components/PluginPanel'
import { SearchPanel } from './components/SearchPanel'
import { StatusBar } from './components/StatusBar'
import { SymbolPicker } from './components/SymbolPicker'
import { PluginActivityPanel } from './components/PluginActivityPanel'
import { TerminalPanel } from './components/TerminalPanel'
import { initCheckpoints } from './checkpoint-store'
import { togglePalette } from './command-palette-store'
import { initGit } from './git-store'
import { openInlineEdit } from './inline-edit-store'
import { initSessions } from './session-store'
import { initCoreLogEvents } from './core-log-store'
import { initPluginActivityEvents } from './plugin-activity-store'
import { initPluginViewEvents } from './plugin-view-store'
import { resolveShortcut } from './shortcuts'
import { toggleSymbolPicker } from './symbol-picker-store'
import { initTerminalEvents, toggleTerminalPanel } from './terminal-store'
import {
  closeWorkspace,
  dismissNotice,
  initWorkspaceEvents,
  pickAndOpenWorkspace,
  refreshTree,
  saveTab,
  setActivity,
  useEditor,
  type ActivityView
} from './store'

/** 侧栏标题：与活动栏一一对应，用表而不是嵌套三元——再加一个视图不该动结构。 */
const SIDEBAR_TITLES: Record<ActivityView, string> = {
  explorer: '资源管理器',
  search: '搜索',
  ai: 'AI',
  git: '源代码管理',
  checkpoints: '检查点',
  permissions: '权限',
  mcp: 'MCP Server',
  plugin: '插件'
}

export function App() {
  const state = useEditor()
  const [core, setCore] = useState<CoreStatus | null>(null)

  // 内核状态 + 工作区事件订阅
  useEffect(() => {
    let alive = true
    void window.aiide.getCoreStatus().then((status) => {
      if (alive) setCore(status)
    })
    const offStatus = window.aiide.onCoreStatus((status) => setCore(status))
    const offWorkspace = initWorkspaceEvents()
    // AI 事件订阅常驻进程级：只在「AI」视图打开时才订阅会漏掉流式事件。
    initAi()
    // M5：会话桥的回调与列表初值也在这里绑一次。必须早于任何一次发送——桥负责
    // 在「第一条消息」落盘前自动建会话，晚绑一帧就会让这一轮对话丢归属。
    initSessions()
    // M9：会话恢复之后再拉运行树，避免拿到「别的会话」的运行。
    void initAgents()
    // 检查点列表同理：有工作区就先拉一次，切到「检查点」视图时看到的就是最新的。
    initCheckpoints()
    // M6：终端输出与退出事件常驻订阅——面板收起时也要收，否则后台跑完的输出
    // 会在下次展开时整段缺失。
    const offTerminal = initTerminalEvents()
    /*
     * P5：插件日志 / 进度 / 状态迁移三条遥测同样常驻订阅。与终端同理——面板收起时
     * 不收，等用户点开「插件活动」就只能看到「从现在开始」的空白，而插件崩溃恰恰
     * 是发生在你没看着面板的时候。
     */
    const offPluginActivity = initPluginActivityEvents()
    /*
     * docs/24 §7.3 第 4 刀：插件视图刷新（`plugin:view`）也常驻。面板收起时插件
     * 照样会推刷新，等展开再订阅只会让用户第一眼看到旧内容；事件只带三个标识，
     * 真正取数仍走 `plugin.call`。
     */
    const offPluginView = initPluginViewEvents()
    /*
     * P5 切片八：内核日志（stderr + `core.log` 通知）同样常驻。这条订阅必须
     * 最早挂上——内核启动失败的那几行恰好落在窗口刚建好的瞬间，晚一步订阅，
     * 用户点开状态栏只会看到一句 `failed`，上下文全在磁盘里。
     */
    const offCoreLog = initCoreLogEvents()
    // M6：Git 状态是「工作区内容」的视图——`git.*` 没有自己的事件，靠 `workspace.changed`
    // 去抖后重拉。订阅常驻，这样活动栏角标在别的视图里也能实时对上。
    const offGit = initGit()
    return () => {
      alive = false
      offStatus()
      offWorkspace()
      offTerminal()
      offPluginActivity()
      offPluginView()
      offCoreLog()
      offGit()
      disposeAi()
    }
  }, [])

  // 窗口级快捷键：解析落在 `shortcuts.ts`（纯函数，单测覆盖），这里只做分发。
  // 顺序敏感的 `Ctrl+Shift+P` / `Ctrl+P`、`Ctrl+Shift+...` 都在那边判完，避免这段
  // if/else 越加越长以后被后来的组合键吃掉。
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent): void => {
      const action = resolveShortcut(event)
      if (action === null) return
      event.preventDefault()
      switch (action) {
        case 'save':
          void saveTab()
          break
        case 'command-palette':
          togglePalette()
          break
        case 'search':
          setActivity('search')
          break
        case 'explorer':
          setActivity('explorer')
          break
        case 'terminal':
          void toggleTerminalPanel()
          break
        case 'symbols':
          // Ctrl+T：转到符号（`search.symbols` 的浮层入口，与命令面板里的同名命令同源）。
          toggleSymbolPicker()
          break
        case 'inline-edit':
          // Ctrl+K：内联编辑。不判「有没有选区」——那件事由 `openInlineEdit` 做，
          // 无选区时它只发提示，不会吞掉按键去干别的。
          openInlineEdit()
          break
      }
    }
    window.addEventListener('keydown', onKeyDown)
    return () => window.removeEventListener('keydown', onKeyDown)
  }, [])

  const hasWorkspace = state.workspace !== null

  return (
    <div className="app">
      <header className="titlebar">
        <span className="titlebar__title">{state.workspace?.name ?? 'AI IDE'}</span>
        <span className="titlebar__root" title={state.workspace?.root ?? ''}>
          {state.workspace?.root ?? '未打开工作区'}
        </span>
        <div className="titlebar__actions">
          <button
            type="button"
            className="btn"
            disabled={state.opening}
            onClick={() => void pickAndOpenWorkspace()}
          >
            打开目录
          </button>
          <button
            type="button"
            className="btn"
            disabled={!hasWorkspace}
            onClick={() => void refreshTree()}
          >
            刷新
          </button>
          <button
            type="button"
            className="btn"
            disabled={!state.activePath}
            onClick={() => void saveTab()}
          >
            保存
          </button>
          <button
            type="button"
            className="btn"
            disabled={!hasWorkspace}
            onClick={() => void closeWorkspace()}
          >
            关闭
          </button>
        </div>
      </header>

      <div className="body">
        <ActivityBar />

        <aside className="sidebar">
          <div className="sidebar__header">{SIDEBAR_TITLES[state.activity]}</div>
          {state.workspaceError &&
            state.activity !== 'ai' &&
            state.activity !== 'git' &&
            state.activity !== 'checkpoints' &&
            state.activity !== 'permissions' &&
            // MCP 的 Server 清单来自配置文件、不依赖工作区，没有工作区时照样能用。
            state.activity !== 'mcp' &&
            // 插件清单同理：装在用户数据目录、按绝对路径安装，与工作区无关。
            state.activity !== 'plugin' && (
              <p className="panel__error">{state.workspaceError}</p>
            )}
          {state.activity === 'explorer' ? (
            hasWorkspace ? <FileTree /> : <p className="panel__hint">尚未打开工作区</p>
          ) : state.activity === 'search' ? (
            <SearchPanel />
          ) : state.activity === 'git' ? (
            <GitPanel />
          ) : state.activity === 'checkpoints' ? (
            <CheckpointPanel />
          ) : state.activity === 'permissions' ? (
            <PermissionPanel />
          ) : state.activity === 'mcp' ? (
            <McpPanel />
          ) : state.activity === 'plugin' ? (
            <PluginPanel />
          ) : (
            <AiPanel />
          )}
        </aside>

        <main className="editor-area">
          {hasWorkspace ? (
            <>
              <EditorTabs />
              <CodeEditor />
              <LspBridge />
            </>
          ) : (
            <div className="welcome">
              <h1>AI IDE</h1>
              <p>打开一个目录作为工作区，开始编辑。</p>
              <button
                type="button"
                className="btn btn--primary"
                disabled={state.opening}
                onClick={() => void pickAndOpenWorkspace()}
              >
                {state.opening ? '打开中…' : '打开目录…'}
              </button>
              {state.workspaceError && <p className="panel__error">{state.workspaceError}</p>}
            </div>
          )}
        </main>
      </div>

      {/* M6：终端是底部面板，横跨整个外壳（在 body 之外），不挤占侧栏与编辑器。 */}
      <TerminalPanel />

      {/*
        P5：插件活动是右下角的浮层（不是又一条底部横条）——它跟「插件」侧栏视图
        一起看，压在底条上会把终端挤走；侧栏里点「活动」开，收起不影响插件面板。
      */}
      <PluginActivityPanel />

      {/* P5：全局命令面板是浮层，放在 body 之外、notice 之前——浮层要压住所有面板。 */}
      <CommandPalette />

      {/*
        P5 切片二：运行之外的审批浮层（插件命令 / 插件写盘）。必须排在命令面板
        **之后**，z-index 也更高——最常见的路径就是「在命令面板里回车」，那张卡
        得压住面板本身，否则用户看不见它、命令只会等到超时。
      */}
      <ApprovalOverlay />

      {/* 切片二：Ctrl+T 的「转到符号」浮层，与命令面板同一个层级、同样的遮罩。 */}
      <SymbolPicker />

      {/* 切片三：Ctrl+K 的内联编辑浮层（指令输入 → diff 预览 → 接受/拒绝）。 */}
      <InlineEditOverlay />

      {state.notice && (
        <div className={`notice notice--${state.notice.kind}`} onClick={dismissNotice} role="alert">
          {state.notice.text}
          <span className="notice__hint">点击关闭</span>
        </div>
      )}

      <StatusBar core={core} />
    </div>
  )
}
