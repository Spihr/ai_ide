//! JSON-RPC 2.0 错误对象与错误码表。
//!
//! 错误码分区（见 `docs/03-内核接口协议规范.md` §1.3）：
//!
//! | 区间 | 归属 |
//! |---|---|
//! | `-327xx` | JSON-RPC 2.0 标准错误 |
//! | `1xxx` | 工作区与路径 |
//! | `2xxx` | Provider / 模型 |
//! | `3xxx` | 工具与 Agent 执行 |
//! | `4xxx` | 运行时（取消等） |
//! | `5xxx` | 会话持久化 |
//! | `6001`–`6099` | 终端会话 |
//! | `6101`–`6199` | 插件宿主 |
//! | `7xxx` | Git 操作 |
//! | `8xxx` | MCP 连接与工具 |
//! | `9xxx` | Inline Edit |
//! | `10001`–`10099` | 语言服务（LSP） |

use serde::{Deserialize, Serialize};
use std::fmt;
use ts_rs::TS;

/// 错误码。使用 newtype 包住 `i32`，既保住类型安全，又按数字序列化。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(transparent)]
#[ts(export)]
pub struct ErrorCode(pub i32);

impl ErrorCode {
    // ---------- JSON-RPC 2.0 标准 ----------
    pub const PARSE_ERROR: Self = Self(-32700);
    pub const INVALID_REQUEST: Self = Self(-32600);
    pub const METHOD_NOT_FOUND: Self = Self(-32601);
    pub const INVALID_PARAMS: Self = Self(-32602);
    pub const INTERNAL_ERROR: Self = Self(-32603);

    // ---------- 1xxx 工作区 ----------
    pub const WORKSPACE_NOT_OPENED: Self = Self(1001);
    pub const PATH_OUT_OF_WORKSPACE: Self = Self(1002);
    pub const PATH_DENIED: Self = Self(1003);
    pub const FILE_NOT_FOUND: Self = Self(1004);
    pub const IO_ERROR: Self = Self(1005);
    pub const INVALID_PATH: Self = Self(1006);

    // ---------- 2xxx 模型 ----------
    pub const PROVIDER_NOT_CONFIGURED: Self = Self(2001);
    pub const PROVIDER_AUTH_FAILED: Self = Self(2002);
    pub const PROVIDER_RATE_LIMITED: Self = Self(2003);
    pub const CONTEXT_OVERFLOW: Self = Self(2004);
    /// 上游不可达、超时或返回了无法解释的响应体（含本地未启用 HTTP 传输的骨架态）。
    pub const PROVIDER_UNAVAILABLE: Self = Self(2005);

    // ---------- 3xxx 工具 ----------
    pub const TOOL_NOT_ALLOWED: Self = Self(3001);
    pub const TOOL_TIMEOUT: Self = Self(3002);
    pub const DIFF_APPLY_CONFLICT: Self = Self(3003);

    // ---------- 4xxx 运行时 ----------
    pub const CANCELLED: Self = Self(4001);
    pub const PROTOCOL_VERSION_MISMATCH: Self = Self(4002);

    // ---------- 41xx Agent 编排（M9） ----------
    /// `profile_id` 不在预设注册表里。
    pub const AGENT_PROFILE_UNKNOWN: Self = Self(4101);
    /// `agent.get` / `agent.send` 找不到运行（`agent.stop` 保持幂等，不报此码）。
    pub const AGENT_RUN_NOT_FOUND: Self = Self(4102);
    /// spawn 超过最大深度。
    pub const AGENT_DEPTH_EXCEEDED: Self = Self(4103);
    /// 单个 Lead 的子 run 数超过上限。
    pub const AGENT_CHILDREN_LIMIT: Self = Self(4104);
    /// 全局并发 run 数超过上限。
    pub const AGENT_RUN_LIMIT: Self = Self(4105);
    /// 模型调用了当前 Agent 预设未授权的工具。
    pub const AGENT_TOOL_FILTERED: Self = Self(4106);
    /// 逐文件写锁超时。
    pub const AGENT_WRITE_LOCKED: Self = Self(4107);
    /// 历史窗口压缩后仍超预算。
    pub const AGENT_HISTORY_OVERFLOW: Self = Self(4108);

