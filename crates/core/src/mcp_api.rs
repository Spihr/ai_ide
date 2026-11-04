//! `mcp.*` 的协议处理器（M7 切片二）。
//!
//! 本模块只做三件事：
//!
//! 1. 解析参数（`parse_params`）；
//! 2. 调 [`McpManager`](crate::mcp_manager::McpManager) 干活；
//! 3. 把 [`McpError`] 折成**独立分段**的错误码（`8001`~`8007`）。
//!
//! 为什么错误码要单开 `8xxx`：`6xxx` 已被终端占住（`6001`~`6004`），而 MCP 的失败
//! 面比终端宽得多——「配置里没这个 Server」「连不上」「没连就调」「工具不存在」
//! 「调用失败」「超时」的处置完全不同（前两条要用户改 `mcp.json`，第三条要 UI 补一个
//! `mcp.connect`）。挤在四条码里，外壳只能靠 message 猜。

use ai_ide_mcp::{split_namespaced_tool, McpConfigFile, McpError, McpServerEntry};
use ai_ide_protocol::dto::{
    McpCallParams, McpCallResult, McpConfigGetParams, McpConfigGetResult, McpConfigRemoveParams,
    McpConfigRemoveResult, McpConfigUpsertParams, McpConfigUpsertResult, McpConnectParams,
    McpConnectResult, McpDisconnectParams, McpDisconnectResult, McpServerDraft, McpServersParams,
    McpServersResult, McpToolsParams, McpToolsResult,
};
use ai_ide_protocol::{ErrorCode, ErrorObject, Request};
use serde_json::{json, Value};

use crate::dispatch::parse_params;
use crate::mcp_manager::{content_blocks, result_text, McpManager};
use crate::peer::Peer;
use crate::state::AppState;

/// 失败发生在哪一段。同一个 [`McpError`] 在连接期与调用期该给的码不同：
/// 连接期连不上是「配置 / 环境」问题（`8002`），调用期断了是「这条连接没了」（`8005`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// 建连 + 列工具。
    Connect,
    /// 工具调用。
    Call,
}

/// `mcp.servers`：已配置 ∪ 已连接的 Server 清单。
pub async fn servers(peer: &Peer, state: &AppState, req: &Request) {
    if let Err(err) = parse_params::<McpServersParams>(req.params.as_ref()) {
        return peer.respond_error(&req.id, &err).await;
    }
    let Some(manager) = state.mcp() else {
        // 内核没装载 MCP 管理器：这不是错误，如实回空表（外壳据此显示「本版本无 MCP」）。
        return peer
            .respond(
                &req.id,
                &McpServersResult {
                    servers: Vec::new(),
                },
            )
            .await;
    };
    peer.respond(
        &req.id,
        &McpServersResult {
            servers: manager.server_infos(),
        },
    )
    .await;
}

/// `mcp.connect`：连一个 Server 并拉取工具清单。
pub async fn connect(peer: &Peer, state: &AppState, req: &Request) {
    let params: McpConnectParams = match parse_params(req.params.as_ref()) {
        Ok(params) => params,
        Err(err) => return peer.respond_error(&req.id, &err).await,
    };
    let Some(manager) = state.mcp() else {
        return peer
            .respond_error(
                &req.id,
                &ErrorObject::new(
                    ErrorCode::MCP_SERVER_UNKNOWN,
                    "本内核未装载 MCP 管理器，无法连接 Server",
                ),
            )
            .await;
    };

    match manager.connect(&params.server).await {
        Ok(connected) => {
            peer.respond(
                &req.id,
                &McpConnectResult {
                    server: connected.server,
                    transport: connected.transport,
                    protocol_version: connected.protocol_version,
                    tool_count: connected.tools.len() as u32,
                    tools: connected.tools,
                },
            )
            .await;
        }
        Err(err) => {
            peer.respond_error(&req.id, &error_of(err, Phase::Connect))
                .await;
        }
    }
}

