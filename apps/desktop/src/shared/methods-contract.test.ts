/**
 * 协议常量的字面量契约测试。
 *
 * `Methods` / `PROTOCOL_VERSION` 这些是**运行时值**，ts-rs 导不出来，只能在
 * TypeScript 侧手工维护。而手工维护的东西会漂移——把 `core.ping` 写成
 * `core.ping ` 或 `core.pings`，类型检查一声不吭，运行时才变成
 * "method not found"。
 *
 * 这里把这些字符串逐字钉死，作为与 Rust `ai_ide_protocol::methods` 的最后一道对齐。
 */

import { describe, expect, it } from 'vitest'

import {
  DECLARED_NOT_IMPLEMENTED_METHODS,
  IMPLEMENTED_METHODS,
  JSONRPC_VERSION,
  Methods,
  PROTOCOL_VERSION
} from '@ai-ide/shared-types'

describe('协议常量', () => {
  it('JSON-RPC 版本为 2.0', () => {
    expect(JSONRPC_VERSION).toBe('2.0')
  })

  it('协议版本为 1.1', () => {
    expect(PROTOCOL_VERSION).toBe('1.1')
  })

  it('方法名与 Rust 侧 methods 模块逐字一致', () => {
    expect({
      hello: Methods.core.hello,
      ping: Methods.core.ping,
      stats: Methods.core.stats,
      shutdown: Methods.core.shutdown,
      cancel: Methods.cancel.request,
      log: Methods.event.log,
      wsOpen: Methods.workspace.open,
      wsClose: Methods.workspace.close,
      wsTree: Methods.workspace.tree,
      wsRead: Methods.workspace.readFile,
      wsWrite: Methods.workspace.writeFile,
      wsCreate: Methods.workspace.create,
      wsRename: Methods.workspace.rename,
      wsDelete: Methods.workspace.delete,
      wsReveal: Methods.workspace.reveal,
      searchFiles: Methods.search.files,
      searchContent: Methods.search.content,
      searchSymbols: Methods.search.symbols,
      providerUpsert: Methods.provider.upsert,
      providerList: Methods.provider.list,
      providerDelete: Methods.provider.delete,
      providerTest: Methods.provider.test,
      modelUpsert: Methods.model.upsert,
      modelList: Methods.model.list,
      modelDelete: Methods.model.delete,
      llmChatStream: Methods.llm.chatStream,
      llmCancel: Methods.llm.cancel,
      llmListModels: Methods.llm.listModels,
      llmCountTokens: Methods.llm.countTokens,
      agentStart: Methods.agent.start,
      agentStop: Methods.agent.stop,
      agentDecide: Methods.agent.decide,
      agentList: Methods.agent.list,
      agentGet: Methods.agent.get,
      agentSend: Methods.agent.send,
      sessionCreate: Methods.session.create,
      sessionList: Methods.session.list,
      sessionGet: Methods.session.get,
      sessionUpdate: Methods.session.update,
      sessionDelete: Methods.session.delete,
      sessionAppendMessage: Methods.session.appendMessage,
      sessionMessages: Methods.session.messages,
      sessionExport: Methods.session.export,
      sessionFork: Methods.session.fork,
      checkpointCreate: Methods.checkpoint.create,
      checkpointList: Methods.checkpoint.list,
      checkpointRestore: Methods.checkpoint.restore,
      checkpointDelete: Methods.checkpoint.delete,
      permissionList: Methods.permission.list,
      permissionRevoke: Methods.permission.revoke,
      auditList: Methods.audit.list,
      terminalCreate: Methods.terminal.create,
      terminalWrite: Methods.terminal.write,
      terminalResize: Methods.terminal.resize,
      terminalKill: Methods.terminal.kill,
      terminalList: Methods.terminal.list,
      gitStatus: Methods.git.status,
      gitDiff: Methods.git.diff,
      gitStage: Methods.git.stage,
      gitCommit: Methods.git.commit,
      gitBranches: Methods.git.branches,
      mcpServers: Methods.mcp.servers,
      mcpConnect: Methods.mcp.connect,
      mcpDisconnect: Methods.mcp.disconnect,
      mcpTools: Methods.mcp.tools,
      mcpCall: Methods.mcp.call,
      pluginList: Methods.plugin.list,
      pluginStatus: Methods.plugin.status,
      pluginInstall: Methods.plugin.install,
      pluginUninstall: Methods.plugin.uninstall,
      pluginLoad: Methods.plugin.load,
      pluginLoadMany: Methods.plugin.loadMany,
      pluginUnload: Methods.plugin.unload,
      pluginReload: Methods.plugin.reload,
      pluginCall: Methods.plugin.call,
      pluginCommand: Methods.plugin.command,
      pluginGrant: Methods.plugin.grant,
      pluginRevoke: Methods.plugin.revoke,
      lspStart: Methods.lsp.start,
      lspStop: Methods.lsp.stop,
      lspServers: Methods.lsp.servers,
      lspRequest: Methods.lsp.request,
      lspSync: Methods.lsp.sync,
      wsChanged: Methods.event.workspaceChanged,
      wsIndexed: Methods.event.workspaceIndexed,
      providerChanged: Methods.event.providerChanged,
      llmStarted: Methods.event.llmStarted,
      llmDelta: Methods.event.llmDelta,
      llmReasoning: Methods.event.llmReasoning,
      llmToolCall: Methods.event.llmToolCall,
      llmUsage: Methods.event.llmUsage,
      llmFinished: Methods.event.llmFinished,
      llmError: Methods.event.llmError,
      agentApprovalRequired: Methods.event.agentApprovalRequired,
      agentFinished: Methods.event.agentFinished,
      agentStarted: Methods.event.agentStarted,
      agentStep: Methods.event.agentStep,
      agentToolCall: Methods.event.agentToolCall,
      agentToolResult: Methods.event.agentToolResult,
      terminalData: Methods.event.terminalData,
      terminalExit: Methods.event.terminalExit,
      lspDiagnostics: Methods.event.lspDiagnostics
    }).toEqual({
      hello: 'core.hello',
      ping: 'core.ping',
      stats: 'core.stats',
      shutdown: 'core.shutdown',
      cancel: '$/cancelRequest',
      log: 'core.log',
      wsOpen: 'workspace.open',
      wsClose: 'workspace.close',
      wsTree: 'workspace.tree',
      wsRead: 'workspace.read_file',
      wsWrite: 'workspace.write_file',
      wsCreate: 'workspace.create',
      wsRename: 'workspace.rename',
      wsDelete: 'workspace.delete',
      wsReveal: 'workspace.reveal',
      searchFiles: 'search.files',
      searchContent: 'search.content',
      searchSymbols: 'search.symbols',
      providerUpsert: 'provider.upsert',
      providerList: 'provider.list',
      providerDelete: 'provider.delete',
      providerTest: 'provider.test',
      modelUpsert: 'model.upsert',
      modelList: 'model.list',
      modelDelete: 'model.delete',
      llmChatStream: 'llm.chat_stream',
      llmCancel: 'llm.cancel',
      llmListModels: 'llm.list_models',
      llmCountTokens: 'llm.count_tokens',
      agentStart: 'agent.start',
      agentStop: 'agent.stop',
      agentDecide: 'agent.decide',
      agentList: 'agent.list',
      agentGet: 'agent.get',
      agentSend: 'agent.send',
      sessionCreate: 'session.create',
      sessionList: 'session.list',
      sessionGet: 'session.get',
      sessionUpdate: 'session.update',
      sessionDelete: 'session.delete',
      sessionAppendMessage: 'session.append_message',
      sessionMessages: 'session.messages',
      sessionExport: 'session.export',
      sessionFork: 'session.fork',
      checkpointCreate: 'checkpoint.create',
      checkpointList: 'checkpoint.list',
      checkpointRestore: 'checkpoint.restore',
      checkpointDelete: 'checkpoint.delete',
      permissionList: 'permission.list',
      permissionRevoke: 'permission.revoke',
      auditList: 'audit.list',
      terminalCreate: 'terminal.create',
      terminalWrite: 'terminal.write',
      terminalResize: 'terminal.resize',
      terminalKill: 'terminal.kill',
      terminalList: 'terminal.list',
      gitStatus: 'git.status',
      gitDiff: 'git.diff',
      gitStage: 'git.stage',
      gitCommit: 'git.commit',
      gitBranches: 'git.branches',
      mcpServers: 'mcp.servers',
      mcpConnect: 'mcp.connect',
      mcpDisconnect: 'mcp.disconnect',
      mcpTools: 'mcp.tools',
      mcpCall: 'mcp.call',
      pluginList: 'plugin.list',
      pluginStatus: 'plugin.status',
      pluginInstall: 'plugin.install',
      pluginUninstall: 'plugin.uninstall',
      pluginLoad: 'plugin.load',
      pluginLoadMany: 'plugin.load_many',
      pluginUnload: 'plugin.unload',
      pluginReload: 'plugin.reload',
      pluginCall: 'plugin.call',
      pluginCommand: 'plugin.command',
      pluginGrant: 'plugin.grant',
      pluginRevoke: 'plugin.revoke',
      lspStart: 'lsp.start',
      lspStop: 'lsp.stop',
      lspServers: 'lsp.servers',
      lspRequest: 'lsp.request',
      lspSync: 'lsp.sync',
      wsChanged: 'workspace.changed',
      wsIndexed: 'workspace.indexed',
      providerChanged: 'provider.changed',
      llmStarted: 'llm.started',
      llmDelta: 'llm.delta',
      llmReasoning: 'llm.reasoning',
      llmToolCall: 'llm.tool_call',
      llmUsage: 'llm.usage',
      llmFinished: 'llm.finished',
      llmError: 'llm.error',
      agentApprovalRequired: 'agent.approval_required',
      agentFinished: 'agent.finished',
      agentStarted: 'agent.started',
      agentStep: 'agent.step',
      agentToolCall: 'agent.tool_call',
      agentToolResult: 'agent.tool_result',
      terminalData: 'terminal.data',
      terminalExit: 'terminal.exit',
      lspDiagnostics: 'lsp.diagnostics'
    })
  })

  /*
   * docs/24 §7.3 第 4 刀：`plugin.view` 与另外三条同属「宿主内部通道」——
   * 不参与 `methods::event` 握手，但同样是跨进程字面量，一样会拼错。
   * 这里单独钉一组，四条一起比，谁改成驼峰或漏个下划线都会红。
   */
  it('插件内部通道与 Rust events 常量逐字一致', () => {
    expect({
      log: Methods.event.pluginLog,
      progress: Methods.event.pluginProgress,
      stateChanged: Methods.event.pluginStateChanged,
      view: Methods.event.pluginView
    }).toEqual({
      log: 'plugin.log',
      progress: 'plugin.progress',
      stateChanged: 'plugin.state_changed',
      view: 'plugin.view'
    })
  })

  it('已实现方法清单与 Rust IMPLEMENTED 一致', () => {
    expect([...IMPLEMENTED_METHODS]).toEqual([
      'core.hello',
      'core.ping',
      'core.stats',
      'core.shutdown',
      '$/cancelRequest',
      'workspace.open',
      'workspace.close',
      'workspace.tree',
      'workspace.read_file',
      'workspace.write_file',
      'workspace.create',
      'workspace.rename',
      'workspace.delete',
      'workspace.reveal',
      'search.files',
      'search.content',
      'search.symbols',
      'provider.upsert',
      'provider.list',
      'provider.delete',
      'provider.test',
      'model.upsert',
      'model.list',
      'model.delete',
      'llm.chat_stream',
      'llm.cancel',
      'llm.list_models',
      'llm.count_tokens',
      'inline_edit.propose',
      'agent.start',
      'agent.stop',
      'agent.decide',
      'agent.list',
      'agent.get',
      'agent.send',
      'session.create',
      'session.list',
      'session.get',
      'session.update',
      'session.delete',
      'session.append_message',
      'session.messages',
      'session.export',
      'session.fork',
      // 缺口第六批：消息级全文检索（crates/store 用 instr 子串匹配，dispatch 已接线）。
      'session.search_messages',
      'checkpoint.create',
      'checkpoint.list',
      'checkpoint.restore',
      'checkpoint.delete',
      'permission.list',
      'permission.revoke',
      'audit.list',
      // M6 切片一：终端会话（PTY 在 crates/terminal，dispatch 已接线）。
      'terminal.create',
      'terminal.write',
      'terminal.resize',
      'terminal.kill',
      'terminal.list',
      // M6 切片三：工作区 Git（crates/git，dispatch 已接线）。
      'git.status',
      'git.diff',
      'git.stage',
      'git.commit',
      'git.branches',
      // M6 切片四（缺口第二批）：分支切换 / 远端同步 / stash 五项。
      'git.checkout',
      'git.fetch',
      'git.pull',
      'git.push',
      'git.stash',
      'git.stash_list',
      'git.stash_pop',
      'git.stash_apply',
      'git.stash_drop',
      // 缺口第四、五批：单 hunk 暂存两项 + 冲突按侧解决四项里剩下的两项。
      'git.stage_hunk',
      'git.unstage_hunk',
      'git.conflict_read',
      'git.conflict_resolve',
      'mcp.servers',
      'mcp.connect',
      'mcp.disconnect',
      'mcp.tools',
      'mcp.call',
      // M7 切片三：MCP 配置面三条（crates/core dispatch 已接线，写回 mcp.json）。
      'mcp.config_get',
      'mcp.config_upsert',
      'mcp.config_remove',
      // 插件系统 P0：10 个方法能路由（dispatch 有分支），但统一回 6101。
      // 能力清单的语义是「可路由」而非「业务已实现」，所以这 10 项必须在内。
      // P5 切片二补第 11 项：plugin.command 已是真实现（命令网关）。
      'plugin.list',
      'plugin.status',
      'plugin.install',
      'plugin.uninstall',
      'plugin.load',
      'plugin.unload',
      'plugin.reload',
      'plugin.call',
      'plugin.command',
      'plugin.grant',
      'plugin.revoke',
      // LSP 切片二：语言服务五项接线完成（crates/core/src/lsp_api.rs）。
      'lsp.start',
      'lsp.stop',
      'lsp.servers',
      'lsp.request',
      'lsp.sync',
      'plugin.load_many'
    ])
  })

  it('未接线清单为空，且与已实现清单互斥', () => {
    // `lsp.*` 曾在声明表里待过一片（协议先行、dispatch 后接），接线后整组挪进
    // IMPLEMENTED：声明表恢复为空才是常态。若这里非空，说明有人加了协议方法却忘了接线。
    expect([...DECLARED_NOT_IMPLEMENTED_METHODS]).toEqual([])
    // 能力数 74 → 79：lsp 五项进清单；79 → 80：P5 切片八补 plugin.load_many；
    // 80 → 89：缺口第二批补 Git 深化（checkout / fetch / pull / push / stash 五项）；
    // 89 → 93：缺口第四、五批补单 hunk 暂存两项与冲突按侧解决两项；
    // 94 → 97：M7 切片三补 MCP 配置面三条（config_get / config_upsert / config_remove）。
    // 98 → 100：M9 P1-06 补 agent.get / agent.send。
    expect(IMPLEMENTED_METHODS).toHaveLength(100)
    for (const method of DECLARED_NOT_IMPLEMENTED_METHODS) {
      // 虚报能力会让外壳照单调进一片 -32601，互斥关系必须钉死。
      expect(IMPLEMENTED_METHODS as readonly string[]).not.toContain(method)
    }
  })
})