    // ---------- 5xxx 会话持久化 ----------
    /// 会话不存在：读取 / 追加消息 / 改名 / 删除都可能命中。
    pub const SESSION_NOT_FOUND: Self = Self(5001);
    /// 会话库未就绪：迁移失败或落盘目录不可写。
    pub const STORE_UNAVAILABLE: Self = Self(5002);
    /// 会话库读写失败（SQLite 或 JSON 序列化报错）。
    pub const STORE_ERROR: Self = Self(5003);
    /// 导出落盘失败：路径不可写、父目录建不出来、磁盘满等文件系统侧原因。
    pub const EXPORT_FAILED: Self = Self(5004);
    /// 会话过大：导出 / 分叉单次只处理 10000 条消息，超过就明确报错而不是静默截断。
    pub const SESSION_TOO_LARGE: Self = Self(5005);
    /// 检查点不存在：回滚 / 删除都会命中。
    pub const CHECKPOINT_NOT_FOUND: Self = Self(5006);
    /// 检查点元数据损坏或回滚后回读校验不一致。
    pub const CHECKPOINT_CORRUPT: Self = Self(5007);

    // ---------- 6xxx 终端 ----------
    /// 终端会话不存在：已经退出、或被 `terminal.kill` 收掉了。
    pub const TERMINAL_NOT_FOUND: Self = Self(6001);
    /// PTY 起不来：shell 不存在、cwd 不可用、ConPTY 建不出来。
    pub const TERMINAL_SPAWN_FAILED: Self = Self(6002);
    /// 会话在但这次操作失败：写管道被对端关闭、resize 被拒。
    pub const TERMINAL_IO_ERROR: Self = Self(6003);
    /// 参数不可用：`data` 不是合法 base64、尺寸无法夹取等。
    pub const TERMINAL_INVALID: Self = Self(6004);

    // ---------- 61xx 插件宿主 ----------
    //
    // 这一段**不是** 6xxx 的开头：终端已占住 6001–6004，`crates/protocol` 的测试
    // 有一条撞号断言盯着它。docs/14 §6.6 原先按「6xxx 整段空缺」写成 6001–6009，
    // 那个前提在 M6 接终端时就失效了，因此插件改占 6101–6109。
    //
    // 码值与 `PLUGIN_` 前缀同步：`CAPABILITY_DENIED` / `TOOL_CONFLICT` 这类通用名
    // 在内核里已有近似含义（3001 `TOOL_NOT_ALLOWED`、1003 `PATH_DENIED`），
    // 加前缀是为了让「这是插件闸门拒的」在日志里一眼可辨。

    /// 插件未安装 / 未加载，或宿主尚未接线（P0 的空分支就回这一条）。
    pub const PLUGIN_NOT_FOUND: Self = Self(6101);
    /// 进程不在或刚崩溃：工具已下架，等重启。
    ///
    /// 与 [`Self::PLUGIN_NOT_FOUND`] 必须分开：前者让模型「别编工具名了」，
    /// 后者让它「等它重启」。合成一个码会让模型反复重试同一个不存在的工具。
    pub const PLUGIN_CRASHED: Self = Self(6102);
    /// 能力未授予：清单申请了，但用户没批。
    pub const PLUGIN_CAPABILITY_DENIED: Self = Self(6103);
    /// `pluginApi` 主版本不兼容。
    pub const PLUGIN_API_MISMATCH: Self = Self(6104);
    /// 调用超时（默认 30 s，`timeoutMs` 可放宽到 120 s）；超时即杀进程。
    pub const PLUGIN_TIMEOUT: Self = Self(6105);
    /// 帧非法 / 方法越权 / 握手工具集合不一致。
    pub const PLUGIN_PROTOCOL_VIOLATION: Self = Self(6106);
    /// 清单非法，`data.details[]` 一次报全所有错误。
    pub const PLUGIN_MANIFEST_INVALID: Self = Self(6107);
    /// 工具名与已有工具冲突（含与核心工具冲突）。
    pub const PLUGIN_TOOL_CONFLICT: Self = Self(6108);
    /// 单次调用宿主 API 超过配额（默认 200 次）。
    pub const PLUGIN_QUOTA_EXCEEDED: Self = Self(6109);