/// `mcp.disconnect`：断开一个 Server（幂等）。
pub async fn disconnect(peer: &Peer, state: &AppState, req: &Request) {
    let params: McpDisconnectParams = match parse_params(req.params.as_ref()) {
        Ok(params) => params,
        Err(err) => return peer.respond_error(&req.id, &err).await,
    };
    let Some(manager) = state.mcp() else {
        // 没管理器 = 本来就没连着任何 Server：按幂等回 `closed = false`。
        return peer
            .respond(
                &req.id,
                &McpDisconnectResult {
                    server: params.server,
                    closed: false,
                    removed_tools: 0,
                },
            )
            .await;
    };

    match manager.disconnect(&params.server).await {
        Ok((closed, removed_tools)) => {
            peer.respond(
                &req.id,
                &McpDisconnectResult {
                    server: params.server,
                    closed,
                    removed_tools,
                },
            )
            .await;
        }
        Err(err) => {
            peer.respond_error(&req.id, &error_of(err, Phase::Connect))
                .await;
        }
    }
}

/// `mcp.tools`：列出已连接 Server 的工具。
pub async fn tools(peer: &Peer, state: &AppState, req: &Request) {
    let params: McpToolsParams = match parse_params(req.params.as_ref()) {
        Ok(params) => params,
        Err(err) => return peer.respond_error(&req.id, &err).await,
    };
    let Some(manager) = state.mcp() else {
        return peer
            .respond(&req.id, &McpToolsResult { tools: Vec::new() })
            .await;
    };
    peer.respond(
        &req.id,
        &McpToolsResult {
            tools: manager.tool_infos(params.server.as_deref()),
        },
    )
    .await;
}

/// `mcp.call`：调一个 MCP 工具。
///
/// `server` 可省略——此时 `tool` 必须是 `mcp__<server>__<tool>` 全名。两种写法都接受，
/// 是因为模型拿到的是全名（注册表里注入的），而外壳手点工具时更可能只写原始名。
pub async fn call(peer: &Peer, state: &AppState, req: &Request) {
    let params: McpCallParams = match parse_params(req.params.as_ref()) {
        Ok(params) => params,
        Err(err) => return peer.respond_error(&req.id, &err).await,
    };
    let Some(manager) = state.mcp() else {
        return peer
            .respond_error(
                &req.id,
                &ErrorObject::new(
                    ErrorCode::MCP_SERVER_UNKNOWN,
                    "本内核未装载 MCP 管理器，无法调用工具",
                ),
            )
            .await;
    };

    let Some(target) = resolve_target(&params) else {
        return peer
            .respond_error(
                &req.id,
                &ErrorObject::new(
                    ErrorCode::MCP_INVALID_PARAMS,
                    "必须给出 server，或使用 mcp__<server>__<tool> 形式的全名工具",
                )
                .with_data(json!({ "tool": params.tool })),
            )
            .await;
    };

    // 先看连接，再查工具：没连上的时候「工具不在」是必然结论，照直报 8004 会把
    // 模型引到「换工具名」这条死路上，而它真正该做的是 `mcp.connect`。
    if let Err(err) = ensure_connected(manager, &target.server) {
        return peer.respond_error(&req.id, &err).await;
    }

    // 连上了还不存在，才是真的参数错：模型可能拼错了工具名（连接期内工具下架
    // 也走这条）。
    if manager.tool_of(&target.server, &target.tool).is_none() {
        return peer
            .respond_error(
                &req.id,
                &ErrorObject::new(
                    ErrorCode::MCP_TOOL_NOT_FOUND,
                    format!(
                        "MCP Server `{}` 上没有工具 `{}`（可能未连接，或工具已下架）",
                        target.server, target.tool
                    ),
                )
                .with_data(json!({
                    "server": target.server,
                    "tool": target.tool,
                })),
            )
            .await;
    }

    let arguments = params
        .arguments
        .clone()
        .unwrap_or_else(|| Value::Object(serde_json::Map::new()));
    if !arguments.is_object() {
        return peer
            .respond_error(
                &req.id,
                &ErrorObject::new(ErrorCode::MCP_INVALID_PARAMS, "arguments 必须是 JSON 对象")
                    .with_data(json!({ "tool": params.tool })),
            )
            .await;
    }

    match manager
        .call_tool(&target.server, &target.tool, arguments)
        .await
    {
        Ok(result) => {
            let response = McpCallResult {
                namespaced_name: ai_ide_mcp::tool_namespace(&target.server, &target.tool),
                server: target.server,
                tool: target.tool,
                text: result_text(&result),
                content: content_blocks(&result.content),
                is_error: result.is_error,
                structured_content: result.structured_content,
            };
            peer.respond(&req.id, &response).await;
        }
        // 工具**执行**失败（`is_error = true`）走的是 `Ok` 分支：MCP 刻意让工具错误
        // 作为正常结果回给调用方，让它自己决定换路。真正进到这里的是协议/传输失败。
        Err(err) => {
            peer.respond_error(&req.id, &error_of(err, Phase::Call))
                .await
        }
    }
}

