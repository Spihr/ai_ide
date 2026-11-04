//! `mcp.json` 配置解析。
//!
//! 配置面很小，但坑集中在两处：
//!
//! 1. **`${ENV}` 展开**。MCP Server 的凭据几乎都放环境变量里（`GITHUB_TOKEN` 之类），
//!    配置文件要能引用它们，同时又不能把值落进日志/诊断包。所以本模块：
//!    - 支持 `${NAME}` 与带默认值的 `${NAME:-默认值}`；
//!    - 支持 `$$` 转义成字面 `$`（避免 Windows 路径里的 `$` 被误吞）；
//!    - 变量缺失且无默认值时**直接报配置错**，并把变量名写进消息——绝不把值写进去；
//!    - `Debug` 实现只打印 `env` / `headers` 的**键名**，值一律 `<redacted>`。
//! 2. **两种传输的判定**。显式 `type` 优先；没有 `type` 时按「有 `command` 就是 stdio，
//!    有 `url` 就是 http」推断；两者都缺或都冲突时报错，不猜。
//!
//! 文件形态（与 docs/04 §8 一致）：
//!
//! ```json
//! {
//!   "mcpServers": {
//!     "filesystem": {
//!       "type": "stdio",
//!       "command": "npx",
//!       "args": ["-y", "@modelcontextprotocol/server-filesystem", "E:/work"],
//!       "env": { "NODE_OPTIONS": "--max-old-space-size=512" },
//!       "cwd": "E:/work"
//!     },
//!     "github": {
//!       "type": "http",
//!       "url": "https://api.example.com/mcp",
//!       "headers": { "Authorization": "Bearer ${GITHUB_TOKEN}" }
//!     }
//!   }
//! }
//! ```

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::{json, Map, Value};

use crate::error::McpError;

/// 默认配置路径相对 `%APPDATA%`（Windows）或 `$XDG_CONFIG_HOME`（其他平台）的尾部。
pub const DEFAULT_CONFIG_TAIL: [&str; 2] = ["ai-ide", "mcp.json"];

/// 覆盖默认路径的环境变量（便于测试与多实例）。
pub const CONFIG_PATH_ENV: &str = "AI_IDE_MCP_CONFIG";

/// 环境变量来源。抽成 trait 是为了让配置解析**不依赖真实进程环境**即可单测。
pub trait EnvSource {
    /// 取变量值；不存在返回 `None`。
    fn lookup(&self, name: &str) -> Option<String>;
}

/// 只读当前进程环境。
#[derive(Debug, Clone, Copy, Default)]
pub struct ProcessEnv;

impl EnvSource for ProcessEnv {
    fn lookup(&self, name: &str) -> Option<String> {
        std::env::var(name).ok()
    }
}

impl EnvSource for BTreeMap<String, String> {
    fn lookup(&self, name: &str) -> Option<String> {
        self.get(name).cloned()
    }
}

/// 单条 `mcp.json` 解析结果。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct McpConfig {
    /// Server 名 → 配置。用 `BTreeMap` 保证遍历顺序稳定（诊断输出可 diff）。
    pub servers: BTreeMap<String, McpServerConfig>,
}

impl McpConfig {
    /// 用当前进程环境解析配置文本。
    pub fn parse(text: &str) -> Result<Self, McpError> {
        Self::parse_with_env(text, &ProcessEnv)
    }

    /// 用指定环境解析配置文本（测试入口）。
    pub fn parse_with_env(text: &str, env: &dyn EnvSource) -> Result<Self, McpError> {
        let raw: RawFile = serde_json::from_str(text)
            .map_err(|err| McpError::Config(format!("JSON 解析失败：{err}")))?;
        let mut servers = BTreeMap::new();
        for (name, server) in raw.servers {
            validate_server_name(&name)?;
            if server.disabled {
                tracing::info!(target: "mcp", server = %name, "mcp.json 中被标记 disabled，跳过");
                continue;
            }
            let config = server.into_config(&name, env)?;
            servers.insert(name, config);
        }
        Ok(Self { servers })
    }

    /// 从文件读取并解析。
    pub fn load_from(path: &Path) -> Result<Self, McpError> {
        let text = std::fs::read_to_string(path)
            .map_err(|err| McpError::Config(format!("读取 {} 失败：{err}", path.display())))?;
        Self::parse(&text)
    }

    /// 读取默认位置的配置。文件不存在时返回空配置（首次启动的正常状态，不算错误）。
    pub fn load_default() -> Result<Self, McpError> {
        let Some(path) = default_config_path() else {
            tracing::debug!(target: "mcp", "无法确定配置目录，按空配置处理");
            return Ok(Self::default());
        };
        if !path.is_file() {
            tracing::debug!(target: "mcp", path = %path.display(), "未发现 mcp.json，按空配置处理");
            return Ok(Self::default());
        }
        Self::load_from(&path)
    }