    // ---------- 7xxx Git ----------
    /// 机器上没有可用的 `git`：未安装、或 `AI_IDE_GIT` 指向的文件不可执行。
    pub const GIT_UNAVAILABLE: Self = Self(7001);
    /// 工作区不是 Git 仓库（或不在工作树之内）。
    pub const GIT_NOT_A_REPOSITORY: Self = Self(7002);
    /// git 命令本身失败：非零退出，`data.stderr` 带原文。
    pub const GIT_COMMAND_FAILED: Self = Self(7003);
    /// 参数不可用：路径越界 / 绝对路径、上下文行数越界、空提交信息。
    pub const GIT_INVALID_PARAMS: Self = Self(7004);
    /// 没有可提交的变更（暂存区为空且未 `--allow-empty`）。
    pub const GIT_NOTHING_TO_COMMIT: Self = Self(7005);
    /// 工作区有未提交改动，切换分支会丢改动：先提交或 `git stash`。
    ///
    /// 单独立一个码而不是复用 `7003`（git 命令失败），是因为外壳的反应不同：
    /// `7003` 只能把 stderr 摆给用户看，`7006` 能直接给出「先提交 / 先 stash」的
    /// 出路，并把脏文件清单渲染成可点击列表。
    pub const GIT_WORKSPACE_DIRTY: Self = Self(7006);
    /// 非快进：远端有本地没有的提交，`pull --ff-only` 与 `push` 都被拒。
    ///
    /// 与 `7008` 分开的理由同上一类：一个是「去 pull」，一个是「去登录」，混成一个
    /// 码就只能给一句两头不靠的「操作失败」。
    pub const GIT_NOT_FAST_FORWARD: Self = Self(7007);
    /// 远端认证失败：凭据缺失或被拒、SSH 公钥不被接受。
    pub const GIT_AUTH_FAILED: Self = Self(7008);
    /// 当前分支没有上游分支，无从 `pull` / `push`。
    pub const GIT_NO_UPSTREAM: Self = Self(7009);
    /// `stash pop` / `apply` 撞冲突：改动已落到工作区但冲突未解决，**stash 未被丢弃**。
    ///
    /// `data.files` 带冲突文件清单，`data.stash_kept` 恒为 `true`——这条码的语义就是
    /// 「数据还在，去解决冲突」，外壳不该提示用户「操作失败、请重试」。
    pub const GIT_STASH_CONFLICT: Self = Self(7010);
    /// 单块暂存的定位已失效：文件被改过、行号漂移，`index` 指向的已不是用户当初选的那块。
    ///
    /// 这条码存在的意义是**拒绝**：按序号硬暂存会把用户没选的改动塞进索引，
    /// 那是静默改坏数据。`data.expected` / `data.actual` 带两侧定位，外壳据此提示刷新。
    pub const GIT_HUNK_DRIFTED: Self = Self(7011);
    /// 二进制文件不能按 hunk 暂存（diff 里没有 hunk，只有一句 `Binary files differ`）。
    ///
    /// 与 `7011` 分开：这不是「定位失败、刷新再试」，而是「这个文件永远不能这么做」，
    /// 外壳应当把该文件的逐块按钮直接置灰，并引导用户整文件暂存。
    pub const GIT_BINARY_HUNK: Self = Self(7012);
    /// 目标文件当前不处于冲突状态（`git.conflict_read` / `git.conflict_resolve` 只对
    /// 未合并文件生效）。
    ///
    /// 与 `7004`（参数非法）分开：路径本身没写错，错的是**时机**——文件可能已经被解决
    /// 了、被 abort 掉了、或者用户点的是同一目录下另一个文件。外壳应当刷新冲突列表，
    /// 而不是让用户去改路径。
    pub const GIT_NOT_IN_CONFLICT: Self = Self(7013);
    /// 冲突块布局已变化：文件里的块数或首块位置与调用方看到的不一致。
    ///
    /// 与 `7011`（单块暂存漂移）同一姿态：按过期布局切文本会删掉块外的内容，
    /// 所以宁可让外壳重新 `conflict_read` 一次。`data.expected` / `data.actual`
    /// 带两侧布局描述。
    pub const GIT_CONFLICT_CHANGED: Self = Self(7014);