// ---------------------------------------------------------------------------
// M7 切片三：`mcp.json` 的读写（配置面板的后端）
// ---------------------------------------------------------------------------

/// 配置文件路径。
///
/// 取不到就报错，不猜默认位置：猜错了会把用户的配置写到另一个文件里，而面板还会
/// 一脸正常地显示「已保存」。
fn config_path() -> Result<std::path::PathBuf, ErrorObject> {
    ai_ide_mcp::default_config_path().ok_or_else(|| {
        ErrorObject::new(
            ErrorCode::MCP_CONFIG_FAILED,
            "无法确定 mcp.json 的位置：AI_IDE_MCP_CONFIG / APPDATA / XDG_CONFIG_HOME / HOME 都不可用",
        )
    })
}

/// 配置读写失败统一折成 `8008`，`data.reason` 带原文、`data.hint` 带下一步动作。
///
/// 不复用 [`error_of`]：那里把 `McpError::Config` 折成 `8002`（连接失败），而这里
/// 压根没有连接这回事，用户该做的是修文件而不是重试。
fn config_error(err: McpError, hint: &str) -> ErrorObject {
    let reason = err.to_string();
    ErrorObject::new(ErrorCode::MCP_CONFIG_FAILED, reason.clone())
        .with_data(json!({ "reason": reason, "hint": hint }))
}

/// DTO → 待写条目。名字两端空白一律削掉：`" fs "` 与 `"fs"` 在 JSON 里是两个 key，
/// 但用户眼里是同一个，留着空白只会造出「看着有、连不上」的重复条目。
fn entry_of(draft: &McpServerDraft) -> McpServerEntry {
    McpServerEntry {
        name: draft.name.trim().to_string(),
        transport: draft.transport.trim().to_string(),
        command: draft.command.clone(),
        args: draft.args.clone(),
        env: draft.env.clone(),
        cwd: draft.cwd.clone(),
        url: draft.url.clone(),
        headers: draft.headers.clone(),
        disabled: draft.disabled,
    }
}

/// 条目 → DTO（回填表单用）。
fn draft_of(entry: &McpServerEntry) -> McpServerDraft {
    McpServerDraft {
        name: entry.name.clone(),
        transport: entry.transport.clone(),
        command: entry.command.clone(),
        args: entry.args.clone(),
        env: entry.env.clone(),
        cwd: entry.cwd.clone(),
        url: entry.url.clone(),
        headers: entry.headers.clone(),
        disabled: entry.disabled,
    }
}

/// 写盘成功后把配置推进运行期内核，返回「有活连接、需重连才生效」的 Server 名。
///
/// 用**真实进程环境**解析：`${GITHUB_TOKEN}` 这类占位符要在这里换成真值，否则内存里
/// 存的仍是占位符，下一次 `mcp.connect` 会照着它起一个不存在的命令。解析失败只记告警
/// 不报错——文件已经写成功了，这件事不该被一个没设置的环境变量回滚。
fn refresh_manager_config(
    state: &AppState,
    file: &McpConfigFile,
    warnings: &mut Vec<String>,
) -> Vec<String> {
    let Some(manager) = state.mcp() else {
        return Vec::new();
    };
    match file.validate_with_process_env() {
        Ok(config) => manager.apply_config(config),
        Err(err) => {
            warnings.push(format!(
                "配置已写入磁盘，但按当前进程环境解析失败（{err}）：内存里仍是旧配置，补齐环境变量后重启内核生效"
            ));
            Vec::new()
        }
    }
}

