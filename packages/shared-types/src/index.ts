/**
 * 协议类型的唯一入口。
 *
 * `generated/` 下的文件由 Rust 侧 `crates/protocol` 通过 `ts-rs` 自动导出：
 *
 * ```bash
 * pnpm types:gen        # 等价于 cargo test -p ai-ide-protocol export_bindings
 * ```
 *
 * **禁止手工修改 `generated/` 下的任何文件**——它们是构建产物，
 * 下次导出会被覆盖。要改类型，改 `crates/protocol/src/**`。
 *
 * 新增可导出类型时，除在 Rust 侧加 `#[ts(export)]` 外，
 * 还需在下方的 re-export 列表里补一行。
 */

// ---- 帧与错误 ----
export type { ErrorCode } from "./generated/ErrorCode";
export type { SkillInfo } from "./generated/SkillInfo";
export type { SkillDetail } from "./generated/SkillDetail";
export type { SkillGetParams } from "./generated/SkillGetParams";
export type { SkillListResult } from "./generated/SkillListResult";
export type { GoalView } from "./generated/GoalView";
export type { GoalCreateParams } from "./generated/GoalCreateParams";
export type { GoalListParams } from "./generated/GoalListParams";
export type { GoalListResult } from "./generated/GoalListResult";
export type { GoalUpdateParams } from "./generated/GoalUpdateParams";
export type { BackgroundStats } from "./generated/BackgroundStats";
export type { ScheduleView } from "./generated/ScheduleView";
export type { ScheduleCreateParams } from "./generated/ScheduleCreateParams";
export type { ScheduleListParams } from "./generated/ScheduleListParams";
export type { ScheduleListResult } from "./generated/ScheduleListResult";
export type { ScheduleUpdateParams } from "./generated/ScheduleUpdateParams";
export type { ScheduleDeleteParams } from "./generated/ScheduleDeleteParams";
export type { ScheduleDeleteResult } from "./generated/ScheduleDeleteResult";
export type { MergeBranchParams } from "./generated/MergeBranchParams";
export type { MergeBranchResult } from "./generated/MergeBranchResult";
export type { MergeAbortParams } from "./generated/MergeAbortParams";
export type { MergeAbortResult } from "./generated/MergeAbortResult";
export type { GitDiffBranchParams } from "./generated/GitDiffBranchParams";
export type { GitChangesetFile } from "./generated/GitChangesetFile";
export type { GitChangesetParams } from "./generated/GitChangesetParams";
export type { GitChangesetResult } from "./generated/GitChangesetResult";
export type { GitChangesetRun } from "./generated/GitChangesetRun";
export type { GoalChangesetParams } from "./generated/GoalChangesetParams";
export type { ErrorObject } from "./generated/ErrorObject";
export type { ProtocolVersion } from "./generated/ProtocolVersion";
export type { Request } from "./generated/Request";
export type { Notification } from "./generated/Notification";
export type { Response } from "./generated/Response";
export type { ErrorResponse } from "./generated/ErrorResponse";

// ---- core.* 方法 ----
export type { HelloParams } from "./generated/HelloParams";
export type { HelloResult } from "./generated/HelloResult";
export type { PingParams } from "./generated/PingParams";
export type { PingResult } from "./generated/PingResult";
export type { StatsParams } from "./generated/StatsParams";
export type { StatsResult } from "./generated/StatsResult";
export type { ShutdownParams } from "./generated/ShutdownParams";
export type { ShutdownResult } from "./generated/ShutdownResult";
export type { CancelParams } from "./generated/CancelParams";
export type { LogLevel } from "./generated/LogLevel";
export type { LogEvent } from "./generated/LogEvent";

// ---- workspace.* 方法（M1）----
export type { WorkspaceOpenParams } from "./generated/WorkspaceOpenParams";
export type { WorkspaceStats } from "./generated/WorkspaceStats";
export type { WorkspaceOpenResult } from "./generated/WorkspaceOpenResult";
export type { WorkspaceIndexedEvent } from "./generated/WorkspaceIndexedEvent";
export type { WorkspaceCloseParams } from "./generated/WorkspaceCloseParams";
export type { OkResult } from "./generated/OkResult";
export type { EntryKind } from "./generated/EntryKind";
export type { TreeEntry } from "./generated/TreeEntry";
export type { WorkspaceTreeParams } from "./generated/WorkspaceTreeParams";
export type { WorkspaceTreeResult } from "./generated/WorkspaceTreeResult";
export type { Eol } from "./generated/Eol";
export type { WorkspaceReadFileParams } from "./generated/WorkspaceReadFileParams";
export type { WorkspaceReadFileResult } from "./generated/WorkspaceReadFileResult";
export type { WorkspaceWriteFileParams } from "./generated/WorkspaceWriteFileParams";
export type { WorkspaceWriteFileResult } from "./generated/WorkspaceWriteFileResult";
export type { CreateKind } from "./generated/CreateKind";
export type { WorkspaceCreateParams } from "./generated/WorkspaceCreateParams";
export type { WorkspaceRenameParams } from "./generated/WorkspaceRenameParams";
export type { WorkspaceDeleteParams } from "./generated/WorkspaceDeleteParams";
export type { WorkspaceDeleteResult } from "./generated/WorkspaceDeleteResult";
export type { WorkspaceRevealParams } from "./generated/WorkspaceRevealParams";
export type { PathChangeKind } from "./generated/PathChangeKind";
export type { PathChange } from "./generated/PathChange";
export type { WorkspaceChangedEvent } from "./generated/WorkspaceChangedEvent";