    // ---------- 8xxx MCP ----------
    /// Server 名不在 `mcp.json` 里：写错了名字，或配置文件根本没装载。
    ///
    /// 与 [`Self::MCP_CONNECT_FAILED`] 分开是因为处置完全不同：这一条要用户改配置，
    /// 重连多少次都一样；那一条往往重试一次就能好。
    pub const MCP_SERVER_UNKNOWN: Self = Self(8001);
    /// 连接建立失败：子进程起不来、握手被拒、HTTP 非 2xx、协议版本不兼容。
    pub const MCP_CONNECT_FAILED: Self = Self(8002);
    /// Server 未连接（从未连、已断开、已被 `mcp.disconnect` 下线）就发起调用。
    pub const MCP_NOT_CONNECTED: Self = Self(8003);
    /// 工具不在该 Server 最近一次 `tools/list` 的结果里——模型编了个不存在的工具名。
    pub const MCP_TOOL_NOT_FOUND: Self = Self(8004);
    /// 调用失败：传输中断、Server 返回 JSON-RPC error、响应不合契约。
    ///
    /// 注意「工具自己执行失败」不走这里：那是 `result.is_error = true` 的正常结果。
    pub const MCP_CALL_FAILED: Self = Self(8005);
    /// 单次请求超时（连接或调用），`data.timeout_ms` 带预算。
    pub const MCP_TIMEOUT: Self = Self(8006);
    /// 参数不可用：命名空间拆不开、`arguments` 不是对象、Server 名非法。
    pub const MCP_INVALID_PARAMS: Self = Self(8007);
    /// 配置文件（`mcp.json`）读写失败或写进去会非法。
    ///
    /// 与 [`Self::MCP_INVALID_PARAMS`] 分开：那一条是「这次调用的参数不对」，改一下就
    /// 能重试；这一条是「文件本身没写成」——磁盘只读、目录建不出来、或者改完之后整份
    /// 配置会把内核下次启动打回空表。用户该做的是看 `data.reason` 决定改配置还是查磁盘。
    pub const MCP_CONFIG_FAILED: Self = Self(8008);

    // --- Inline Edit（9xxx）------------------------------------------------
    //
    // 这一族专指「一次选区改写没做成」，且**失败原因分得开**：用户按 Ctrl+K 之后
    // 看到的是弹窗里的一句话，把「选区不属于这个文件」和「模型没配」混成同一个码，
    // 只能让用户自己猜该改什么。上游本身的问题（非 200 / 限流 / 未配置 provider）
    // 不在这里另开码，沿用 2xxx 段——那是模型接入层的既有口径。

    /// 选区越界：行号或列号超出文件范围、`start` 在 `end` 之后、文件内容为空。
    ///
    /// `data` 带 `lines`（文件总行数）与 `selection`，供外壳把选区收拢到合法范围。
    pub const INLINE_EDIT_SELECTION_INVALID: Self = Self(9001);
    /// 无可用模型：`model_ref` 缺失、`model_id` 为空，或 provider 名下没有该模型。
    pub const INLINE_EDIT_MODEL_UNAVAILABLE: Self = Self(9002);
    /// 上游返回的文本里提取不出任何代码（空响应、只有解释没有代码块）。
    ///
    /// 这条**绝不**降级成「返回空替换」：空替换落盘等于悄悄删掉用户的代码。
    pub const INLINE_EDIT_EMPTY_REPLACEMENT: Self = Self(9003);
    /// 目标文件超过读取上限被截断，行号与内容都不再可信，无法安全地算补丁。
    pub const INLINE_EDIT_FILE_TOO_LARGE: Self = Self(9004);