/// `mcp.config_get`：读 `mcp.json` 的原文形状（`${ENV}` 不展开）。
pub async fn config_get(peer: &Peer, _state: &AppState, req: &Request) {
    if let Err(err) = parse_params::<McpConfigGetParams>(req.params.as_ref()) {
        return peer.respond_error(&req.id, &err).await;
    }
    let path = match config_path() {
        Ok(path) => path,
        Err(err) => return peer.respond_error(&req.id, &err).await,
    };
    let display = path.display().to_string();
    let result = match McpConfigFile::load(path.clone()) {
        Ok(file) => match file.entries() {
            Ok(entries) => McpConfigGetResult {
                path: display,
                exists: file.existed(),
                valid: true,
                error: None,
                servers: entries.iter().map(draft_of).collect(),
                raw_text: file.raw_text(),
            },
            // 整份能解析、但某一条结构不对：仍把原文与错误一起回去，面板才能指出
            // 是哪一条坏了（不然用户只看到一片空白）。
            Err(err) => McpConfigGetResult {
                path: display,
                exists: file.existed(),
                valid: false,
                error: Some(err.to_string()),
                servers: Vec::new(),
                raw_text: file.raw_text(),
            },
        },
        // 文件本身坏了（JSON 语法错、顶层不是对象）：**不报协议错误**，当成一条可读的
        // 诊断结果回给面板。回 -32603 只会让面板整块空白，而这里恰恰最需要显示原文。
        Err(err) => McpConfigGetResult {
            path: display,
            exists: path.is_file(),
            valid: false,
            error: Some(err.to_string()),
            servers: Vec::new(),
            raw_text: std::fs::read_to_string(&path).unwrap_or_default(),
        },
    };
    peer.respond(&req.id, &result).await;
}

/// `mcp.config_upsert`：新增 / 覆盖一条 Server。
pub async fn config_upsert(peer: &Peer, state: &AppState, req: &Request) {
    let params: McpConfigUpsertParams = match parse_params(req.params.as_ref()) {
        Ok(params) => params,
        Err(err) => return peer.respond_error(&req.id, &err).await,
    };
    let path = match config_path() {
        Ok(path) => path,
        Err(err) => return peer.respond_error(&req.id, &err).await,
    };
    // 坏文件上绝不盲写：`load` 对坏文件是 `Err`，若在这里当成空骨架继续走，`save`
    // 就会把用户手写的整份配置替换成「只有这一条」——直接抹掉别人的配置。
    let mut file = match McpConfigFile::load(path) {
        Ok(file) => file,
        Err(err) => {
            return peer
                .respond_error(
                    &req.id,
                    &config_error(err, "mcp.json 已损坏，先修好它再保存"),
                )
                .await
        }
    };

    let entry = entry_of(&params.server);
    let replaced = match file.upsert(&entry, params.replace) {
        Ok(replaced) => replaced,
        Err(err) => {
            return peer
                .respond_error(
                    &req.id,
                    &config_error(
                        err,
                        "stdio 需要 command，http / sse 需要 url；同名覆盖请用 replace",
                    ),
                )
                .await
        }
    };

    // 写盘前全量校验：面板的目标是「内核下次启动能装载」，而装载是整体行为——留着
    // 一个坏条目，整份配置都会被回退成空表。所以宁可不写，也不能写进一份装不上的文件。
    if let Err(err) = file.validate() {
        return peer
            .respond_error(
                &req.id,
                &config_error(err, "整份文件都要能被内核装载，先修掉其他不合法条目"),
            )
            .await;
    }
    let display = file.path().display().to_string();
    if let Err(err) = file.save() {
        return peer
            .respond_error(
                &req.id,
                &config_error(err, "检查文件是否只读、目录是否可写"),
            )
            .await;
    }

    let mut warnings = Vec::new();
    // 只报「被改的这一条」需要重连：其他活连接的配置没动，列进去只是噪音。
    let reconnect_required: Vec<String> = refresh_manager_config(state, &file, &mut warnings)
        .into_iter()
        .filter(|name| name == &entry.name)
        .collect();

    peer.respond(
        &req.id,
        &McpConfigUpsertResult {
            path: display,
            server: draft_of(&entry),
            replaced,
            reconnect_required,
            warnings,
        },
    )
    .await;
}