    /// 按名字取 Server 配置。
    pub fn server(&self, name: &str) -> Option<&McpServerConfig> {
        self.servers.get(name)
    }

    /// 是否没有任何 Server。
    pub fn is_empty(&self) -> bool {
        self.servers.is_empty()
    }
}

/// 单个 MCP Server 的连接方式。
#[derive(Clone, PartialEq)]
pub enum McpServerConfig {
    /// 本地子进程，逐行 JSON 走 stdin/stdout。
    Stdio(StdioServerConfig),
    /// 远端 HTTP（响应可为 JSON 或 `text/event-stream`）。
    Http(HttpServerConfig),
}

impl McpServerConfig {
    /// Server 名（来自 `mcp.json` 的 key）。
    pub fn name(&self) -> &str {
        match self {
            Self::Stdio(config) => &config.name,
            Self::Http(config) => &config.name,
        }
    }

    /// 传输类型标签（诊断用）。
    pub fn transport_label(&self) -> &'static str {
        match self {
            Self::Stdio(_) => "stdio",
            Self::Http(config) => config.label(),
        }
    }
}

impl std::fmt::Debug for McpServerConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Stdio(config) => std::fmt::Debug::fmt(config, f),
            Self::Http(config) => std::fmt::Debug::fmt(config, f),
        }
    }
}

/// stdio 传输配置。
#[derive(Clone, PartialEq)]
pub struct StdioServerConfig {
    /// Server 名。
    pub name: String,
    /// 可执行文件（已展开 `${ENV}`）。
    pub command: String,
    /// 参数（逐个展开）。
    pub args: Vec<String>,
    /// 追加/覆盖的环境变量（值已展开）。
    pub env: BTreeMap<String, String>,
    /// 工作目录。
    pub cwd: Option<PathBuf>,
}

impl std::fmt::Debug for StdioServerConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StdioServerConfig")
            .field("name", &self.name)
            .field("command", &self.command)
            .field("args", &self.args)
            // 只打键名：值可能是 token。
            .field("env_keys", &self.env.keys().collect::<Vec<_>>())
            .field("cwd", &self.cwd)
            .finish()
    }
}

/// HTTP 传输配置。
#[derive(Clone, PartialEq)]
pub struct HttpServerConfig {
    /// Server 名。
    pub name: String,
    /// 端点 URL（已展开 `${ENV}`）。
    pub url: String,
    /// 附加请求头（值已展开，打印时脱敏）。
    pub headers: BTreeMap<String, String>,
    /// 配置里写的是 `type: "sse"`。
    ///
    /// 现在两种写法走同一实现：`streamable HTTP` 的响应既可能是 `application/json`，
    /// 也可能是 `text/event-stream`，本 crate 都支持。但保留原始标记，
    /// 便于诊断时区分用户意图，也为将来接旧式双向 SSE 留出判据。
    pub declared_sse: bool,
}

impl HttpServerConfig {
    fn label(&self) -> &'static str {
        if self.declared_sse {
            "http(sse)"
        } else {
            "http"
        }
    }
}

impl std::fmt::Debug for HttpServerConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HttpServerConfig")
            .field("name", &self.name)
            .field("url", &self.url)
            .field("header_keys", &self.headers.keys().collect::<Vec<_>>())
            .field("declared_sse", &self.declared_sse)
            .finish()
    }
}

/// 计算默认配置文件路径。
///
/// 优先级：`AI_IDE_MCP_CONFIG` > `%APPDATA%` > `$XDG_CONFIG_HOME` > `$HOME/.config`。
pub fn default_config_path() -> Option<PathBuf> {
    let override_path = std::env::var(CONFIG_PATH_ENV).ok();
    let appdata = std::env::var("APPDATA").ok();
    let xdg = std::env::var("XDG_CONFIG_HOME").ok();
    let home = std::env::var("HOME")
        .ok()
        .or_else(|| std::env::var("USERPROFILE").ok())
        .map(PathBuf::from);
    resolve_config_path(
        override_path.as_deref(),
        appdata.as_deref(),
        xdg.as_deref(),
        home.as_deref(),
    )
}