    // --- 语言服务 LSP（10xxx，切片一：协议面先行）---------------------------
    //
    // 三个码刻意分开，因为外壳对它们的处置完全不同：
    //
    // - `10001` 机器上没装（或不在 PATH）：唯一的出路是**装**，重试一万次也一样，
    //   所以 `data` 里带 `install_hint`（注册表里那句 `npm i -g ...`），面板直接
    //   把它当命令展示。合成 `10002` 会让面板提示「换语言」，用户换了语言还是不行。
    // - `10002` 语言不认识：注册表里没有这个 `language_id` / 扩展名，出路是
    //   **换配置或换实现**（`command` 逃生口），装什么都没用。
    // - `10003` `server_id` 不认识：连接从来不存在、或已经 `stop` 掉了，出路是
    //   回 `lsp.servers` 重新捡回句柄。这与「服务器崩溃」（连接在、进程没了）
    //   不是一回事，后者该由 `lsp.servers` 的 `status: crashed` 表达而不是报错，
    //   否则外壳会把一次可自愈的崩溃画成致命弹窗。

    /// 语言服务器未安装：注册表命中了语言，但主命令与全部备选都不在 PATH 上。
    ///
    /// `data` 带 `language_id` 与 `install_hint`。
    pub const LSP_SERVER_NOT_INSTALLED: Self = Self(10001);
    /// 语言不支持：`language_id` 与文件扩展名都不在注册表里。
    ///
    /// `data` 带 `language_id` / `path`（给了哪个就带哪个）。
    pub const LSP_LANGUAGE_UNSUPPORTED: Self = Self(10002);
    /// `server_id` 未知：没有这条连接（从没起过，或已经关掉）。
    ///
    /// `data` 带 `server_id`，供外壳清掉本地那份已失效的句柄。
    pub const LSP_SERVER_UNKNOWN: Self = Self(10003);

    pub const fn as_i32(self) -> i32 {
        self.0
    }

    /// 是否为 JSON-RPC 标准错误码。
    pub const fn is_standard(self) -> bool {
        self.0 <= -32000
    }
}

impl fmt::Display for ErrorCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl From<i32> for ErrorCode {
    fn from(value: i32) -> Self {
        Self(value)
    }
}

impl From<ErrorCode> for i32 {
    fn from(value: ErrorCode) -> Self {
        value.0
    }
}

/// JSON-RPC 错误对象。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ErrorObject {
    pub code: ErrorCode,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub data: Option<serde_json::Value>,
}

impl ErrorObject {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            data: None,
        }
    }

    /// 附加结构化数据。协议约定常用字段：
    /// - `upstream`：上游模型的原始错误体
    /// - `retry_after_ms`：限流建议等待时长
    /// - `path` / `tokens`：路径越界、上下文超限的上下文信息
    #[must_use]
    pub fn with_data(mut self, data: serde_json::Value) -> Self {
        self.data = Some(data);
        self
    }

    pub fn invalid_params(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::INVALID_PARAMS, message)
    }

    pub fn method_not_found(method: &str) -> Self {
        Self::new(
            ErrorCode::METHOD_NOT_FOUND,
            format!("未实现的方法: {method}"),
        )
    }

    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::INTERNAL_ERROR, message)
    }
}

impl fmt::Display for ErrorObject {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[{}] {}", self.code, self.message)
    }
}