// ---- search.* 方法（M1）----
export type { SearchFilesParams } from "./generated/SearchFilesParams";
export type { FileMatch } from "./generated/FileMatch";
export type { SearchFilesResult } from "./generated/SearchFilesResult";
export type { SearchContentParams } from "./generated/SearchContentParams";
export type { ContentMatch } from "./generated/ContentMatch";
export type { SearchContentResult } from "./generated/SearchContentResult";
// M3 切片一：符号检索（`search.symbols`）的请求 / 响应与符号视图类型。
export type { SearchSymbolsParams } from "./generated/SearchSymbolsParams";
export type { SearchSymbolsResult } from "./generated/SearchSymbolsResult";
export type { SymbolKind } from "./generated/SymbolKind";
export type { SymbolRange } from "./generated/SymbolRange";
export type { Symbol } from "./generated/Symbol";

// ---- provider.* 方法（M2）----
export type { ProviderChangedEvent } from "./generated/ProviderChangedEvent";
export type { ProviderDeleteParams } from "./generated/ProviderDeleteParams";
export type { ProviderListParams } from "./generated/ProviderListParams";
export type { ProviderListResult } from "./generated/ProviderListResult";
export type { ProviderProtocol } from "./generated/ProviderProtocol";
export type { ProviderTestOverride } from "./generated/ProviderTestOverride";
export type { ProviderTestParams } from "./generated/ProviderTestParams";
export type { ProviderTestResult } from "./generated/ProviderTestResult";
export type { ProviderUpsertParams } from "./generated/ProviderUpsertParams";
export type { ProviderUpsertResult } from "./generated/ProviderUpsertResult";
export type { ProviderView } from "./generated/ProviderView";

// ---- model.* 方法（M2）----
export type { ModelCaps } from "./generated/ModelCaps";
export type { ModelDefaultParams } from "./generated/ModelDefaultParams";
export type { ModelDeleteParams } from "./generated/ModelDeleteParams";
export type { ModelInfo } from "./generated/ModelInfo";
export type { ModelListParams } from "./generated/ModelListParams";
export type { ModelListResult } from "./generated/ModelListResult";
export type { ModelRef } from "./generated/ModelRef";
export type { ModelUpsertParams } from "./generated/ModelUpsertParams";
export type { ModelUpsertResult } from "./generated/ModelUpsertResult";
export type { ModelView } from "./generated/ModelView";

// ---- llm.* 方法（M2）----
export type { ChatAttachment } from "./generated/ChatAttachment";
export type { ChatMessage } from "./generated/ChatMessage";
export type { ChatParams } from "./generated/ChatParams";
export type { ChatRole } from "./generated/ChatRole";
export type { ChatToolCall } from "./generated/ChatToolCall";
export type { FinishReason } from "./generated/FinishReason";
export type { LlmCancelParams } from "./generated/LlmCancelParams";
export type { LlmChatStreamParams } from "./generated/LlmChatStreamParams";
export type { LlmChatStreamResult } from "./generated/LlmChatStreamResult";
export type { LlmCountTokensParams } from "./generated/LlmCountTokensParams";
export type { LlmCountTokensResult } from "./generated/LlmCountTokensResult";
export type { LlmDeltaEvent } from "./generated/LlmDeltaEvent";
export type { LlmErrorEvent } from "./generated/LlmErrorEvent";
export type { LlmFinishedEvent } from "./generated/LlmFinishedEvent";
export type { LlmListModelsParams } from "./generated/LlmListModelsParams";
export type { LlmListModelsResult } from "./generated/LlmListModelsResult";
export type { LlmReasoningEvent } from "./generated/LlmReasoningEvent";
export type { LlmStartedEvent } from "./generated/LlmStartedEvent";
export type { LlmToolCallEvent } from "./generated/LlmToolCallEvent";
export type { LlmUsageEvent } from "./generated/LlmUsageEvent";
export type { ToolChoice } from "./generated/ToolChoice";
export type { ToolSpec } from "./generated/ToolSpec";

// ---- inline_edit.* 方法（M3 切片三：选区改写）----
export type { InlineEditProposeParams } from "./generated/InlineEditProposeParams";
export type { InlineEditProposeResult } from "./generated/InlineEditProposeResult";
export type { InlineEditUsage } from "./generated/InlineEditUsage";
export type { TextSelection } from "./generated/TextSelection";

// ---- 上下文引用（M3）----
export type { ChatContext } from "./generated/ChatContext";
export type { CompressOptions } from "./generated/CompressOptions";
export type { CompressStrategy } from "./generated/CompressStrategy";
export type { ContextRef } from "./generated/ContextRef";
export type { ContextRefKind } from "./generated/ContextRefKind";

// ---- lsp.* 方法（语言服务，切片一：协议面先行，内核未接线）----
// 坐标一律 1-based 行列：LSP 原生协议用 0-based，但本协议面给外壳用——两者换算
// 只在内核做一次（`crates/lsp`），外壳与 DTO 都拿 1-based，避免「第一行是 0 还是 1」
// 这类错误在三个进程间反复传播。
export type { LspPosition } from "./generated/LspPosition";
export type { LspRange } from "./generated/LspRange";
export type { LspServerStatus } from "./generated/LspServerStatus";
export type { LspServerInfo } from "./generated/LspServerInfo";
export type { LspStartParams } from "./generated/LspStartParams";
export type { LspStartResult } from "./generated/LspStartResult";
export type { LspStopParams } from "./generated/LspStopParams";
export type { LspStopResult } from "./generated/LspStopResult";
export type { LspServersParams } from "./generated/LspServersParams";
export type { LspServersResult } from "./generated/LspServersResult";
export type { LspRequestMethod } from "./generated/LspRequestMethod";
export type { LspRequestParams } from "./generated/LspRequestParams";
export type { LspRequestResult } from "./generated/LspRequestResult";
export type { LspLocation } from "./generated/LspLocation";
export type { LspHover } from "./generated/LspHover";
export type { LspCompletionItem } from "./generated/LspCompletionItem";
export type { LspCompletionList } from "./generated/LspCompletionList";
export type { LspSyncParams } from "./generated/LspSyncParams";
export type { LspSyncResult } from "./generated/LspSyncResult";
export type { LspDiagnosticSeverity } from "./generated/LspDiagnosticSeverity";
export type { LspDiagnostic } from "./generated/LspDiagnostic";
export type { LspDiagnosticsEvent } from "./generated/LspDiagnosticsEvent";