/// [`default_config_path`] 的纯函数形态（便于离线单测与上层注入）。
pub fn resolve_config_path(
    override_path: Option<&str>,
    appdata: Option<&str>,
    xdg_config_home: Option<&str>,
    home: Option<&Path>,
) -> Option<PathBuf> {
    if let Some(path) = override_path.map(str::trim).filter(|path| !path.is_empty()) {
        return Some(PathBuf::from(path));
    }
    let join = |root: &str| {
        let mut path = PathBuf::from(root);
        for part in DEFAULT_CONFIG_TAIL {
            path.push(part);
        }
        path
    };
    if let Some(root) = appdata.map(str::trim).filter(|root| !root.is_empty()) {
        return Some(join(root));
    }
    if let Some(root) = xdg_config_home
        .map(str::trim)
        .filter(|root| !root.is_empty())
    {
        return Some(join(root));
    }
    // 最后兜底：`$HOME/.config/ai-ide/mcp.json`（Linux/macOS 的惯例位置）。
    // Windows 上 APPDATA 基本一定存在，走不到这里；真走到也是合理猜测。
    home.map(|root| {
        let mut path = root.join(".config");
        for part in DEFAULT_CONFIG_TAIL {
            path.push(part);
        }
        path
    })
}

/// 展开 `${NAME}` / `${NAME:-默认值}` / `$$`。
///
/// 只做单层展开：默认值里再写 `${...}` 不会被递归解释（保持实现可预测）。
pub fn expand_env(input: &str, env: &dyn EnvSource) -> Result<String, McpError> {
    let mut output = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(position) = rest.find('$') {
        output.push_str(&rest[..position]);
        rest = &rest[position..];
        if let Some(stripped) = rest.strip_prefix("$$") {
            output.push('$');
            rest = stripped;
            continue;
        }
        if !rest.starts_with("${") {
            output.push('$');
            rest = &rest[1..];
            continue;
        }
        let close = rest
            .find('}')
            .ok_or_else(|| McpError::Config(format!("环境变量引用未闭合：{input}")))?;
        let expression = &rest[2..close];
        let (name, default) = match expression.split_once(":-") {
            Some((name, default)) => (name, Some(default)),
            None => (expression, None),
        };
        if name.is_empty() {
            return Err(McpError::Config(format!("环境变量名为空：{input}")));
        }
        match env.lookup(name) {
            Some(value) if !value.is_empty() => output.push_str(&value),
            _ => match default {
                Some(default) => output.push_str(default),
                None => {
                    return Err(McpError::Config(format!(
                        "环境变量 {name} 未设置（可写成 ${{{name}:-默认值}}）"
                    )))
                }
            },
        }
        rest = &rest[close + 1..];
    }
    output.push_str(rest);
    Ok(output)
}

fn validate_server_name(name: &str) -> Result<(), McpError> {
    if name.trim().is_empty() {
        return Err(McpError::Config("Server 名不能为空".into()));
    }
    if name.chars().any(char::is_whitespace) {
        // 工具名会被拼成 `mcp__<server>__<tool>`，空白会让调用侧的解析与展示都变得可疑。
        return Err(McpError::Config(format!(
            "Server 名 `{name}` 不能包含空白字符"
        )));
    }
    if name.contains("__") {
        return Err(McpError::Config(format!(
            "Server 名 `{name}` 不能包含 `__`（与工具命名空间分隔符冲突）"
        )));
    }
    Ok(())
}

#[derive(Debug, Default, Deserialize)]
struct RawFile {
    #[serde(rename = "mcpServers", default)]
    servers: BTreeMap<String, RawServer>,
}

#[derive(Debug, Default, Deserialize)]
struct RawServer {
    #[serde(rename = "type", default)]
    kind: Option<String>,
    #[serde(default)]
    command: Option<String>,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    env: BTreeMap<String, String>,
    #[serde(default)]
    cwd: Option<String>,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    headers: BTreeMap<String, String>,
    #[serde(default)]
    disabled: bool,
}

impl RawServer {
    fn into_config(self, name: &str, env: &dyn EnvSource) -> Result<McpServerConfig, McpError> {
        let kind = self
            .kind
            .as_deref()
            .map(|kind| kind.trim().to_ascii_lowercase());
        match kind.as_deref() {
            Some("stdio") => self.into_stdio(name, env),
            Some("http") | Some("streamable-http") => self.into_http(name, env, false),
            Some("sse") => self.into_http(name, env, true),
            Some(other) => Err(McpError::Config(format!(
                "Server `{name}` 的 type `{other}` 不受支持（可选 stdio / http / sse）"
            ))),
            None => {
                if self.command.is_some() && self.url.is_some() {
                    return Err(McpError::Config(format!(
                        "Server `{name}` 同时写了 command 与 url，请用 type 明确传输方式"
                    )));
                }
                if self.command.is_some() {
                    self.into_stdio(name, env)
                } else if self.url.is_some() {
                    self.into_http(name, env, false)
                } else {
                    Err(McpError::Config(format!(
                        "Server `{name}` 缺少 command（stdio）或 url（http）"
                    )))
                }
            }
        }
    }