impl std::error::Error for ErrorObject {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_serializes_as_number() {
        let json = serde_json::to_string(&ErrorCode::METHOD_NOT_FOUND).unwrap();
        assert_eq!(json, "-32601");
    }

    #[test]
    fn error_object_omits_none_data() {
        let err = ErrorObject::new(ErrorCode::CANCELLED, "cancelled");
        let json = serde_json::to_string(&err).unwrap();
        assert!(!json.contains("data"), "None 的 data 不应被序列化: {json}");
    }

    #[test]
    fn error_object_keeps_data_when_present() {
        let err = ErrorObject::new(ErrorCode::PATH_OUT_OF_WORKSPACE, "越界")
            .with_data(serde_json::json!({ "path": "..\\..\\Windows" }));
        let json = serde_json::to_string(&err).unwrap();
        assert!(json.contains("Windows"));
    }

    #[test]
    fn standard_code_detection() {
        assert!(ErrorCode::PARSE_ERROR.is_standard());
        assert!(!ErrorCode::CANCELLED.is_standard());
    }

    /// 5xxx 是业务码，不能被误判成 JSON-RPC 标准错误（否则客户端会按规范错误处理）。
    #[test]
    fn session_error_codes_are_not_standard() {
        assert!(!ErrorCode::SESSION_NOT_FOUND.is_standard());
        assert!(!ErrorCode::STORE_UNAVAILABLE.is_standard());
        assert!(!ErrorCode::STORE_ERROR.is_standard());
        assert_eq!(ErrorCode::SESSION_NOT_FOUND.as_i32(), 5001);
    }

    /// MCP 错误码独立占 8xxx 段：既不能落进 JSON-RPC 标准码区间，
    /// 也不能和终端占用的 6001-6004 撞号——前端按段分流，撞号会走错提示。
    #[test]
    fn mcp_error_codes_use_their_own_8xxx_band() {
        let codes = [
            ErrorCode::MCP_SERVER_UNKNOWN,
            ErrorCode::MCP_CONNECT_FAILED,
            ErrorCode::MCP_NOT_CONNECTED,
            ErrorCode::MCP_TOOL_NOT_FOUND,
            ErrorCode::MCP_CALL_FAILED,
            ErrorCode::MCP_TIMEOUT,
            ErrorCode::MCP_INVALID_PARAMS,
            ErrorCode::MCP_CONFIG_FAILED,
        ];
        for (index, code) in codes.iter().enumerate() {
            let raw = code.as_i32();
            assert!((8001..=8099).contains(&raw), "{raw} 不在 8xxx 段");
            assert!(!code.is_standard(), "{raw} 不该被当成标准码");
            assert!(
                !(6001..=6004).contains(&raw),
                "{raw} 与终端占用的 6001-6004 撞号"
            );
            assert!(
                !codes[..index].contains(code),
                "{raw} 重复定义，同段内码值必须唯一"
            );
        }
        assert_eq!(ErrorCode::MCP_SERVER_UNKNOWN.as_i32(), 8001);
        assert_eq!(ErrorCode::MCP_INVALID_PARAMS.as_i32(), 8007);
        // M7 切片三：配置读写失败单开 8008，不复用 8007——「参数不对」与
        // 「文件没写成」的处置是两件事（前者改参数重试，后者查磁盘 / 修配置）。
        assert_eq!(ErrorCode::MCP_CONFIG_FAILED.as_i32(), 8008);
    }