// ---- agent.* 方法（M4 / M9 P0）----
export type { AgentMode } from "./generated/AgentMode";
export type { AgentRunStatus } from "./generated/AgentRunStatus";
export type { ApprovalDecision } from "./generated/ApprovalDecision";
export type { ApprovalRisk } from "./generated/ApprovalRisk";
export type { AgentPermissionOverride } from "./generated/AgentPermissionOverride";
export type { AgentStartParams } from "./generated/AgentStartParams";
export type { AgentStartResult } from "./generated/AgentStartResult";
export type { AgentStopParams } from "./generated/AgentStopParams";
export type { AgentStopResult } from "./generated/AgentStopResult";
export type { AgentDecideParams } from "./generated/AgentDecideParams";
export type { AgentDecideResult } from "./generated/AgentDecideResult";
export type { AgentApprovalRequiredEvent } from "./generated/AgentApprovalRequiredEvent";
export type { AgentFinishedEvent } from "./generated/AgentFinishedEvent";
export type { AgentArtifact } from "./generated/AgentArtifact";
export type { AgentRunView } from "./generated/AgentRunView";
export type { AgentListParams } from "./generated/AgentListParams";
export type { AgentListResult } from "./generated/AgentListResult";
export type { AgentGetParams } from "./generated/AgentGetParams";
export type { AgentGetResult } from "./generated/AgentGetResult";
export type { AgentSendParams } from "./generated/AgentSendParams";
export type { AgentSendResult } from "./generated/AgentSendResult";
export type { AgentMessageEvent } from "./generated/AgentMessageEvent";
export type { AgentPlanEvent } from "./generated/AgentPlanEvent";
export type { AgentStartedEvent } from "./generated/AgentStartedEvent";
export type { AgentStepPhase } from "./generated/AgentStepPhase";
export type { AgentStepEvent } from "./generated/AgentStepEvent";
export type { AgentToolCallEvent } from "./generated/AgentToolCallEvent";
export type { AgentToolResultEvent } from "./generated/AgentToolResultEvent";
export type { AgentTaskStatus } from "./generated/AgentTaskStatus";
export type { AgentTask } from "./generated/AgentTask";

// ---- session.* 方法（M5）----
export type { SessionView } from "./generated/SessionView";
export type { MessageView } from "./generated/MessageView";
// 消息的 usage 是「上游原始用量，原样保存」，形状由上游决定，故用 ts-rs 导出的
// JSON 值类型而非为它另造结构（造了就得跟着上游字段变而改协议）。
export type { JsonValue } from "./generated/serde_json/JsonValue";
export type { SessionCreateParams } from "./generated/SessionCreateParams";
export type { SessionCreateResult } from "./generated/SessionCreateResult";
export type { SessionListParams } from "./generated/SessionListParams";
export type { SessionListResult } from "./generated/SessionListResult";
export type { SessionGetParams } from "./generated/SessionGetParams";
export type { SessionGetResult } from "./generated/SessionGetResult";
export type { SessionUpdateParams } from "./generated/SessionUpdateParams";
export type { SessionDeleteParams } from "./generated/SessionDeleteParams";
export type { SessionDeleteResult } from "./generated/SessionDeleteResult";
export type { SessionAppendMessageParams } from "./generated/SessionAppendMessageParams";
export type { SessionAppendMessageResult } from "./generated/SessionAppendMessageResult";
export type { SessionMessagesParams } from "./generated/SessionMessagesParams";
export type { SessionMessagesResult } from "./generated/SessionMessagesResult";
export type { SessionExportFormat } from "./generated/SessionExportFormat";
export type { SessionExportParams } from "./generated/SessionExportParams";
export type { SessionExportResult } from "./generated/SessionExportResult";
export type { SessionExportDocument } from "./generated/SessionExportDocument";
export type { SessionForkParams } from "./generated/SessionForkParams";
export type { SessionForkResult } from "./generated/SessionForkResult";
export type { SessionSearchMessagesParams } from "./generated/SessionSearchMessagesParams";
export type { SessionSearchMessagesResult } from "./generated/SessionSearchMessagesResult";
export type { MessageSearchHit } from "./generated/MessageSearchHit";

// ---- checkpoint.* 方法（M5）----
export type { CheckpointView } from "./generated/CheckpointView";
export type { CheckpointFileView } from "./generated/CheckpointFileView";
export type { CheckpointFileKind } from "./generated/CheckpointFileKind";
export type { CheckpointOrigin } from "./generated/CheckpointOrigin";
export type { CheckpointCreateParams } from "./generated/CheckpointCreateParams";
export type { CheckpointCreateResult } from "./generated/CheckpointCreateResult";
export type { CheckpointListParams } from "./generated/CheckpointListParams";
export type { CheckpointListResult } from "./generated/CheckpointListResult";
export type { CheckpointRestoreParams } from "./generated/CheckpointRestoreParams";
export type { CheckpointRestoreResult } from "./generated/CheckpointRestoreResult";
export type { CheckpointRestoreFileView } from "./generated/CheckpointRestoreFileView";
export type { CheckpointRestoreStatus } from "./generated/CheckpointRestoreStatus";
export type { CheckpointDeleteParams } from "./generated/CheckpointDeleteParams";
export type { CheckpointDeleteResult } from "./generated/CheckpointDeleteResult";