    fn into_stdio(self, name: &str, env: &dyn EnvSource) -> Result<McpServerConfig, McpError> {
        if self.url.is_some() {
            return Err(McpError::Config(format!(
                "Server `{name}` 声明为 stdio，却写了 url"
            )));
        }
        let command = self
            .command
            .as_deref()
            .map(str::trim)
            .filter(|command| !command.is_empty())
            .ok_or_else(|| McpError::Config(format!("Server `{name}` 缺少 command")))?;
        let command = expand_env(command, env)?;
        let mut args = Vec::with_capacity(self.args.len());
        for arg in &self.args {
            args.push(expand_env(arg, env)?);
        }
        let mut expanded_env = BTreeMap::new();
        for (key, value) in &self.env {
            expanded_env.insert(key.clone(), expand_env(value, env)?);
        }
        let cwd = match self
            .cwd
            .as_deref()
            .map(str::trim)
            .filter(|cwd| !cwd.is_empty())
        {
            Some(cwd) => Some(PathBuf::from(expand_env(cwd, env)?)),
            None => None,
        };
        Ok(McpServerConfig::Stdio(StdioServerConfig {
            name: name.to_string(),
            command,
            args,
            env: expanded_env,
            cwd,
        }))
    }

    fn into_http(
        self,
        name: &str,
        env: &dyn EnvSource,
        declared_sse: bool,
    ) -> Result<McpServerConfig, McpError> {
        if self.command.is_some() || !self.args.is_empty() {
            return Err(McpError::Config(format!(
                "Server `{name}` 声明为 http，却写了 command/args"
            )));
        }
        let url = self
            .url
            .as_deref()
            .map(str::trim)
            .filter(|url| !url.is_empty())
            .ok_or_else(|| McpError::Config(format!("Server `{name}` 缺少 url")))?;
        let url = expand_env(url, env)?;
        if !(url.starts_with("http://") || url.starts_with("https://")) {
            return Err(McpError::Config(format!(
                "Server `{name}` 的 url 必须以 http:// 或 https:// 开头"
            )));
        }
        let mut headers = BTreeMap::new();
        for (key, value) in &self.headers {
            headers.insert(key.clone(), expand_env(value, env)?);
        }
        Ok(McpServerConfig::Http(HttpServerConfig {
            name: name.to_string(),
            url,
            headers,
            declared_sse,
        }))
    }
}

// ---------------------------------------------------------------------------
// 面向 GUI 的编辑面（`mcp.config_get` / `mcp.config_upsert` / `mcp.config_remove`）
// ---------------------------------------------------------------------------
//
// 为什么编辑逻辑落在本模块而不是 `crates/core`：`mcp.json` 的格式、字段名、`${ENV}`
// 语义与「哪些组合非法」全在这里，GUI 写盘必须复用**同一份**校验，否则迟早出现
// 「面板能存、内核起不来」这种错配。这里刻意不引入第二套序列化结构——
// [`McpServerEntry`] 只是 [`RawServer`] 的「不展开版本」，写回时逐项拼 `Value`，
// 文件里我们不认识的键（`$schema`、别的 Server 的自定义字段）原样留着。

/// 校验用的「什么环境变量都有值」的环境源。
///
/// GUI 写盘只该校验**结构**：用户写 `${GITHUB_TOKEN}` 是为了在真正跑 Server 的那台
/// 机器上取值，本机没设这个变量不该阻止他把配置存下来（否则等于强迫他先配环境）。
/// 变量是否真的存在，由 `mcp.connect` 阶段的真实环境去判定。
struct LenientEnv;

impl EnvSource for LenientEnv {
    fn lookup(&self, _name: &str) -> Option<String> {
        Some("<env>".to_string())
    }
}

/// 一个待写入 `mcp.json` 的 Server 条目（**不做** `${ENV}` 展开）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct McpServerEntry {
    /// Server 名（`mcpServers` 的 key）。
    pub name: String,
    /// `stdio` / `http` / `sse` / `streamable-http`；空串表示文件里不写 `type`。
    pub transport: String,
    /// stdio：可执行文件。原样保留，可能含 `${ENV}`。
    pub command: Option<String>,
    /// stdio：参数。
    pub args: Vec<String>,
    /// stdio：追加环境变量。
    pub env: BTreeMap<String, String>,
    /// stdio：工作目录。
    pub cwd: Option<String>,
    /// http / sse：端点。
    pub url: Option<String>,
    /// http / sse：附加请求头。
    pub headers: BTreeMap<String, String>,
    /// 文件里写了 `"disabled": true`：内核装载时跳过，但条目仍留在文件里。
    pub disabled: bool,
}

