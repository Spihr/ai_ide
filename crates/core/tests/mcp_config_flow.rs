//! `mcp.config_*` 端到端测试（M7 切片三）。
//!
//! 和 `mcp_flow` 一样跑真内核子进程，但这里被验的不是连接，而是**写盘**：
//! `config_get` / `config_upsert` / `config_remove` 到底有没有把 `mcp.json` 改对、
//! 改完之后运行期的管理器有没有跟着换配置、坏文件上会不会手滑覆盖。
//!
//! 进程内单测已经覆盖了 `McpConfigFile` 的 upsert / remove / save 细节（`crates/mcp`），
//! 这一层只钉三件黑盒才能看到的事：
//!
//! 1. 写下去的文件是**内核下次启动真的能装载**的那份（字段齐、其它条目没被抹掉）；
//! 2. 写完之后**不用重启**：`mcp.servers` 立刻能列出新条目——热重载没接上的话，
//!    用户会以为「保存没生效」，然后反复保存；
//! 3. 失败一律 `8008`，且**文件一个字节都不动**（坏文件、同名未声明覆盖）。

mod common;

use common::{Core, TempDataDir};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// `MCP_CONFIG_FAILED`（`crates/protocol/src/error.rs`）。
const CONFIG_FAILED: i64 = 8008;

fn mock_server() -> PathBuf {
    let exe = std::env::current_exe().expect("取当前测试进程路径");
    let dir = exe
        .parent()
        .and_then(|deps| deps.parent())
        .expect("定位 target 目录");
    let name = if cfg!(windows) {
        "mcp-mock-server.exe"
    } else {
        "mcp-mock-server"
    };
    let path = dir.join(name);
    assert!(
        path.is_file(),
        "mock Server 未构建：{}（先跑 cargo build -p ai-ide-mcp --bin mcp-mock-server）",
        path.display()
    );
    path
}

/// 起内核，配置文件指向 `<data>/mcp.json`，内容由 `text` 决定（`None` 表示不建文件）。
fn boot(tag: &str, text: Option<&str>) -> (Core, TempDataDir, PathBuf) {
    let data = TempDataDir::new(tag);
    let config = data.root.join("mcp.json");
    if let Some(text) = text {
        std::fs::write(&config, text).expect("写 mcp.json");
    }
    let mut core = Core::spawn_with_env(
        &data.root,
        &[("AI_IDE_MCP_CONFIG", &config.display().to_string())],
    );
    core.capabilities();
    (core, data, config)
}

/// 一条 stdio mock Server 的配置文本。
fn one_mock() -> String {
    json!({
        "mcpServers": {
            "mock": {
                "type": "stdio",
                "command": mock_server().display().to_string(),
                "args": ["ok"],
            }
        }
    })
    .to_string()
}

fn file_json(path: &Path) -> Value {
    let text = std::fs::read_to_string(path).expect("读 mcp.json");
    serde_json::from_str(&text).expect("mcp.json 必须是合法 JSON")
}

fn server_names(list: &Value) -> Vec<String> {
    list["servers"]
        .as_array()
        .expect("servers 应是数组")
        .iter()
        .map(|item| item["name"].as_str().expect("应有 name").to_string())
        .collect()
}

#[test]
fn config_get_reports_missing_file_without_creating_it() {
    let (mut core, _data, config) = boot("mcp-config-missing", None);

    let result = core.ok("mcp.config_get", json!({}));
    assert_eq!(result["exists"], json!(false));
    assert_eq!(result["valid"], json!(true));
    assert_eq!(result["servers"], json!([]));
    // 原文回的是可直接编辑的空骨架 `{"mcpServers": {}}`，不是空串：面板的编辑器
    // 拿到空串会显示一片空白，用户还得自己敲大括号。
    assert_eq!(
        result["raw_text"].as_str().unwrap().trim(),
        "{\n  \"mcpServers\": {}\n}".trim()
    );
    assert_eq!(
        result["path"].as_str().unwrap(),
        config.display().to_string()
    );
    // 只读接口不能顺手建文件：否则「打开面板」就等于在用户机器上写盘。
    assert!(!config.exists(), "config_get 不该创建 mcp.json");
}

#[test]
fn upsert_writes_file_and_hot_reloads_the_manager() {
    let (mut core, _data, config) = boot("mcp-config-upsert", Some(&one_mock()));

    let before = server_names(&core.ok("mcp.servers", json!({})));
    assert_eq!(before, vec!["mock".to_string()]);

    let result = core.ok(
        "mcp.config_upsert",
        json!({
            "server": {
                "name": "extra",
                "transport": "stdio",
                "command": mock_server().display().to_string(),
                "args": ["ok"],
                // 用真实存在的变量：占位符在装载时才展开，写盘必须保留 `${PATH}`
                // 原文，否则 token 会以明文落进文件。
                "env": { "TOKEN": "${PATH}" },
                "headers": {},
                "disabled": false,
            },
            "replace": false,
        }),
    );

    assert_eq!(result["replaced"], json!(false));
    assert_eq!(result["server"]["name"], json!("extra"));
    assert_eq!(result["warnings"], json!([]));

    // 落盘的那份要①包含新条目②保留旧条目③`${ENV}` 不展开（写盘时保留占位符，
    // 展开是装载时的事，否则 token 会以明文躺在文件里）。
    let file = file_json(&config);
    let servers = &file["mcpServers"];
    assert_eq!(
        servers["extra"]["command"].as_str().unwrap(),
        mock_server().display().to_string()
    );
    assert_eq!(servers["extra"]["env"]["TOKEN"], json!("${PATH}"));
    assert!(servers["mock"].is_object(), "旧条目被顺手抹掉了：{file}");

    // 热重载：不重启内核就能看到新条目。
    let after = server_names(&core.ok("mcp.servers", json!({})));
    assert_eq!(after, vec!["extra".to_string(), "mock".to_string()]);
}