// ---- permission.* 方法（M5）----
export type { PermissionRuleView } from "./generated/PermissionRuleView";
export type { PermissionListParams } from "./generated/PermissionListParams";
export type { PermissionListResult } from "./generated/PermissionListResult";
export type { PermissionRevokeParams } from "./generated/PermissionRevokeParams";
export type { PermissionRevokeResult } from "./generated/PermissionRevokeResult";

// ---- audit.* 方法（M5）----
export type { AuditEventView } from "./generated/AuditEventView";
export type { AuditListParams } from "./generated/AuditListParams";
export type { AuditListResult } from "./generated/AuditListResult";

// ---- terminal.* 方法（M6）----
// 终端输出走 `terminal.data` 的单向推送，`data` 是**原始字节的 base64**：
// 控制字符（`\r`、`Ctrl-C`、方向键的 `ESC [ A`）过字符串会在 JSON 转义里丢层，
// 因此协议两侧都以 base64 承载，由渲染侧解码成 `Uint8Array` 再喂给 xterm。
export type { TerminalView } from "./generated/TerminalView";
export type { TerminalCreateParams } from "./generated/TerminalCreateParams";
export type { TerminalCreateResult } from "./generated/TerminalCreateResult";
export type { TerminalWriteParams } from "./generated/TerminalWriteParams";
export type { TerminalWriteResult } from "./generated/TerminalWriteResult";
export type { TerminalResizeParams } from "./generated/TerminalResizeParams";
export type { TerminalResizeResult } from "./generated/TerminalResizeResult";
export type { TerminalKillParams } from "./generated/TerminalKillParams";
export type { TerminalListResult } from "./generated/TerminalListResult";
export type { TerminalDataEvent } from "./generated/TerminalDataEvent";
export type { TerminalExitEvent } from "./generated/TerminalExitEvent";

// ---- git.* 方法（M6 切片三）----
// 变更清单的每一侧都用 git 的两列状态字母（`index` / `worktree`），不合成布尔量：
// 「已暂存的新增 A」与「未暂存的新增 ?」必须分得开，否则 UI 没法决定要不要显示「取消暂存」。
export type { GitStatusParams } from "./generated/GitStatusParams";
export type { GitStatusResult } from "./generated/GitStatusResult";
export type { GitStatusEntry } from "./generated/GitStatusEntry";
export type { GitDiffParams } from "./generated/GitDiffParams";
export type { GitDiffResult } from "./generated/GitDiffResult";
export type { GitStageParams } from "./generated/GitStageParams";
export type { GitStageResult } from "./generated/GitStageResult";
export type { GitCommitParams } from "./generated/GitCommitParams";
export type { GitCommitResult } from "./generated/GitCommitResult";
export type { GitBranchesParams } from "./generated/GitBranchesParams";
export type { GitBranchesResult } from "./generated/GitBranchesResult";
export type { GitBranch } from "./generated/GitBranch";

// ---- git.* 分支切换与远端同步（M6 切片四：checkout / fetch / pull / push）----
//
// `GitCheckoutParams.create` 为真走 `-b`，`start_point` 只在新建时生效；`GitPushParams`
// **没有** `force` 字段，强推只能 `force_with_lease`——外壳必须为它单独做二次确认。
export type { GitCheckoutParams } from "./generated/GitCheckoutParams";
export type { GitCheckoutResult } from "./generated/GitCheckoutResult";
export type { GitFetchParams } from "./generated/GitFetchParams";
export type { GitRefUpdate } from "./generated/GitRefUpdate";
export type { GitFetchResult } from "./generated/GitFetchResult";
export type { GitPullParams } from "./generated/GitPullParams";
export type { GitPullResult } from "./generated/GitPullResult";
export type { GitPushParams } from "./generated/GitPushParams";
export type { GitPushResult } from "./generated/GitPushResult";

// ---- git.* stash（M6 切片四：stash / stash_list / stash_pop / stash_apply / stash_drop）----
//
// `GitStashApplyResult` 只承载**成功**路径：冲突一律是 `7010`（`data.files` + `data.stash_kept`），
// 所以「取出成功」与「取出撞冲突」在外壳上是两套话术，不会混。
export type { GitStashEntry } from "./generated/GitStashEntry";
export type { GitStashParams } from "./generated/GitStashParams";
export type { GitStashResult } from "./generated/GitStashResult";
export type { GitStashListParams } from "./generated/GitStashListParams";
export type { GitStashListResult } from "./generated/GitStashListResult";
export type { GitStashApplyParams } from "./generated/GitStashApplyParams";
export type { GitStashApplyResult } from "./generated/GitStashApplyResult";
export type { GitStashDropParams } from "./generated/GitStashDropParams";
export type { GitStashDropResult } from "./generated/GitStashDropResult";