impl McpServerEntry {
    /// 从 `mcpServers` 里的一项还原（不展开环境变量）。
    fn from_value(name: &str, value: &Value) -> Result<Self, McpError> {
        let raw: RawServer = serde_json::from_value(value.clone())
            .map_err(|err| McpError::Config(format!("Server `{name}` 结构不合法：{err}")))?;
        // 文件里没写 `type` 时按 `command` / `url` 推断，与 [`RawServer::into_config`]
        // 同一条规则：GUI 的下拉框要有东西可选，不能把「没写 type」显示成空。
        let transport = match raw
            .kind
            .as_deref()
            .map(|kind| kind.trim().to_ascii_lowercase())
            .filter(|kind| !kind.is_empty())
        {
            Some(kind) => kind,
            None if raw.command.is_some() => "stdio".to_string(),
            None if raw.url.is_some() => "http".to_string(),
            None => String::new(),
        };
        Ok(Self {
            name: name.to_string(),
            transport,
            command: raw.command,
            args: raw.args,
            env: raw.env,
            cwd: raw.cwd,
            url: raw.url,
            headers: raw.headers,
            disabled: raw.disabled,
        })
    }

    /// 拼回 `mcpServers` 里的一项。
    ///
    /// 只写**用户真的填了**的字段：GUI 里留空的 `cwd` / `headers` 不该在文件里留下一堆
    /// `null` 与空对象——手改文件的人会误以为那是显式声明。
    pub fn to_value(&self) -> Value {
        let mut object = Map::new();
        let kind = self.transport.trim().to_ascii_lowercase();
        if !kind.is_empty() {
            object.insert("type".to_string(), Value::String(kind));
        }
        if let Some(command) = self
            .command
            .as_deref()
            .map(str::trim)
            .filter(|command| !command.is_empty())
        {
            object.insert("command".to_string(), Value::String(command.to_string()));
        }
        if !self.args.is_empty() {
            object.insert(
                "args".to_string(),
                Value::Array(self.args.iter().cloned().map(Value::String).collect()),
            );
        }
        if !self.env.is_empty() {
            object.insert("env".to_string(), string_map(&self.env));
        }
        if let Some(cwd) = self
            .cwd
            .as_deref()
            .map(str::trim)
            .filter(|cwd| !cwd.is_empty())
        {
            object.insert("cwd".to_string(), Value::String(cwd.to_string()));
        }
        if let Some(url) = self
            .url
            .as_deref()
            .map(str::trim)
            .filter(|url| !url.is_empty())
        {
            object.insert("url".to_string(), Value::String(url.to_string()));
        }
        if !self.headers.is_empty() {
            object.insert("headers".to_string(), string_map(&self.headers));
        }
        if self.disabled {
            object.insert("disabled".to_string(), Value::Bool(true));
        }
        Value::Object(object)
    }

    /// 单条校验：只验这一条能不能被内核装载（变量按「都有值」处理）。
    pub fn validate(&self) -> Result<(), McpError> {
        validate_server_name(&self.name)?;
        let mut servers = Map::new();
        servers.insert(self.name.clone(), self.to_value());
        let text = Value::Object(Map::from_iter([(
            "mcpServers".to_string(),
            Value::Object(servers),
        )]))
        .to_string();
        McpConfig::parse_with_env(&text, &LenientEnv).map(|_| ())
    }
}

fn string_map(values: &BTreeMap<String, String>) -> Value {
    Value::Object(
        values
            .iter()
            .map(|(key, value)| (key.clone(), Value::String(value.clone())))
            .collect(),
    )
}

/// `mcp.json` 的可编辑视图：读 → 改一条 → 全量校验 → 原子写回。
///
/// 「全量校验」指改完之后把**整个文件**再解析一遍：只校验被改的那一条是不够的，
/// 因为写盘的目标是「内核下次启动能装载」，而装载是整体行为（有一条坏的就整份回退
/// 空配置，见 [`McpConfig::load_default`] 的调用方）。
pub struct McpConfigFile {
    path: PathBuf,
    root: Value,
    existed: bool,
}

impl McpConfigFile {
    /// 读文件；不存在时给出一个**空骨架**（不落盘，等真正 upsert 时才建文件）。
    pub fn load(path: PathBuf) -> Result<Self, McpError> {
        if !path.is_file() {
            return Ok(Self {
                path,
                root: json!({ "mcpServers": {} }),
                existed: false,
            });
        }
        let text = std::fs::read_to_string(&path)
            .map_err(|err| McpError::Config(format!("读取 {} 失败：{err}", path.display())))?;
        if text.trim().is_empty() {
            return Ok(Self {
                path,
                root: json!({ "mcpServers": {} }),
                existed: true,
            });
        }
        let root: Value = serde_json::from_str(&text)
            .map_err(|err| McpError::Config(format!("mcp.json 不是合法 JSON：{err}")))?;
        if !root.is_object() {
            return Err(McpError::Config("mcp.json 顶层必须是 JSON 对象".into()));
        }
        Ok(Self {
            path,
            root,
            existed: true,
        })
    }