    /// 插件错误码占 61xx：终端已占 6001-6004（上面那条撞号断言盯着），
    /// 所以 docs/14 §6.6 原写的 6001-6009 必须整体挪到 6101-6109。
    ///
    /// 这条测试同时钉住三件事：段位、唯一性、与终端段不重叠。
    #[test]
    fn plugin_error_codes_use_their_own_61xx_band() {
        let codes = [
            ErrorCode::PLUGIN_NOT_FOUND,
            ErrorCode::PLUGIN_CRASHED,
            ErrorCode::PLUGIN_CAPABILITY_DENIED,
            ErrorCode::PLUGIN_API_MISMATCH,
            ErrorCode::PLUGIN_TIMEOUT,
            ErrorCode::PLUGIN_PROTOCOL_VIOLATION,
            ErrorCode::PLUGIN_MANIFEST_INVALID,
            ErrorCode::PLUGIN_TOOL_CONFLICT,
            ErrorCode::PLUGIN_QUOTA_EXCEEDED,
        ];
        for (index, code) in codes.iter().enumerate() {
            let raw = code.as_i32();
            assert!((6101..=6199).contains(&raw), "{raw} 不在 61xx 段");
            assert!(!code.is_standard(), "{raw} 不该被当成标准码");
            assert!(
                !(6001..=6099).contains(&raw),
                "{raw} 落进了终端占用的 6001-6099 段"
            );
            assert!(
                !codes[..index].contains(code),
                "{raw} 重复定义，同段内码值必须唯一"
            );
        }
        assert_eq!(ErrorCode::PLUGIN_NOT_FOUND.as_i32(), 6101);
        assert_eq!(ErrorCode::PLUGIN_QUOTA_EXCEEDED.as_i32(), 6109);
        // 相邻两段不能重叠：终端段最高位 6004 仍在插件段起点 6101 之下。
        assert_eq!(ErrorCode::TERMINAL_NOT_FOUND.as_i32(), 6001);
        assert_ne!(
            ErrorCode::PLUGIN_NOT_FOUND.as_i32(),
            ErrorCode::TERMINAL_NOT_FOUND.as_i32()
        );
    }

    /// Inline Edit 错误码占 9001-9004：这四个码是外壳弹窗的判断依据，
    /// 一旦有人为了「省一个码」把它们合并，用户就再也分不清是选区画错了还是模型没配。
    #[test]
    fn inline_edit_error_codes_use_their_own_9xxx_band() {
        let codes = [
            ErrorCode::INLINE_EDIT_SELECTION_INVALID,
            ErrorCode::INLINE_EDIT_MODEL_UNAVAILABLE,
            ErrorCode::INLINE_EDIT_EMPTY_REPLACEMENT,
            ErrorCode::INLINE_EDIT_FILE_TOO_LARGE,
        ];
        for (index, code) in codes.iter().enumerate() {
            let raw = code.as_i32();
            assert!((9001..=9099).contains(&raw), "{raw} 不在 9xxx 段");
            assert!(!code.is_standard(), "{raw} 不该被当成标准码");
            assert!(
                !codes[..index].contains(code),
                "{raw} 重复定义，同段内码值必须唯一"
            );
        }
        assert_eq!(ErrorCode::INLINE_EDIT_SELECTION_INVALID.as_i32(), 9001);
        assert_eq!(ErrorCode::INLINE_EDIT_FILE_TOO_LARGE.as_i32(), 9004);
        // 9001 与「参数非法 1002」必须分开：一个是「选区画错了」（可修正后重试），
        // 一个是「报文不合协议」（属于调用方 bug），外壳的反应不一样。
        assert_ne!(
            ErrorCode::INLINE_EDIT_SELECTION_INVALID.as_i32(),
            ErrorCode::INVALID_PARAMS.as_i32()
        );
    }