/// `mcp.config_remove`：删一条 Server，并把它断掉。
pub async fn config_remove(peer: &Peer, state: &AppState, req: &Request) {
    let params: McpConfigRemoveParams = match parse_params(req.params.as_ref()) {
        Ok(params) => params,
        Err(err) => return peer.respond_error(&req.id, &err).await,
    };
    let path = match config_path() {
        Ok(path) => path,
        Err(err) => return peer.respond_error(&req.id, &err).await,
    };
    let mut file = match McpConfigFile::load(path) {
        Ok(file) => file,
        Err(err) => {
            return peer
                .respond_error(
                    &req.id,
                    &config_error(err, "mcp.json 已损坏，先修好它再删除"),
                )
                .await
        }
    };

    let removed = match file.remove(&params.server) {
        Ok(removed) => removed,
        Err(err) => {
            return peer
                .respond_error(&req.id, &config_error(err, "mcpServers 必须是对象"))
                .await
        }
    };
    let display = file.path().display().to_string();
    let mut warnings = Vec::new();

    if removed {
        if let Err(err) = file.validate() {
            return peer
                .respond_error(
                    &req.id,
                    &config_error(err, "删掉这一条后整份文件仍不合法，先修掉其他条目"),
                )
                .await;
        }
        if let Err(err) = file.save() {
            return peer
                .respond_error(
                    &req.id,
                    &config_error(err, "检查文件是否只读、目录是否可写"),
                )
                .await;
        }
    }

    // 先断开、再换内存配置：`disconnect` 靠内存配置判断「这个名字是否存在」，先换掉
    // 再去断，就会把一条活连接报成 8001 未知 Server，然后留下一个孤儿进程。
    let mut disconnected = false;
    let mut removed_tools = 0;
    if let Some(manager) = state.mcp() {
        match manager.disconnect(&params.server).await {
            Ok((closed, tools)) => {
                disconnected = closed;
                removed_tools = tools;
            }
            // 配置里没有、也没连过：与 `mcp.disconnect` 同口径按幂等处理。
            Err(McpError::UnknownServer(_)) => {}
            Err(err) => warnings.push(format!(
                "配置已删除，但断开连接失败（{err}）：可能有孤儿进程残留，请在任务管理器确认"
            )),
        }
        if removed {
            refresh_manager_config(state, &file, &mut warnings);
        }
    }

    peer.respond(
        &req.id,
        &McpConfigRemoveResult {
            path: display,
            removed,
            disconnected,
            removed_tools,
            warnings,
        },
    )
    .await;
}

/// 解析目标：`server` 显式给出，或从全名里拆。
struct Target {
    server: String,
    tool: String,
}

fn resolve_target(params: &McpCallParams) -> Option<Target> {
    if let Some(server) = params
        .server
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        // 给了 server，但 tool 仍是全名：拆掉前缀，避免把 `mcp__fs__read` 当成原始名。
        let tool = match split_namespaced_tool(&params.tool) {
            Some((_, tool)) => tool.to_string(),
            None => params.tool.clone(),
        };
        // 只有 server 没有工具名，或 tool 只剩空白：属于参数错，不能落到
        // 「去 Server 上调一个空名字」那条路上。
        let tool = tool.trim();
        if tool.is_empty() {
            return None;
        }
        return Some(Target {
            server: server.to_string(),
            tool: tool.to_string(),
        });
    }
    split_namespaced_tool(&params.tool).map(|(server, tool)| Target {
        server: server.to_string(),
        tool: tool.to_string(),
    })
}

/// 调用前的连接检查。
///
/// 「Server 没连上」和「这个工具不存在」对模型是两条完全不同的指令：前者让它去
/// `mcp.connect`，后者让它改工具名。若不做这一步前置检查，未连接时 `tool_of`
/// 必然查不到，就会被误报成 8004，模型于是开始瞎换工具名——实际上它第一次写的
/// 名字是对的，只是连接没建。所以必须先看连接，再谈工具在不在。
fn ensure_connected(manager: &McpManager, server: &str) -> Result<(), ErrorObject> {
    if !manager.is_configured(server) {
        return Err(error_of(
            McpError::UnknownServer(server.to_string()),
            Phase::Call,
        ));
    }
    if manager.client_of(server).is_none() {
        return Err(error_of(
            McpError::NotInitialized(server.to_string()),
            Phase::Call,
        ));
    }
    Ok(())
}