#[test]
fn upsert_refuses_same_name_without_replace_and_leaves_file_alone() {
    let (mut core, _data, config) = boot("mcp-config-conflict", Some(&one_mock()));
    let before = std::fs::read_to_string(&config).expect("读 mcp.json");

    let code = core.error_code(
        "mcp.config_upsert",
        json!({
            "server": {
                "name": "mock",
                "transport": "stdio",
                "command": "definitely-not-a-real-command",
                "args": [],
                "env": {},
                "headers": {},
                "disabled": false,
            },
            "replace": false,
        }),
    );
    assert_eq!(code, CONFIG_FAILED);
    // 拒写就是拒写：不能「先写一半再报错」。
    assert_eq!(
        std::fs::read_to_string(&config).expect("读 mcp.json"),
        before,
        "被拒的写入改了文件"
    );

    // 显式 replace 才覆盖。
    let replaced = core.ok(
        "mcp.config_upsert",
        json!({
            "server": {
                "name": "mock",
                "transport": "stdio",
                "command": mock_server().display().to_string(),
                "args": ["ok", "verbose"],
                "env": {},
                "headers": {},
                "disabled": false,
            },
            "replace": true,
        }),
    );
    assert_eq!(replaced["replaced"], json!(true));
    let file = file_json(&config);
    assert_eq!(file["mcpServers"]["mock"]["args"], json!(["ok", "verbose"]));
}

#[test]
fn broken_file_is_reported_and_never_overwritten() {
    let broken = "{\"mcpServers\": {\"mock\": {\"command\": ";
    let (mut core, _data, config) = boot("mcp-config-broken", Some(broken));

    let got = core.ok("mcp.config_get", json!({}));
    assert_eq!(got["exists"], json!(true));
    assert_eq!(got["valid"], json!(false));
    assert!(!got["error"].as_str().unwrap().is_empty());
    // 原文必须回给面板：坏文件时它是唯一能拿去修的东西。
    assert_eq!(got["raw_text"].as_str().unwrap(), broken);
    assert_eq!(got["servers"], json!([]));

    let code = core.error_code(
        "mcp.config_upsert",
        json!({
            "server": {
                "name": "fs",
                "transport": "stdio",
                "command": "cmd",
                "args": [],
                "env": {},
                "headers": {},
                "disabled": false,
            },
            "replace": false,
        }),
    );
    assert_eq!(code, CONFIG_FAILED);
    assert_eq!(
        std::fs::read_to_string(&config).expect("读 mcp.json"),
        broken,
        "坏文件被覆盖了：用户手写的内容会被整份抹掉"
    );
}

#[test]
fn upsert_rejects_entries_that_would_not_load() {
    let (mut core, _data, config) = boot("mcp-config-invalid", Some(&one_mock()));
    let before = std::fs::read_to_string(&config).expect("读 mcp.json");

    // stdio 没有 command：写进去内核下次就整份配置回退空表，所以宁可不写。
    let code = core.error_code(
        "mcp.config_upsert",
        json!({
            "server": {
                "name": "broken",
                "transport": "stdio",
                "args": [],
                "env": {},
                "headers": {},
                "disabled": false,
            },
            "replace": false,
        }),
    );
    assert_eq!(code, CONFIG_FAILED);
    assert_eq!(
        std::fs::read_to_string(&config).expect("读 mcp.json"),
        before
    );
}

#[test]
fn remove_drops_entry_disconnects_and_is_idempotent() {
    let (mut core, _data, config) = boot("mcp-config-remove", Some(&one_mock()));

    // 先连上，这样才验得到「删除会连带断开」。
    core.ok("mcp.connect", json!({ "server": "mock" }));

    let result = core.ok("mcp.config_remove", json!({ "server": "mock" }));
    assert_eq!(result["removed"], json!(true));
    assert_eq!(result["disconnected"], json!(true));
    assert!(result["removed_tools"].as_u64().unwrap() > 0, "{result}");

    let file = file_json(&config);
    assert!(
        file["mcpServers"].get("mock").is_none(),
        "条目还在文件里：{file}"
    );
    // 热重载：清单里也没有了。
    assert_eq!(
        server_names(&core.ok("mcp.servers", json!({}))),
        Vec::<String>::new()
    );

    // 再删一次：幂等，`removed = false` 而不是报错。
    let again = core.ok("mcp.config_remove", json!({ "server": "mock" }));
    assert_eq!(again["removed"], json!(false));
    assert_eq!(again["warnings"], json!([]));
}