// ---- git.* 单 hunk 暂存（缺口第四批：stage_hunk / unstage_hunk）----
//
// `GitHunk` 是内核解析 unified diff 后的结构（`\ No newline at end of file`
// 这类标记保留在 `lines` 里，不做二次加工）；`GitFileHunks` 把一个文件的全部
// 块连同 `binary` 一起端出来——二进制文件没有 hunk 可选，内核以 `7012` 拒绝。
// 两个 `*Params` 的定位字段（`path` / `hunk_index` / `expected_header`）语义完全
// 一致：`expected_header` 用于核对「用户看到的那块」与「当前磁盘上的那块」是否
// 还是同一块，漂移即 `7011` 安全失败，绝不猜着暂存。
export type { GitHunk } from "./generated/GitHunk";
export type { GitFileHunks } from "./generated/GitFileHunks";
export type { GitStageHunkParams } from "./generated/GitStageHunkParams";
export type { GitStageHunkResult } from "./generated/GitStageHunkResult";
export type { GitUnstageHunkParams } from "./generated/GitUnstageHunkParams";
export type { GitUnstageHunkResult } from "./generated/GitUnstageHunkResult";
// 合并冲突：`GitConflictBlock` 是块级布局（ours / base / theirs 三段 + 行号区间），
// 读侧返回 `GitConflictReadResult`、解决侧返回 `GitConflictResolveResult`（带剩余冲突列表）。
export type { GitConflictBlock } from "./generated/GitConflictBlock";
export type { GitConflictReadParams } from "./generated/GitConflictReadParams";
export type { GitConflictReadResult } from "./generated/GitConflictReadResult";
export type { GitConflictResolveParams } from "./generated/GitConflictResolveParams";
export type { GitConflictResolveResult } from "./generated/GitConflictResolveResult";
export type { McpServerInfo } from "./generated/McpServerInfo";
export type { McpServersParams } from "./generated/McpServersParams";
export type { McpServersResult } from "./generated/McpServersResult";
export type { McpConnectParams } from "./generated/McpConnectParams";
export type { McpConnectResult } from "./generated/McpConnectResult";
export type { McpDisconnectParams } from "./generated/McpDisconnectParams";
export type { McpDisconnectResult } from "./generated/McpDisconnectResult";
export type { McpToolInfo } from "./generated/McpToolInfo";
export type { McpToolsParams } from "./generated/McpToolsParams";
export type { McpToolsResult } from "./generated/McpToolsResult";
export type { McpCallParams } from "./generated/McpCallParams";
export type { McpCallResult } from "./generated/McpCallResult";
export type { McpContentBlock } from "./generated/McpContentBlock";
export type { McpServerDraft } from "./generated/McpServerDraft";
export type { McpConfigGetParams } from "./generated/McpConfigGetParams";
export type { McpConfigGetResult } from "./generated/McpConfigGetResult";
export type { McpConfigUpsertParams } from "./generated/McpConfigUpsertParams";
export type { McpConfigUpsertResult } from "./generated/McpConfigUpsertResult";
export type { McpConfigRemoveParams } from "./generated/McpConfigRemoveParams";
export type { McpConfigRemoveResult } from "./generated/McpConfigRemoveResult";

// ---- plugin.* 方法（P0 协议骨架）----
export type { PluginState } from "./generated/PluginState";
export type { PluginToolRisk } from "./generated/PluginToolRisk";
export type { PluginSummary } from "./generated/PluginSummary";
export type { PluginToolSummary } from "./generated/PluginToolSummary";
export type { PluginCommandSummary } from "./generated/PluginCommandSummary";
export type { PluginCommandParams } from "./generated/PluginCommandParams";
export type { PluginCommandResult } from "./generated/PluginCommandResult";
export type { PluginListParams } from "./generated/PluginListParams";
export type { PluginListResult } from "./generated/PluginListResult";
export type { PluginStatusParams } from "./generated/PluginStatusParams";
export type { PluginStatusResult } from "./generated/PluginStatusResult";
export type { PluginInstallParams } from "./generated/PluginInstallParams";
export type { PluginInstallResult } from "./generated/PluginInstallResult";
export type { PluginUninstallParams } from "./generated/PluginUninstallParams";
export type { PluginUninstallResult } from "./generated/PluginUninstallResult";
export type { PluginLoadParams } from "./generated/PluginLoadParams";
export type { PluginLoadResult } from "./generated/PluginLoadResult";
export type { PluginLoadManyParams } from "./generated/PluginLoadManyParams";
export type { PluginLoadManyResult } from "./generated/PluginLoadManyResult";
export type { PluginLoadManyItem } from "./generated/PluginLoadManyItem";
export type { PluginLoadFailure } from "./generated/PluginLoadFailure";
export type { PluginUnloadParams } from "./generated/PluginUnloadParams";
export type { PluginUnloadResult } from "./generated/PluginUnloadResult";
export type { PluginReloadParams } from "./generated/PluginReloadParams";
export type { PluginReloadResult } from "./generated/PluginReloadResult";
export type { PluginCallParams } from "./generated/PluginCallParams";
export type { PluginCallResult } from "./generated/PluginCallResult";
export type { PluginGrantParams } from "./generated/PluginGrantParams";
export type { PluginGrantResult } from "./generated/PluginGrantResult";
export type { PluginRevokeParams } from "./generated/PluginRevokeParams";
export type { PluginRevokeResult } from "./generated/PluginRevokeResult";
export type { PluginViewSummary } from "./generated/PluginViewSummary";
export type { PluginViewExternal } from "./generated/PluginViewExternal";

// ---- 插件可观测事件（P5 切片七）----
//
// 三个事件的载荷都由 Rust 侧用 `json!` 手工构造（`crates/plugin/src/events.rs`
// 与 `crates/core/src/plugin_host.rs`），因此**没有** ts-rs 生成的 DTO。这里按
// 内核真正投递的键逐字排列，字段一律 camelCase（与 Rust 侧一致，不是协议的
// snake_case——事件载荷不是 RPC 参数）。

/** 插件日志级别。内核侧只做原样透传，未知级别按 `info` 处理。 */
export type PluginLogLevel = "debug" | "info" | "warn" | "error";

/**
 * `plugin.log` 载荷。
 *
 * `fields` 是插件自报的结构化附加信息（内核只放行对象形态），UI 不解析它，
 * 仅原样展示在详情里。
 */
export interface PluginLogEvent {
  pluginId: string;
  level: PluginLogLevel;
  message: string;
  fields?: Record<string, unknown>;
}

/**
 * `plugin.progress` 载荷。
 *
 * `token` 把同一次长任务的多次上报串起来（渲染侧靠 `pluginId + token` 归并）；
 * `percent` 已被内核夹到 0~100 且非有限值一律为 `null`；`truncated` 表示
 * `message` / `token` 被按字符截断过。
 */