/// [`McpError`] → 协议错误。
fn error_of(err: McpError, phase: Phase) -> ErrorObject {
    let (code, data) = match (&err, phase) {
        (McpError::UnknownServer(name), _) => (
            ErrorCode::MCP_SERVER_UNKNOWN,
            json!({ "server": name, "hint": "检查 mcp.json 里的 server 名" }),
        ),
        (McpError::NotInitialized(_), _) => (
            ErrorCode::MCP_NOT_CONNECTED,
            json!({ "hint": "先调 mcp.connect" }),
        ),
        (McpError::Timeout { method, timeout_ms }, _) => (
            ErrorCode::MCP_TIMEOUT,
            json!({ "method": method, "timeout_ms": timeout_ms }),
        ),
        (McpError::Spawn { server, .. }, _) | (McpError::Http { server, .. }, _) => {
            (ErrorCode::MCP_CONNECT_FAILED, json!({ "server": server }))
        }
        (McpError::Config(_), _) | (McpError::Protocol(_), _) => {
            (ErrorCode::MCP_CONNECT_FAILED, json!({}))
        }
        (McpError::Transport { server, .. }, Phase::Connect) => {
            (ErrorCode::MCP_CONNECT_FAILED, json!({ "server": server }))
        }
        (McpError::Transport { server, .. }, Phase::Call)
        | (McpError::Disconnected { server, .. }, Phase::Call) => {
            (ErrorCode::MCP_CALL_FAILED, json!({ "server": server }))
        }
        (McpError::Disconnected { server, .. }, Phase::Connect) => {
            (ErrorCode::MCP_CONNECT_FAILED, json!({ "server": server }))
        }
        (McpError::Rpc { code: rpc_code, .. }, Phase::Connect) => (
            ErrorCode::MCP_CONNECT_FAILED,
            json!({ "rpc_code": rpc_code }),
        ),
        (McpError::Rpc { code: rpc_code, .. }, Phase::Call) => {
            (ErrorCode::MCP_CALL_FAILED, json!({ "rpc_code": rpc_code }))
        }
    };
    ErrorObject::new(code, err.to_string()).with_data(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn params(server: Option<&str>, tool: &str) -> McpCallParams {
        McpCallParams {
            server: server.map(str::to_string),
            tool: tool.to_string(),
            arguments: None,
        }
    }

    #[test]
    fn target_prefers_explicit_server_and_strips_namespace() {
        let target = resolve_target(&params(Some("fs"), "mcp__fs__read_file")).expect("可解析");
        assert_eq!(target.server, "fs");
        assert_eq!(target.tool, "read_file");
    }

    #[test]
    fn target_falls_back_to_namespaced_name() {
        let target = resolve_target(&params(None, "mcp__git__status")).expect("可解析");
        assert_eq!(target.server, "git");
        assert_eq!(target.tool, "status");
    }

    #[test]
    fn target_rejects_bare_name_without_server() {
        assert!(resolve_target(&params(None, "status")).is_none());
        // 只有 server 而没给工具名同样是参数错。
        assert!(resolve_target(&params(Some("fs"), "")).is_none());
    }

    /// 8001~8007 各归其位：这组断言是「错误码不许撞 6xxx」的守门员。
    #[test]
    fn error_codes_land_in_the_mcp_band() {
        let cases = vec![
            (
                McpError::UnknownServer("x".into()),
                Phase::Call,
                ErrorCode::MCP_SERVER_UNKNOWN,
            ),
            (
                McpError::NotInitialized("x".into()),
                Phase::Call,
                ErrorCode::MCP_NOT_CONNECTED,
            ),
            (
                McpError::Spawn {
                    server: "x".into(),
                    reason: "no such binary".into(),
                },
                Phase::Connect,
                ErrorCode::MCP_CONNECT_FAILED,
            ),
            (
                McpError::Protocol("bad".into()),
                Phase::Connect,
                ErrorCode::MCP_CONNECT_FAILED,
            ),
            (
                McpError::Timeout {
                    method: "tools/call".into(),
                    timeout_ms: 1,
                },
                Phase::Call,
                ErrorCode::MCP_TIMEOUT,
            ),
            (
                McpError::Transport {
                    server: "x".into(),
                    reason: "pipe closed".into(),
                },
                Phase::Call,
                ErrorCode::MCP_CALL_FAILED,
            ),
        ];
        for (err, phase, expected) in cases {
            let object = error_of(err, phase);
            assert_eq!(object.code, expected, "{}", object.message);
            let code = object.code.as_i32();
            assert!((8000..9000).contains(&code), "必须落在 8xxx：{code}");
        }
    }

    /// 连接期的传输失败与调用期的传输失败要分开：前者提示改配置，后者只值得重连。
    #[test]
    fn transport_error_depends_on_phase() {
        let err = || McpError::Transport {
            server: "fs".into(),
            reason: "eof".into(),
        };
        assert_eq!(
            error_of(err(), Phase::Connect).code,
            ErrorCode::MCP_CONNECT_FAILED
        );
        assert_eq!(
            error_of(err(), Phase::Call).code,
            ErrorCode::MCP_CALL_FAILED
        );
    }
}