    /// 配置文件路径。
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// 读进来的时候文件是否已存在。
    pub fn existed(&self) -> bool {
        self.existed
    }

    /// 当前内容（美化后的 JSON 文本），供面板「查看 / 复制」用。
    pub fn raw_text(&self) -> String {
        serde_json::to_string_pretty(&self.root).unwrap_or_else(|_| "{}".to_string())
    }

    /// 全部条目，按名字升序。
    pub fn entries(&self) -> Result<Vec<McpServerEntry>, McpError> {
        let servers = self.servers_snapshot()?;
        servers
            .iter()
            .map(|(name, value)| McpServerEntry::from_value(name, value))
            .collect()
    }

    /// 新增或覆盖一条。返回「原本是否已存在」。
    ///
    /// `replace = false` 时遇到同名直接拒绝：面板上的「新增」按钮不该悄悄顶掉别人的
    /// 配置，覆盖必须是另一个显式动作。
    pub fn upsert(&mut self, entry: &McpServerEntry, replace: bool) -> Result<bool, McpError> {
        entry.validate()?;
        let mut servers = self.servers_snapshot()?;
        let existed = servers.contains_key(&entry.name);
        if existed && !replace {
            return Err(McpError::Config(format!(
                "Server `{}` 已存在；要覆盖请用「保存」(替换) 而不是「新增」",
                entry.name
            )));
        }
        servers.insert(entry.name.clone(), entry.to_value());
        self.set_servers(servers);
        Ok(existed)
    }

    /// 删一条。返回「原本是否存在」。
    pub fn remove(&mut self, name: &str) -> Result<bool, McpError> {
        let mut servers = self.servers_snapshot()?;
        let removed = servers.remove(name).is_some();
        if removed {
            self.set_servers(servers);
        }
        Ok(removed)
    }

    /// 全量校验：整份文件能不能被内核装载（环境变量按「都有值」处理）。
    pub fn validate(&self) -> Result<McpConfig, McpError> {
        McpConfig::parse_with_env(&self.raw_text(), &LenientEnv)
    }

    /// 用**真实进程环境**再解析一遍，用于给出「某个变量本机没设置」这类告警。
    ///
    /// 失败不代表配置非法（结构上可能完全合法），调用方应把它当提示而不是拦截。
    pub fn validate_with_process_env(&self) -> Result<McpConfig, McpError> {
        McpConfig::parse(&self.raw_text())
    }