export interface PluginProgressEvent {
  pluginId: string;
  token: string | null;
  message: string | null;
  percent: number | null;
  truncated: boolean;
}

// `PluginState` 只在上面的 re-export 列表里出现过，re-export 不进本文件作用域，
// 于是 `PluginStateChangedEvent.state` 得单独 import 一次。
import type { PluginState } from "./generated/PluginState";

/** `plugin.state_changed` 载荷：`state` 与 `PluginState` 同集合。 */
export interface PluginStateChangedEvent {
  pluginId: string;
  state: PluginState;
}

/**
 * `plugin.view` 载荷（docs/24 §4.5）。
 *
 * 三个字段全是标识，**没有视图数据**：数据仍走 `plugin.call`，那条路有闸门、
 * 配额与审计。`rev` 是插件自报的单调值，渲染侧靠它丢弃重复通知——不依赖时钟，
 * 所以插件连发几次刷新也只会有一次真正落地。
 */
export interface PluginViewRefreshEvent {
  pluginId: string;
  viewId: string;
  rev: number;
}

// ---- 协议常量（与 Rust 侧保持一致的运行时镜像）----

/** JSON-RPC 版本字面量。对应 Rust `ai_ide_protocol::JSONRPC_VERSION`。 */
export const JSONRPC_VERSION = "2.0" as const;

/** 当前协议版本字符串。对应 Rust `ai_ide_protocol::PROTOCOL_VERSION`。 */
export const PROTOCOL_VERSION = "1.1" as const;

/**
 * 方法名常量。对应 Rust `ai_ide_protocol::methods`。
 *
 * 这些是**运行时值**，无法由 ts-rs 导出，因此在此手工维护；
 * 由 `apps/desktop/src/shared/methods-contract.test.ts` 负责逐字比对。
 */