    /// LSP 错误码占 10001-10003：三个码各对应一种「用户该做什么」，
    /// 合并任意两个都会让面板给出错误建议（去装 vs 去换 vs 去重连）。
    ///
    /// 同时钉住不与 9xxx（Inline Edit）、8xxx（MCP）重叠——外壳按段分流提示文案。
    #[test]
    fn lsp_error_codes_use_their_own_10xxx_band() {
        let codes = [
            ErrorCode::LSP_SERVER_NOT_INSTALLED,
            ErrorCode::LSP_LANGUAGE_UNSUPPORTED,
            ErrorCode::LSP_SERVER_UNKNOWN,
        ];
        for (index, code) in codes.iter().enumerate() {
            let raw = code.as_i32();
            assert!((10001..=10099).contains(&raw), "{raw} 不在 10xxx 段");
            assert!(!code.is_standard(), "{raw} 不该被当成标准码");
            assert!(
                !(9001..=9099).contains(&raw),
                "{raw} 落进了 Inline Edit 占用的 9xxx 段"
            );
            assert!(
                !(8001..=8099).contains(&raw),
                "{raw} 落进了 MCP 占用的 8xxx 段"
            );
            assert!(
                !codes[..index].contains(code),
                "{raw} 重复定义，同段内码值必须唯一"
            );
        }
        assert_eq!(ErrorCode::LSP_SERVER_NOT_INSTALLED.as_i32(), 10001);
        // 「没装」与「语言不支持」必须可分：前者让用户去装，后者让用户去换。
        assert_ne!(
            ErrorCode::LSP_SERVER_NOT_INSTALLED.as_i32(),
            ErrorCode::LSP_LANGUAGE_UNSUPPORTED.as_i32()
        );
        // 「server_id 未知」也不能退化成参数错误：那是句柄过期，不是报文写错。
        assert_ne!(
            ErrorCode::LSP_SERVER_UNKNOWN.as_i32(),
            ErrorCode::INVALID_PARAMS.as_i32()
        );
    }

    /// Git 深化（分支切换 / 远端 / stash）把 7xxx 段从 7005 扩到 7010。
    ///
    /// 这几个码的**唯一**存在理由就是「外壳要按码给不同的下一步」：脏工作区→去提交、
    /// 非快进→去拉取、认证失败→去登录、无上游→去设上游、stash 冲突→去解冲突。
    /// 一旦谁把它们合并进 7003，UI 就只能退化成贴 stderr，用户拿不到出路。
    #[test]
    fn git_error_codes_stay_in_the_7xxx_band_and_stay_distinct() {
        let codes = [
            ErrorCode::GIT_UNAVAILABLE,
            ErrorCode::GIT_NOT_A_REPOSITORY,
            ErrorCode::GIT_COMMAND_FAILED,
            ErrorCode::GIT_INVALID_PARAMS,
            ErrorCode::GIT_NOTHING_TO_COMMIT,
            ErrorCode::GIT_WORKSPACE_DIRTY,
            ErrorCode::GIT_NOT_FAST_FORWARD,
            ErrorCode::GIT_AUTH_FAILED,
            ErrorCode::GIT_NO_UPSTREAM,
            ErrorCode::GIT_STASH_CONFLICT,
            ErrorCode::GIT_HUNK_DRIFTED,
            ErrorCode::GIT_BINARY_HUNK,
        ];
        for (index, code) in codes.iter().enumerate() {
            let raw = code.as_i32();
            assert!((7001..=7099).contains(&raw), "{raw} 不在 7xxx 段");
            assert!(!code.is_standard(), "{raw} 不该被当成标准码");
            assert!(
                !codes[..index].contains(code),
                "{raw} 重复定义，同段内码值必须唯一"
            );
        }
        assert_eq!(ErrorCode::GIT_WORKSPACE_DIRTY.as_i32(), 7006);
        assert_eq!(ErrorCode::GIT_STASH_CONFLICT.as_i32(), 7010);
        assert_eq!(ErrorCode::GIT_HUNK_DRIFTED.as_i32(), 7011);
        assert_eq!(ErrorCode::GIT_BINARY_HUNK.as_i32(), 7012);
        assert_eq!(ErrorCode::GIT_NOT_IN_CONFLICT.as_i32(), 7013);
        assert_eq!(ErrorCode::GIT_CONFLICT_CHANGED.as_i32(), 7014);
        // 相邻段（终端 6xxx / MCP 8xxx）不能被挤占。
        assert!(!(6001..=6099).contains(&ErrorCode::GIT_UNAVAILABLE.as_i32()));
        assert!(!(8001..=8099).contains(&ErrorCode::GIT_BINARY_HUNK.as_i32()));
    }
}