    /// 原子写回：同目录 `*.tmp` → `rename`。
    ///
    /// 半截文件会让内核下次启动整份配置回退空表，而「把配置写坏」正是这个面板最该
    /// 避免的后果；顺带保留缩进格式，让手改过的文件 diff 不至于全行变化。
    pub fn save(&self) -> Result<(), McpError> {
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent).map_err(|err| {
                McpError::Config(format!("创建目录 {} 失败：{err}", parent.display()))
            })?;
        }
        let mut text = serde_json::to_string_pretty(&self.root)
            .map_err(|err| McpError::Config(format!("序列化 mcp.json 失败：{err}")))?;
        text.push('\n');
        let temporary = self.path.with_extension("json.tmp");
        std::fs::write(&temporary, text.as_bytes())
            .map_err(|err| McpError::Config(format!("写入 {} 失败：{err}", temporary.display())))?;
        if let Err(err) = std::fs::rename(&temporary, &self.path) {
            let _ = std::fs::remove_file(&temporary);
            return Err(McpError::Config(format!(
                "替换 {} 失败：{err}",
                self.path.display()
            )));
        }
        Ok(())
    }

    fn servers_snapshot(&self) -> Result<BTreeMap<String, Value>, McpError> {
        let Some(servers) = self.root.get("mcpServers") else {
            return Ok(BTreeMap::new());
        };
        let Some(object) = servers.as_object() else {
            return Err(McpError::Config("mcp.json 的 mcpServers 必须是对象".into()));
        };
        Ok(object
            .iter()
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect())
    }

    fn set_servers(&mut self, servers: BTreeMap<String, Value>) {
        let object = servers.into_iter().collect::<Map<String, Value>>();
        // 顶层其它键原样保留：以后 `mcp.json` 真加了 `$schema` 之类，我们不该顺手删掉。
        match self.root.as_object_mut() {
            Some(root) => {
                root.insert("mcpServers".to_string(), Value::Object(object));
            }
            None => {
                self.root = json!({ "mcpServers": Value::Object(object) });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect()
    }

    fn parse_with(text: &str, pairs: &[(&str, &str)]) -> Result<McpConfig, McpError> {
        McpConfig::parse_with_env(text, &env(pairs))
    }

    #[test]
    fn parses_stdio_server_verbatim() {
        let config = parse_with(
            r#"{"mcpServers":{"fs":{"command":"npx","args":["-y","server-filesystem"],"cwd":"E:/work"}}}"#,
            &[],
        )
        .expect("parse");
        let server = config.server("fs").expect("fs");
        assert_eq!(server.transport_label(), "stdio");
        match server {
            McpServerConfig::Stdio(stdio) => {
                assert_eq!(stdio.command, "npx");
                assert_eq!(stdio.args, vec!["-y", "server-filesystem"]);
                assert_eq!(stdio.cwd, Some(PathBuf::from("E:/work")));
                assert!(stdio.env.is_empty());
            }
            other => panic!("期望 stdio，得到 {other:?}"),
        }
    }

    #[test]
    fn parses_http_server_and_keeps_declared_sse() {
        let config = parse_with(
            r#"{"mcpServers":{"gh":{"type":"http","url":"https://example.com/mcp","headers":{"Authorization":"Bearer t"}},"legacy":{"type":"sse","url":"https://example.com/sse"}}}"#,
            &[],
        )
        .expect("parse");
        match config.server("gh").expect("gh") {
            McpServerConfig::Http(http) => {
                assert_eq!(http.headers["Authorization"], "Bearer t");
                assert!(!http.declared_sse);
            }
            other => panic!("期望 http，得到 {other:?}"),
        }
        match config.server("legacy").expect("legacy") {
            McpServerConfig::Http(http) => assert!(http.declared_sse),
            other => panic!("期望 http，得到 {other:?}"),
        }
    }

    #[test]
    fn expands_env_in_command_args_env_and_headers() {
        let config = parse_with(
            r#"{
                "mcpServers": {
                    "fs": {"command":"${BIN}","args":["${ROOT:-E:/fallback}","$$literal"],"env":{"TOKEN":"${TOKEN}"}},
                    "gh": {"type":"http","url":"https://${HOST}/mcp","headers":{"Authorization":"Bearer ${TOKEN}"}}
                }
            }"#,
            &[("BIN", "npx"), ("TOKEN", "s3cret"), ("HOST", "example.com")],
        )
        .expect("parse");
        match config.server("fs").expect("fs") {
            McpServerConfig::Stdio(stdio) => {
                assert_eq!(stdio.command, "npx");
                assert_eq!(stdio.args, vec!["E:/fallback", "$literal"]);
                assert_eq!(stdio.env["TOKEN"], "s3cret");
            }
            other => panic!("期望 stdio，得到 {other:?}"),
        }
        match config.server("gh").expect("gh") {
            McpServerConfig::Http(http) => {
                assert_eq!(http.url, "https://example.com/mcp");
                assert_eq!(http.headers["Authorization"], "Bearer s3cret");
            }
            other => panic!("期望 http，得到 {other:?}"),
        }
    }

    #[test]
    fn missing_env_without_default_is_a_config_error() {
        let err = parse_with(
            r#"{"mcpServers":{"fs":{"command":"${MCP_MISSING_BIN}"}}}"#,
            &[],
        )
        .expect_err("must fail");
        assert!(matches!(err, McpError::Config(_)), "{err}");
        assert!(err.to_string().contains("MCP_MISSING_BIN"), "{err}");
    }

    #[test]
    fn empty_env_value_uses_default() {
        let expanded = expand_env("value=${EMPTY:-fallback}", &env(&[("EMPTY", "")])).expect("ok");
        assert_eq!(expanded, "value=fallback");
    }

    #[test]
    fn unclosed_placeholder_is_a_config_error() {
        let err = expand_env("${TOKEN", &env(&[("TOKEN", "x")])).expect_err("must fail");
        assert!(matches!(err, McpError::Config(_)), "{err}");
    }

    #[test]
    fn bare_dollar_is_kept() {
        let expanded = expand_env("cost=5$ price=$", &env(&[])).expect("ok");
        assert_eq!(expanded, "cost=5$ price=$");
    }

    #[test]
    fn debug_output_never_leaks_secret_values() {
        let config = parse_with(
            r#"{"mcpServers":{"fs":{"command":"npx","env":{"TOKEN":"s3cret"}},"gh":{"type":"http","url":"https://example.com/mcp","headers":{"Authorization":"Bearer s3cret"}}}}"#,
            &[],
        )
        .expect("parse");
        let text = format!("{:?}", config);
        assert!(!text.contains("s3cret"), "配置 Debug 泄漏了密钥：{text}");
        assert!(text.contains("TOKEN"), "{text}");
        assert!(text.contains("Authorization"), "{text}");
    }

    #[test]
    fn rejects_conflicting_transport_fields() {
        let err = parse_with(
            r#"{"mcpServers":{"bad":{"command":"npx","url":"https://example.com/mcp"}}}"#,
            &[],
        )
        .expect_err("must fail");
        assert!(err.to_string().contains("type"), "{err}");

        let err = parse_with(
            r#"{"mcpServers":{"bad":{"type":"stdio","command":"npx","url":"https://example.com/mcp"}}}"#,
            &[],
        )
        .expect_err("must fail");
        assert!(err.to_string().contains("stdio"), "{err}");
    }

    #[test]
    fn rejects_unknown_type() {
        let err = parse_with(
            r#"{"mcpServers":{"bad":{"type":"websocket","url":"ws://example.com"}}}"#,
            &[],
        )
        .expect_err("must fail");
        assert!(err.to_string().contains("websocket"), "{err}");
    }

    #[test]
    fn rejects_server_without_transport_fields() {
        let err =
            parse_with(r#"{"mcpServers":{"bad":{"args":["-y"]}}}"#, &[]).expect_err("must fail");
        assert!(err.to_string().contains("command"), "{err}");
    }

    #[test]
    fn rejects_non_http_url() {
        let err = parse_with(
            r#"{"mcpServers":{"bad":{"type":"http","url":"ftp://example.com/mcp"}}}"#,
            &[],
        )
        .expect_err("must fail");
        assert!(err.to_string().contains("http://"), "{err}");
    }

    #[test]
    fn rejects_server_name_with_namespace_separator_or_space() {
        for name in ["a__b", "a b"] {
            let text = format!(r#"{{"mcpServers":{{"{name}":{{"command":"npx"}}}}}}"#);
            let err = parse_with(&text, &[]).expect_err("must fail");
            assert!(matches!(err, McpError::Config(_)), "{name}: {err}");
        }
    }

    #[test]
    fn disabled_server_is_skipped() {
        let config = parse_with(
            r#"{"mcpServers":{"off":{"command":"npx","disabled":true},"on":{"command":"npx"}}}"#,
            &[],
        )
        .expect("parse");
        assert!(config.server("off").is_none());
        assert!(config.server("on").is_some());
    }

    #[test]
    fn empty_object_yields_no_servers() {
        let config = parse_with("{}", &[]).expect("parse");
        assert!(config.is_empty());
    }

    #[test]
    fn unknown_field_is_tolerated() {
        let config = parse_with(
            r#"{"mcpServers":{"fs":{"command":"npx","note":"自定义备注"}},"comment":"x"}"#,
            &[],
        )
        .expect("parse");
        assert!(config.server("fs").is_some());
    }

    #[test]
    fn loads_from_file_and_reports_missing_file() {
        let mut path = std::env::temp_dir();
        path.push(format!(
            "ai-ide-mcp-config-{}-{}.json",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("clock")
                .as_nanos()
        ));
        std::fs::write(&path, r#"{"mcpServers":{"fs":{"command":"npx"}}}"#).expect("write");
        let config = McpConfig::load_from(&path).expect("load");
        assert!(config.server("fs").is_some());
        std::fs::remove_file(&path).expect("cleanup");

        let err = McpConfig::load_from(&path).expect_err("已删除，必须失败");
        assert!(err.to_string().contains("读取"), "{err}");
    }

    #[test]
    fn config_path_prefers_override_then_appdata_then_xdg_then_home() {
        let home = PathBuf::from("C:/Users/tester");
        assert_eq!(
            resolve_config_path(
                Some("D:/cfg/mcp.json"),
                Some("C:/AppData"),
                None,
                Some(&home)
            ),
            Some(PathBuf::from("D:/cfg/mcp.json"))
        );
        assert_eq!(
            resolve_config_path(None, Some("C:/AppData"), Some("/xdg"), Some(&home)),
            Some(PathBuf::from("C:/AppData").join("ai-ide").join("mcp.json"))
        );
        assert_eq!(
            resolve_config_path(None, None, Some("/xdg"), Some(&home)),
            Some(PathBuf::from("/xdg").join("ai-ide").join("mcp.json"))
        );
        assert_eq!(
            resolve_config_path(None, None, None, Some(&home)),
            Some(home.join(".config").join("ai-ide").join("mcp.json"))
        );
        assert_eq!(resolve_config_path(None, None, None, None), None);
    }
}