export const Methods = {
  core: {
    hello: "core.hello",
    ping: "core.ping",
    stats: "core.stats",
    shutdown: "core.shutdown",
  },
  cancel: {
    request: "$/cancelRequest",
  },
  workspace: {
    open: "workspace.open",
    close: "workspace.close",
    tree: "workspace.tree",
    readFile: "workspace.read_file",
    writeFile: "workspace.write_file",
    create: "workspace.create",
    rename: "workspace.rename",
    delete: "workspace.delete",
    reveal: "workspace.reveal",
  },
  search: {
    files: "search.files",
    content: "search.content",
    symbols: "search.symbols",
  },
  provider: {
    upsert: "provider.upsert",
    list: "provider.list",
    delete: "provider.delete",
    test: "provider.test",
  },
  model: {
    upsert: "model.upsert",
    list: "model.list",
    delete: "model.delete",
  },
  llm: {
    chatStream: "llm.chat_stream",
    cancel: "llm.cancel",
    listModels: "llm.list_models",
    countTokens: "llm.count_tokens",
  },
  // M3 切片三：选区改写。语义上贴着 llm.*，但它是「编辑器动作」而非「一轮对话」，
  // 因此单起一个命名空间——外壳以后要按这个前缀决定「不进会话、不写盘」。
  inlineEdit: {
    propose: "inline_edit.propose",
  },
  // 语言服务（切片一：协议面先行）。`request` 的 `method` 用枚举字符串而不是裸字符串，
  // 因为外壳要按它选渲染组件（定义跳转 / 悬浮 / 补全），拼错一个字母就得到空结果，
  // 那种失败最难查。`stop` 只带 `server_id`——被关的是连接，不是整个语言。
  lsp: {
    start: "lsp.start",
    stop: "lsp.stop",
    servers: "lsp.servers",
    request: "lsp.request",
    sync: "lsp.sync",
  },
  agent: {
    start: "agent.start",
    stop: "agent.stop",
    decide: "agent.decide",
    list: "agent.list",
    get: "agent.get",
    send: "agent.send",
  },
  skill: {
    list: "skill.list",
    get: "skill.get",
  },
  goal: {
    create: "goal.create",
    list: "goal.list",
    update: "goal.update",
    changeset: "goal.changeset",
  },
  background: {
    stats: "background.stats",
  },
  schedule: {
    create: "schedule.create",
    list: "schedule.list",
    update: "schedule.update",
    delete: "schedule.delete",
  },
  session: {
    create: "session.create",
    list: "session.list",
    get: "session.get",
    update: "session.update",
    delete: "session.delete",
    appendMessage: "session.append_message",
    messages: "session.messages",
    export: "session.export",
    fork: "session.fork",
    searchMessages: "session.search_messages",
  },
  checkpoint: {
    create: "checkpoint.create",
    list: "checkpoint.list",
    restore: "checkpoint.restore",
    delete: "checkpoint.delete",
  },
  permission: {
    list: "permission.list",
    revoke: "permission.revoke",
  },
  audit: {
    list: "audit.list",
  },
  terminal: {
    create: "terminal.create",
    write: "terminal.write",
    resize: "terminal.resize",
    kill: "terminal.kill",
    list: "terminal.list",
  },
  git: {
    status: "git.status",    diff: "git.diff",
    stage: "git.stage",
    commit: "git.commit",
    branches: "git.branches",
    // M6 切片四：分支切换 + 远端同步。`pull` 只有快进（`--ff-only`），`push` 只有
    // `--force-with-lease`——协议层不给「合并式拉取」和「裸强推」留字段。
    checkout: "git.checkout",
    mergeBranch: "git.merge_branch",
    mergeAbort: "git.merge_abort",
    diffBranch: "git.diff_branch",
    changeset: "git.changeset",
    fetch: "git.fetch",
    pull: "git.pull",
    push: "git.push",
    // M6 切片四：stash 五项。`stash_pop` / `stash_apply` 共用一套参数与结果，
    // 差别只在成功之后删不删这条 stash。
    stash: "git.stash",
    stashList: "git.stash_list",
    stashPop: "git.stash_pop",
    stashApply: "git.stash_apply",
    stashDrop: "git.stash_drop",
    // 缺口第四批：单 hunk 暂存。定位靠 `index` + 四个行号（不是只按序号），
    // 文件在用户点之前又被改过时内核报 7011，绝不按序号猜着暂存。
    stageHunk: "git.stage_hunk",
    unstageHunk: "git.unstage_hunk",
    // 缺口第五批：合并冲突。读侧给三段（ours / base / theirs）与行号区间，
    // 解决侧支持按侧整份、按比例拼接或自定义全文，并回报剩余冲突文件。
    conflictRead: "git.conflict_read",
    conflictResolve: "git.conflict_resolve",
  },
  mcp: {
    servers: "mcp.servers",
    connect: "mcp.connect",
    disconnect: "mcp.disconnect",
    tools: "mcp.tools",
    call: "mcp.call",
    // M7 切片三：配置面板的读写。Rust 源 `ai_ide_protocol::methods::mcp::CONFIG_*`。
    // 与上面五条的差别是「有副作用」：这三条会改 `mcp.json`，所以 policy 里单独
    // 按「写配置」放行，而不是跟着 `mcp.servers` 一起读。
    configGet: "mcp.config_get",
    configUpsert: "mcp.config_upsert",
    configRemove: "mcp.config_remove",
  },
  plugin: {
    list: "plugin.list",
    status: "plugin.status",
    install: "plugin.install",
    uninstall: "plugin.uninstall",
    load: "plugin.load",
    // P5 切片八：批量并发装载。Rust 源 `ai_ide_protocol::methods::plugin::LOAD_MANY`
    // （crates/protocol/src/methods.rs）。语义是「一批插件的 load」，仍是本机账本内
    // 已安装插件的装载动作，因此与 `plugin.load` 同一条放行策略。
    loadMany: "plugin.load_many",
    unload: "plugin.unload",
    reload: "plugin.reload",
    call: "plugin.call",
    command: "plugin.command",
    grant: "plugin.grant",
    revoke: "plugin.revoke",
  },
  event: {
    log: "core.log",
    workspaceChanged: "workspace.changed",
    workspaceIndexed: "workspace.indexed",
    providerChanged: "provider.changed",
    llmStarted: "llm.started",
    llmDelta: "llm.delta",
    llmReasoning: "llm.reasoning",
    llmToolCall: "llm.tool_call",
    llmUsage: "llm.usage",
    llmFinished: "llm.finished",
    llmError: "llm.error",
    agentApprovalRequired: "agent.approval_required",
    agentFinished: "agent.finished",
    agentStarted: "agent.started",
    agentStep: "agent.step",
    agentToolCall: "agent.tool_call",
    agentToolResult: "agent.tool_result",
    agentMessage: "agent.message",
    agentPlan: "agent.plan",
    terminalData: "terminal.data",
    terminalExit: "terminal.exit",
    // 诊断是**推送**而非拉取：打开文件后语言服务器随时可能重算，外壳不能靠轮询
    // （补全型服务器算一次诊断要几十毫秒，轮询会把编辑器拖死）。载荷见
    // `LspDiagnosticsEvent`，带 `version` 供外壳丢弃过期批次。
    lspDiagnostics: "lsp.diagnostics",
    // 插件可观测事件（P5 切片七）。名字取自 Rust `crates/plugin/src/events.rs`
    // 的常量（`PLUGIN_LOG` / `PLUGIN_PROGRESS` / `PLUGIN_STATE_CHANGED`）——
    // 这三个不是 `ai_ide_protocol::methods::event` 的成员，因为它们是宿主
    // 内部通道：内核 → 外壳窗口，不参与插件协议握手。
    pluginLog: "plugin.log",
    pluginProgress: "plugin.progress",
    pluginStateChanged: "plugin.state_changed",
    // 插件视图刷新（docs/24 §4.5，`crates/plugin/src/events.rs::PLUGIN_VIEW`）。
    // 与上面三条同属宿主内部通道；载荷只有 `{pluginId,viewId,rev}` 三个标识，
    // 视图内容仍由渲染侧走 `plugin.call` 去取。
    pluginView: "plugin.view",
  },
} as const;

/**
 * 已实现的方法全集。对应 Rust `methods::IMPLEMENTED`。
 *
 * M0 + M1（协议内核 / 工作区 / 检索）+ M2 的 `provider.*` / `model.*` / `llm.*`
 * （Provider 与模型目录，含密钥内存保管与脱敏视图；流式对话、取消与用量统计），
 * 再加 M4 第三切片的 `agent.*` 三项、M5 的 `session.*` 九项（会话 / 消息落盘，
 * 含导出与分叉）、`checkpoint.*` 四项（快照 / 列表 / 回滚 / 删除）、
 * `permission.*` 两项（免问规则列表 / 撤销）与 `audit.list`（审计账本只读查询），
 * 再加 M6 切片一的 `terminal.*` 五项（PTY 会话的建 / 写 / 改尺寸 / 杀 / 列），
 * M7 的 `mcp.*` 八项（Server 清单 / 连接 / 断开 / 工具 / 调用，外加切片三的配置读写
 * 三条 `config_get` / `config_upsert` / `config_remove`），
 * 以及插件系统 P0 的 `plugin.*` 十项（协议骨架：能路由，但统一回 6101）——
 * P5 切片二把其中第 11 项 `plugin.command`（命令网关）补成真实现，
 * 再加 M3 切片一的 `search.symbols`（符号检索内核面：七种语言的声明抽取，
 * 外壳入口留待下一片），以及 M3 切片三的 `inline_edit.propose`（选区改写内核面：
 * 一次补全 + 结构化 diff，内核不写盘），再加语言服务的 `lsp.*` 五项（启动 /
 * 关闭 / 清单 / 查询 / 同步，内核 `lsp_api.rs` 已接线），再加 M6 切片四的
 * `git.*` 九项（分支切换 `git.checkout`、远端同步 `git.fetch` / `git.pull` /
 * `git.push`、stash 五项 `git.stash` / `git.stash_list` / `git.stash_pop` /
 * `git.stash_apply` / `git.stash_drop`），此时 89 项；再经缺口第四 / 第五批
 * （单 hunk 暂存两项、冲突按侧解决两项、`plugin.load` 批量一项）与缺口第六批
 * （`session.search_messages`）补至 94 项，再由 M7 切片三的 `mcp.config_*` 三条补至
 * **97 项**，M9 P0 的 `agent.list` 补至 **98 项**，M9 P1-06 的 `agent.get/send` 补至 **100 项**，
 * 与 Rust `methods::IMPLEMENTED` 逐项对齐。
 */
export const IMPLEMENTED_METHODS = [
  Methods.core.hello,
  Methods.core.ping,
  Methods.core.stats,
  Methods.core.shutdown,
  Methods.cancel.request,
  Methods.workspace.open,
  Methods.workspace.close,
  Methods.workspace.tree,
  Methods.workspace.readFile,
  Methods.workspace.writeFile,
  Methods.workspace.create,
  Methods.workspace.rename,
  Methods.workspace.delete,
  Methods.workspace.reveal,
  Methods.search.files,
  Methods.search.content,
  Methods.search.symbols,
  Methods.provider.upsert,
  Methods.provider.list,
  Methods.provider.delete,
  Methods.provider.test,
  Methods.model.upsert,
  Methods.model.list,
  Methods.model.delete,
  Methods.llm.chatStream,
  Methods.llm.cancel,
  Methods.llm.listModels,
  Methods.llm.countTokens,
  Methods.inlineEdit.propose,
  Methods.agent.start,
  Methods.agent.stop,
  Methods.agent.decide,
  Methods.agent.list,
  Methods.agent.get,
  Methods.agent.send,
  Methods.session.create,
  Methods.session.list,
  Methods.session.get,
  Methods.session.update,
  Methods.session.delete,
  Methods.session.appendMessage,
  Methods.session.messages,
  Methods.session.export,
  Methods.session.fork,
  // 缺口第六批：消息级检索（`session.messages` 的 `tail` 只是入参扩展，不新增方法）。
  Methods.session.searchMessages,
  Methods.checkpoint.create,
  Methods.checkpoint.list,
  Methods.checkpoint.restore,
  Methods.checkpoint.delete,
  Methods.permission.list,
  Methods.permission.revoke,
  Methods.audit.list,
  Methods.terminal.create,
  Methods.terminal.write,
  Methods.terminal.resize,
  Methods.terminal.kill,
  Methods.terminal.list,
  Methods.git.status,
  Methods.git.diff,
  Methods.git.stage,
  Methods.git.commit,
  Methods.git.branches,
  // M6 切片四：分支切换 / 远端同步 / stash。
  Methods.git.checkout,
  Methods.git.fetch,
  Methods.git.pull,
  Methods.git.push,
  Methods.git.stash,
  Methods.git.stashList,
  Methods.git.stashPop,
  Methods.git.stashApply,
  Methods.git.stashDrop,
  // 缺口第四批 / 第五批：单 hunk 暂存与合并冲突。
  Methods.git.stageHunk,
  Methods.git.unstageHunk,
  Methods.git.conflictRead,
  Methods.git.conflictResolve,
  Methods.mcp.servers,
  Methods.mcp.connect,
  Methods.mcp.disconnect,
  Methods.mcp.tools,
  Methods.mcp.call,
  // M7 切片三：配置读写三条进清单（Rust `IMPLEMENTED` 94 → 97）。
  Methods.mcp.configGet,
  Methods.mcp.configUpsert,
  Methods.mcp.configRemove,
  Methods.plugin.list,
  Methods.plugin.status,
  Methods.plugin.install,
  Methods.plugin.uninstall,
  Methods.plugin.load,
  Methods.plugin.unload,
  Methods.plugin.reload,
  Methods.plugin.call,
  Methods.plugin.command,
  Methods.plugin.grant,
  Methods.plugin.revoke,
  Methods.lsp.start,
  Methods.lsp.stop,
  Methods.lsp.servers,
  Methods.lsp.request,
  Methods.lsp.sync,
  // P5 切片八：`plugin.load` 的批量形式（一次请求装载多个插件，结果按插件逐项回报）。
  Methods.plugin.loadMany,
] as const;

/**
 * 协议面已定、内核尚未接线的方法。对应 Rust `methods::DECLARED_NOT_IMPLEMENTED`。
 *
 * M2 收口后 `llm.*` 已接进 `crates/core` 的 dispatch，本清单为空——空表是给后续
 * 里程碑（会话 / Agent / 终端…）留的位置：协议先行定义、实现后补，谁没接线谁待在这里。
 *
 * 它**不能**与 `IMPLEMENTED_METHODS` 有交集：`core.hello` 会把已实现清单当能力
 * 回给外壳，一旦虚报，外壳照单调用只会拿到一片 `-32601`。
 *
 * `lsp.*` 五项曾在这里待过一片：协议面（DTO / 常量 / 错误码）先定，`crates/lsp`
 * 客户端与注册表随后落地，最后 `crates/core` 的 dispatch 接线。接线完成后整组挪进
 * `IMPLEMENTED_METHODS`（74 → 80），本表随之清空——这才是它该有的常态。
 */
export const DECLARED_NOT_IMPLEMENTED_METHODS: readonly string[] = [];
