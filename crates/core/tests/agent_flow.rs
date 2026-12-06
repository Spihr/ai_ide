//! M9 P0：`agent.start` 的会话绑定、消息落库与运行树查询。
//!
//! 这里刻意不搭假上游：Provider 指向一个必然连不上的回环端口，模型调用会立刻失败，
//! 但「受理 → 建会话 → 写用户消息 → 登记运行 → 收尾落库」这条链路完全不需要模型。
//! 它验证的是 P0-05 的持久化语义，而不是模型回复质量。

mod common;

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use common::{unique_temp_dir, Core, TempDataDir, PLAINTEXT_KEY};
use serde_json::{json, Value};

const MODEL: &str = "agent-flow-model";

fn setup_provider(core: &mut Core) -> String {
    setup_provider_at(core, "http://127.0.0.1:1/v1", "不可达上游")
}

fn setup_provider_at(core: &mut Core, base_url: &str, name: &str) -> String {
    let created = core.ok(
        "provider.upsert",
        json!({
            "name": name,
            "protocol": "openai_chat_completions",
            "base_url": base_url,
            "api_key": PLAINTEXT_KEY,
            "timeout_ms": 3_000,
        }),
    );
    let provider_id = created["provider_id"]
        .as_str()
        .expect("provider_id 是字符串")
        .to_string();
    core.ok(
        "model.upsert",
        json!({
            "provider_id": provider_id,
            "model_id": MODEL,
            "display_name": "Agent 流程模型",
            "caps": { "streaming": true, "tools": true, "reasoning": false, "vision": false },
        }),
    );
    provider_id
}

fn start_agent(core: &mut Core, provider_id: &str, session_id: Option<&str>, goal: &str) -> Value {
    core.ok(
        "agent.start",
        json!({
            "session_id": session_id,
            "model_ref": { "provider_id": provider_id, "model_id": MODEL },
            "goal": goal,
            "mode": "agent",
            "context_refs": [],
            "max_steps": 2,
        }),
    )
}

fn start_agent_with_profile(
    core: &mut Core,
    provider_id: &str,
    profile_id: &str,
    goal: &str,
) -> Value {
    core.ok(
        "agent.start",
        json!({
            "session_id": null,
            "model_ref": { "provider_id": provider_id, "model_id": MODEL },
            "goal": goal,
            "mode": "agent",
            "context_refs": [],
            "profile_id": profile_id,
        }),
    )
}

fn wait_finished(core: &mut Core) -> Value {
    let event = core.wait_notification("agent.finished");
    event["params"].clone()
}

/// 等指定 run 的 finished；父子 run 都会发事件，不能拿到第一条就当成父的。
fn wait_finished_for(core: &mut Core, run_id: &str) -> Value {
    loop {
        let event = core.wait_notification("agent.finished");
        if event["params"]["run_id"] == json!(run_id) {
            return event["params"].clone();
        }
    }
}

#[test]
fn agent_start_binds_session_persists_messages_and_lists_runs() {
    let data = TempDataDir::new("agent-flow");
    let workspace = unique_temp_dir("ai-ide-agent-flow", "ws");
    let mut core = Core::spawn(&data.root);
    let provider_id = setup_provider(&mut core);

    core.ok(
        "workspace.open",
        json!({ "path": workspace.display().to_string() }),
    );

    let unknown = core.error_code(
        "agent.start",
        json!({
            "session_id": null,
            "model_ref": { "provider_id": provider_id, "model_id": MODEL },
            "goal": "不存在的预设",
            "mode": "agent",
            "context_refs": [],
            "profile_id": "nope",
        }),
    );
    assert_eq!(unknown, 4101, "未知 profile 应回 4101");

    let first = start_agent(&mut core, &provider_id, None, "先看 README");
    let first_run = first["run_id"].as_str().expect("run_id").to_string();
    let session_id = first["session_id"]
        .as_str()
        .expect("内核应自动建会话并回填 session_id")
        .to_string();
    let first_user_message = first["user_message_id"]
        .as_str()
        .expect("内核应代写用户消息")
        .to_string();

    let finished = wait_finished(&mut core);
    assert_eq!(finished["run_id"], json!(first_run));
    assert_eq!(finished["status"], json!("failed"), "上游不可达应如实失败");

    // 事件面：至少应看到 started 与 step（thinking / final），且 seq 从 1 起。
    let methods = core
        .events()
        .iter()
        .filter_map(|event| event["method"].as_str())
        .collect::<Vec<_>>();
    assert!(
        methods.contains(&"agent.started"),
        "缺少 agent.started: {methods:?}"
    );
    assert!(
        methods.contains(&"agent.step"),
        "缺少 agent.step: {methods:?}"
    );
    let step = core
        .events()
        .iter()
        .find(|event| event["method"] == json!("agent.step"))
        .expect("agent.step");
    assert!(step["params"]["seq"].as_u64().unwrap_or(0) >= 1);
    assert!(step["params"]["run_id"] == json!(first_run));

    let runs = core.ok(
        "agent.list",
        json!({ "session_id": session_id, "limit": 10 }),
    );
    let list = runs["runs"].as_array().expect("runs 是数组");
    assert_eq!(list.len(), 1, "一次运行应只有一条记录");
    assert_eq!(list[0]["run_id"], json!(first_run));
    assert_eq!(list[0]["session_id"], json!(session_id));
    assert_eq!(list[0]["status"], json!("failed"));
    assert_eq!(list[0]["agent_id"], json!("lead"));
    assert_eq!(list[0]["profile_id"], json!("lead"));
    assert!(list[0]["finished_at_ms"].is_number());

    let messages = core.ok("session.messages", json!({ "session_id": session_id }));
    let messages = messages["messages"].as_array().expect("messages 是数组");
    assert_eq!(messages.len(), 1, "模型没回话，库里应只有用户目标");
    assert_eq!(messages[0]["message_id"], json!(first_user_message));
    assert_eq!(messages[0]["role"], json!("user"));
    assert_eq!(messages[0]["content"], json!("先看 README"));
    assert_eq!(messages[0]["agent_id"], json!("lead"));
    assert_eq!(messages[0]["run_id"], json!(first_run));

    // 第二轮必须落在同一条会话里：这是「接着聊」的最小前提。
    let second = start_agent(
        &mut core,
        &provider_id,
        Some(&session_id),
        "再看 package.json",
    );
    assert_eq!(second["session_id"], json!(session_id));
    let second_run = second["run_id"].as_str().expect("run_id").to_string();
    assert_ne!(second_run, first_run);
    let _ = wait_finished(&mut core);

    let runs = core.ok(
        "agent.list",
        json!({ "session_id": session_id, "limit": 10 }),
    );
    assert_eq!(runs["runs"].as_array().expect("runs").len(), 2);

    // M9 P1-06：运行详情 + 子 run 列表；未知 run 回 4102。
    let got = core.ok("agent.get", json!({ "run_id": first_run }));
    assert_eq!(got["run"]["run_id"], json!(first_run));
    assert_eq!(got["run"]["status"], json!("failed"));
    assert_eq!(got["children"].as_array().expect("children").len(), 0);
    assert_eq!(
        core.error_code("agent.get", json!({ "run_id": "missing-run" })),
        4102
    );
    // 已结束的 run 不再收消息。
    assert_eq!(
        core.error_code(
            "agent.send",
            json!({ "run_id": first_run, "text": "还在吗" })
        ),
        4102
    );

    let messages = core.ok("session.messages", json!({ "session_id": session_id }));
    let messages = messages["messages"].as_array().expect("messages");
    assert_eq!(messages.len(), 2, "两轮用户目标都应落库");
    assert_eq!(messages[1]["content"], json!("再看 package.json"));
    assert_eq!(messages[1]["run_id"], json!(second_run));

    let _ = std::fs::remove_dir_all(&workspace);
}

// ---------------------------------------------------------------------------
// 假 OpenAI 兼容上游：第一次回 tool_call，第二次回正文。
// ---------------------------------------------------------------------------

struct MockProvider {
    base_url: String,
    seen: Arc<Mutex<Vec<String>>>,
    stop: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

#[derive(Clone)]
enum MockMode {
    Tool {
        tool: String,
        arguments: String,
    },
    SlowTool {
        tool: String,
        arguments: String,
        delay: Duration,
    },
    Orchestration,
}

impl MockProvider {
    fn start() -> Self {
        Self::start_with("read", json!({ "path": "README.md" }))
    }

    fn start_with(tool: &str, arguments: Value) -> Self {
        Self::start_mode(MockMode::Tool {
            tool: tool.to_string(),
            arguments: arguments.to_string(),
        })
    }

    fn start_orchestration() -> Self {
        Self::start_mode(MockMode::Orchestration)
    }

    fn start_slow_with(tool: &str, arguments: Value, delay: Duration) -> Self {
        Self::start_mode(MockMode::SlowTool {
            tool: tool.to_string(),
            arguments: arguments.to_string(),
            delay,
        })
    }

    fn start_mode(mode: MockMode) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("绑定回环端口");
        let port = listener.local_addr().expect("本地地址").port();
        listener.set_nonblocking(true).expect("非阻塞监听");
        let seen = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let counter = Arc::new(AtomicUsize::new(0));
        let accepting_stop = Arc::clone(&stop);
        let accepting_seen = Arc::clone(&seen);
        let accepting_counter = Arc::clone(&counter);
        let accepting_mode = mode.clone();
        let join = std::thread::spawn(move || {
            while !accepting_stop.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let seen = Arc::clone(&accepting_seen);
                        let counter = Arc::clone(&accepting_counter);
                        let mode = accepting_mode.clone();
                        std::thread::spawn(move || {
                            let _ = serve(stream, seen, counter, mode);
                        });
                    }
                    Err(err)
                        if matches!(
                            err.kind(),
                            std::io::ErrorKind::WouldBlock
                                | std::io::ErrorKind::Interrupted
                                | std::io::ErrorKind::ConnectionAborted
                        ) =>
                    {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });
        Self {
            base_url: format!("http://127.0.0.1:{port}/v1"),
            seen,
            stop,
            join: Some(join),
        }
    }

    fn bodies(&self) -> Vec<String> {
        self.seen.lock().expect("请求记录锁").clone()
    }
}

impl Drop for MockProvider {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

fn tool_frames(id: &str, name: &str, arguments: &str) -> Vec<Value> {
    vec![
        json!({
            "choices": [{
                "index": 0,
                "delta": {
                    "tool_calls": [{
                        "index": 0,
                        "id": id,
                        "function": { "name": name, "arguments": arguments }
                    }]
                }
            }]
        }),
        json!({"choices": [{"index": 0, "delta": {}, "finish_reason": "tool_calls"}],
               "usage": {"prompt_tokens": 10, "completion_tokens": 5}}),
    ]
}

fn text_frames(text: &str) -> Vec<Value> {
    vec![
        json!({"choices": [{"index": 0, "delta": {"content": text}}]}),
        json!({"choices": [{"index": 0, "delta": {}, "finish_reason": "stop"}],
               "usage": {"prompt_tokens": 10, "completion_tokens": 5}}),
    ]
}

/// 按请求内容决定下一步：父 Agent 先 spawn，再 wait（不传 run_id），最后收尾；
/// 子 Agent 直接回摘要。不按请求序号，避免父子请求并发时错位。
fn orchestration_frames(body: &str) -> Vec<Value> {
    let request: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    let messages = request["messages"].as_array().cloned().unwrap_or_default();
    let system = messages
        .iter()
        .filter(|message| message["role"] == json!("system"))
        .filter_map(|message| message["content"].as_str())
        .collect::<Vec<_>>()
        .join("\n");

    if system.contains("只读探索 Agent") {
        return text_frames("子 Agent 找到了入口：src/main.ts:12");
    }
    let tool_text = messages
        .iter()
        .filter(|message| message["role"] == json!("tool"))
        .filter_map(|message| message["content"].as_str())
        .collect::<Vec<_>>()
        .join("\n");
    let spawned = tool_text.matches("<spawned").count();
    let children_done = tool_text.matches("<child").count();
    if children_done >= 2 {
        return text_frames("父 Agent 已收到两个子 Agent 摘要");
    }
    if spawned >= 2 {
        return tool_frames("call-wait", "wait_agent", "{}");
    }
    if spawned == 1 {
        return tool_frames(
            "call-spawn-2",
            "spawn_agent",
            r#"{"profile_id":"explore","goal":"找测试"}"#,
        );
    }
    tool_frames(
        "call-spawn",
        "spawn_agent",
        r#"{"profile_id":"explore","goal":"找入口"}"#,
    )
}

fn serve(
    mut stream: TcpStream,
    seen: Arc<Mutex<Vec<String>>>,
    counter: Arc<AtomicUsize>,
    mode: MockMode,
) -> std::io::Result<()> {
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    let mut raw = Vec::new();
    let mut buf = [0u8; 4096];
    let header_end = loop {
        let n = stream.read(&mut buf)?;
        if n == 0 {
            return Ok(());
        }
        raw.extend_from_slice(&buf[..n]);
        if let Some(pos) = raw.windows(4).position(|window| window == b"\r\n\r\n") {
            break pos;
        }
    };
    let head = String::from_utf8_lossy(&raw[..header_end]).to_string();
    let content_length = head
        .lines()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.eq_ignore_ascii_case("content-length")
                .then(|| value.trim().parse::<usize>().ok())
                .flatten()
        })
        .unwrap_or(0);
    while raw.len() < header_end + 4 + content_length {
        let n = stream.read(&mut buf)?;
        if n == 0 {
            break;
        }
        raw.extend_from_slice(&buf[..n]);
    }
    let body_start = header_end + 4;
    let body_end = (body_start + content_length).min(raw.len());
    let body = String::from_utf8_lossy(&raw[body_start..body_end]).to_string();
    seen.lock().expect("请求记录锁").push(body.clone());

    let index = counter.fetch_add(1, Ordering::SeqCst);
    let frames: Vec<Value> = match mode {
        MockMode::Tool { tool, arguments } => {
            if index == 0 {
                tool_frames("call-1", &tool, &arguments)
            } else {
                text_frames("done")
            }
        }
        MockMode::SlowTool {
            tool,
            arguments,
            delay,
        } => {
            if index == 0 {
                std::thread::sleep(delay);
                tool_frames("call-slow", &tool, &arguments)
            } else {
                text_frames("done")
            }
        }
        MockMode::Orchestration => orchestration_frames(&body),
    };
    let mut payload = String::new();
    for frame in frames {
        payload.push_str("data: ");
        payload.push_str(&frame.to_string());
        payload.push_str("\n\n");
    }
    payload.push_str("data: [DONE]\n\n");

    let response = format!(
        "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{payload}",
        payload.len()
    );
    stream.write_all(response.as_bytes())?;
    stream.flush()
}

#[test]
fn agent_run_persists_tool_call_and_result_pair() {
    let data = TempDataDir::new("agent-tools");
    let workspace = unique_temp_dir("ai-ide-agent-tools", "ws");
    std::fs::write(workspace.join("README.md"), "hello from mock\n").expect("写 README");
    std::fs::write(workspace.join("AGENTS.md"), "RULES-MARKER 先读 README\n").expect("写规则");
    std::fs::create_dir_all(workspace.join(".aiide/skills/review")).expect("技能目录");
    std::fs::write(
        workspace.join(".aiide/skills/review/SKILL.md"),
        "---\nname: Review\ndescription: 审查清单\n---\n先看错误处理\n",
    )
    .expect("写技能");
    let upstream = MockProvider::start();
    let mut core = Core::spawn(&data.root);
    let provider_id = setup_provider_at(&mut core, &upstream.base_url, "脚本化上游");

    core.ok(
        "workspace.open",
        json!({ "path": workspace.display().to_string() }),
    );

    let started = start_agent(&mut core, &provider_id, None, "读 README 并总结");
    let session_id = started["session_id"]
        .as_str()
        .expect("session_id")
        .to_string();
    let run_id = started["run_id"].as_str().expect("run_id").to_string();
    let finished = wait_finished(&mut core);
    assert_eq!(finished["status"], json!("completed"));
    assert_eq!(finished["summary"], json!("done"));

    let messages = core.ok("session.messages", json!({ "session_id": session_id }));
    let messages = messages["messages"].as_array().expect("messages");
    assert_eq!(
        messages.len(),
        4,
        "user / assistant(tool_calls) / tool / assistant"
    );
    assert_eq!(messages[0]["role"], json!("user"));
    assert_eq!(messages[1]["role"], json!("assistant"));
    assert_eq!(messages[1]["tool_calls"][0]["name"], json!("read"));
    assert_eq!(messages[2]["role"], json!("tool"));
    assert_eq!(
        messages[2]["tool_call_id"], messages[1]["tool_calls"][0]["id"],
        "tool 结果必须回应同一个 call id"
    );
    assert!(
        messages[2]["content"]
            .as_str()
            .unwrap_or_default()
            .contains("hello from mock"),
        "工具结果应包含文件正文：{}",
        messages[2]["content"]
    );
    assert_eq!(messages[3]["role"], json!("assistant"));
    assert_eq!(messages[3]["content"], json!("done"));
    assert_eq!(messages[1]["run_id"], json!(run_id));

    // 第二次模型请求必须带着 tool 结果回灌，而不是只把工具调用记在库里。
    let bodies = upstream.bodies();
    assert_eq!(bodies.len(), 2, "应发生两次模型请求");
    assert!(
        bodies[0].contains("RULES-MARKER"),
        "首轮请求应注入 AGENTS.md：{}",
        bodies[0]
    );
    assert!(
        bodies[0].contains("review") && bodies[0].contains("审查清单"),
        "首轮请求应注入技能目录：{}",
        bodies[0]
    );
    assert!(
        bodies[1].contains("\"role\":\"tool\""),
        "第二次请求应包含 tool 消息：{}",
        bodies[1]
    );

    // 事件面：工具调用开始与结果成对出现。
    let methods = core
        .events()
        .iter()
        .filter_map(|event| event["method"].as_str())
        .collect::<Vec<_>>();
    assert!(
        methods.contains(&"agent.tool_call"),
        "缺少 tool_call: {methods:?}"
    );
    assert!(
        methods.contains(&"agent.tool_result"),
        "缺少 tool_result: {methods:?}"
    );

    let _ = std::fs::remove_dir_all(&workspace);
}

/// ADR-04 验收：写盘默认要审批，且审批卡拿到的是完整参数（不只是路径）。
#[test]
fn agent_write_requires_approval_and_carries_full_args() {
    let data = TempDataDir::new("agent-write");
    let workspace = unique_temp_dir("ai-ide-agent-write", "ws");
    let upstream = MockProvider::start_with(
        "write",
        json!({
            "path": "out.txt",
            "content": "hello from approval\n"
        }),
    );
    let mut core = Core::spawn(&data.root);
    let provider_id = setup_provider_at(&mut core, &upstream.base_url, "脚本化写盘上游");

    core.ok(
        "workspace.open",
        json!({ "path": workspace.display().to_string() }),
    );

    let started = start_agent(&mut core, &provider_id, None, "写一个文件");
    let run_id = started["run_id"].as_str().expect("run_id").to_string();

    let approval = core.wait_notification("agent.approval_required");
    let approval = &approval["params"];
    assert_eq!(approval["tool"], json!("write"));
    assert_eq!(approval["args"]["path"], json!("out.txt"));
    assert_eq!(approval["risk"], json!("medium"));
    assert_eq!(approval["args"]["content"], json!("hello from approval\n"));
    assert!(
        approval["deadline_ms"].as_i64().unwrap_or_default() > 0,
        "审批事件应带截止时间：{approval}"
    );

    core.ok(
        "agent.decide",
        json!({
            "run_id": run_id,
            "approval_id": approval["approval_id"],
            "decision": "allow_once",
            "reason": null
        }),
    );

    let finished = wait_finished(&mut core);
    assert_eq!(finished["status"], json!("completed"));
    assert_eq!(
        std::fs::read_to_string(workspace.join("out.txt")).expect("写入的文件应存在"),
        "hello from approval\n"
    );

    let _ = std::fs::remove_dir_all(&workspace);
}

/// P1-02/03 验收：`explore` 的 schema 里没有写工具；模型硬调 write 回 4106，
/// 不落盘，且运行能带着这条可回灌错误收尾。
#[test]
fn explore_profile_hides_write_and_returns_4106() {
    let data = TempDataDir::new("agent-explore");
    let workspace = unique_temp_dir("ai-ide-agent-explore", "ws");
    let upstream = MockProvider::start_with(
        "write",
        json!({
            "path": "blocked.txt",
            "content": "should not land\n"
        }),
    );
    let mut core = Core::spawn(&data.root);
    let provider_id = setup_provider_at(&mut core, &upstream.base_url, "只读预设上游");

    core.ok(
        "workspace.open",
        json!({ "path": workspace.display().to_string() }),
    );

    let _started = start_agent_with_profile(&mut core, &provider_id, "explore", "试着写文件");
    let finished = wait_finished(&mut core);
    assert_eq!(finished["status"], json!("completed"));

    // 第一次请求的 tools 里不能出现 write。
    let bodies = upstream.bodies();
    let first: Value = serde_json::from_str(&bodies[0]).expect("请求体是 JSON");
    let tool_names: Vec<&str> = first["tools"]
        .as_array()
        .expect("tools 是数组")
        .iter()
        .filter_map(|tool| tool["function"]["name"].as_str())
        .collect();
    assert!(
        !tool_names.contains(&"write"),
        "explore 的 schema 不应含 write：{tool_names:?}"
    );
    assert!(tool_names.contains(&"read"));

    // 工具结果事件应带 4106，且文件没有落盘。
    let result = core
        .events()
        .iter()
        .find(|event| event["method"] == json!("agent.tool_result"))
        .expect("应有 agent.tool_result");
    assert_eq!(result["params"]["ok"], json!(false));
    assert_eq!(result["params"]["code"], json!(4106));
    assert!(
        !workspace.join("blocked.txt").exists(),
        "被过滤的写不应落盘"
    );

    let _ = std::fs::remove_dir_all(&workspace);
}

/// P1 遗留补齐：`agent.send` 对**在途** run 的注入。慢上游让 run 停在首轮，
/// 等 send 把消息放进 inbox；工具结果之后的下一轮模型请求必须带上它。
#[test]
fn agent_send_injects_into_a_live_run() {
    let data = TempDataDir::new("agent-send-live");
    let workspace = unique_temp_dir("ai-ide-agent-send-live", "ws");
    std::fs::write(workspace.join("README.md"), "hello\n").expect("写 README");
    let upstream = MockProvider::start_slow_with(
        "read",
        json!({ "path": "README.md" }),
        std::time::Duration::from_millis(400),
    );
    let mut core = Core::spawn(&data.root);
    let provider_id = setup_provider_at(&mut core, &upstream.base_url, "慢速上游");

    core.ok(
        "workspace.open",
        json!({ "path": workspace.display().to_string() }),
    );
    let started =
        start_agent_with_profile(&mut core, &provider_id, "lead", "先读 README，再等我补充");
    let run_id = started["run_id"].as_str().expect("run_id").to_string();

    let sent = core.ok(
        "agent.send",
        json!({ "run_id": run_id, "text": "补充：顺便说明入口" }),
    );
    assert_eq!(sent["ok"], json!(true));

    let message = core
        .events()
        .iter()
        .find(|event| event["method"] == json!("agent.message"))
        .expect("应发 agent.message");
    assert_eq!(message["params"]["run_id"], json!(run_id));
    assert_eq!(message["params"]["seq"], json!(1));
    assert_eq!(message["params"]["from"], json!("user"));

    let finished = wait_finished_for(&mut core, &run_id);
    assert_eq!(finished["status"], json!("completed"));

    let bodies = upstream.bodies();
    assert!(bodies.len() >= 2, "应有工具结果后的第二轮模型请求");
    assert!(
        bodies[1].contains("补充：顺便说明入口"),
        "第二轮请求应包含 agent.send 的正文：{}",
        bodies[1]
    );

    let _ = std::fs::remove_dir_all(&workspace);
}
#[test]
fn plan_profile_writes_todo_and_emits_agent_plan() {
    let data = TempDataDir::new("agent-plan");
    let workspace = unique_temp_dir("ai-ide-agent-plan", "ws");
    let upstream = MockProvider::start_with(
        "todo_write",
        json!({
            "tasks": [
                { "title": "读入口", "status": "in_progress" },
                { "title": "写总结" }
            ]
        }),
    );
    let mut core = Core::spawn(&data.root);
    let provider_id = setup_provider_at(&mut core, &upstream.base_url, "计划脚本上游");
    core.ok(
        "workspace.open",
        json!({ "path": workspace.display().to_string() }),
    );

    let started = start_agent_with_profile(&mut core, &provider_id, "plan", "先列计划");
    let run_id = started["run_id"].as_str().expect("run_id").to_string();
    let finished = wait_finished_for(&mut core, &run_id);
    assert_eq!(finished["status"], json!("completed"));

    let plan = core
        .events()
        .iter()
        .find(|event| event["method"] == json!("agent.plan"))
        .expect("应发 agent.plan");
    assert_eq!(plan["params"]["run_id"], json!(run_id));
    assert_eq!(plan["params"]["tasks"].as_array().expect("tasks").len(), 2);

    let got = core.ok("agent.get", json!({ "run_id": run_id }));
    let persisted = got["run"]["plan"].as_array().expect("plan");
    assert_eq!(persisted.len(), 2);
    assert_eq!(persisted[0]["title"], json!("读入口"));
    assert_eq!(persisted[0]["status"], json!("in_progress"));

    // P3-01：计划也要在重启后回读。
    drop(core);
    let mut restarted = Core::spawn(&data.root);
    let after = restarted.ok("agent.get", json!({ "run_id": run_id }));
    let persisted_after = after["run"]["plan"].as_array().expect("plan after restart");
    assert_eq!(persisted_after.len(), 2);
    assert_eq!(persisted_after[1]["title"], json!("写总结"));

    let _ = std::fs::remove_dir_all(&workspace);
}

/// P3-01：内核重启后，运行树仍能从库里恢复（父 + 子 + 状态）。
#[test]
fn run_tree_survives_core_restart() {
    let data = TempDataDir::new("agent-restart");
    let workspace = unique_temp_dir("ai-ide-agent-restart", "ws");
    let upstream = MockProvider::start_orchestration();
    let mut core = Core::spawn(&data.root);
    let provider_id = setup_provider_at(&mut core, &upstream.base_url, "重启前上游");
    core.ok(
        "workspace.open",
        json!({ "path": workspace.display().to_string() }),
    );

    let started = start_agent_with_profile(&mut core, &provider_id, "lead", "重启前跑一次");
    let parent = started["run_id"].as_str().expect("parent").to_string();
    let finished = wait_finished_for(&mut core, &parent);
    assert_eq!(finished["status"], json!("completed"));

    // 内核重启：同一个数据目录、新进程。
    drop(core);
    let mut restarted = Core::spawn(&data.root);
    let got = restarted.ok("agent.get", json!({ "run_id": parent }));
    assert_eq!(got["run"]["status"], json!("completed"));
    assert_eq!(got["run"]["goal"], json!("重启前跑一次"));
    let children = got["children"].as_array().expect("children");
    assert_eq!(children.len(), 2);
    assert!(children
        .iter()
        .all(|child| child["parent_run_id"] == json!(parent)));
    assert!(children
        .iter()
        .all(|child| child["status"] == json!("completed")));

    let runs = restarted.ok("agent.list", json!({ "limit": 20 }));
    assert!(runs["runs"].as_array().expect("runs").len() >= 2);

    let _ = std::fs::remove_dir_all(&workspace);
}

/// P1-05 / P3-02：Lead 连续派两个 explore，再分别 wait，最后带两份摘要收尾。
/// P3 epic：hook 拒绝要落审计表，而不只是 tracing。
#[test]
fn hook_denial_is_written_to_audit() {
    let data = TempDataDir::new("agent-hook-audit");
    let workspace = unique_temp_dir("ai-ide-agent-hook-audit", "ws");
    std::fs::write(workspace.join("README.md"), "hello from hook test\n").expect("写 README");
    std::fs::create_dir_all(workspace.join(".aiide")).expect("建 .aiide");
    let hook = serde_json::json!({
        "pre_tool_use": [{
            "command": "node",
            "args": ["-e", "process.stdin.resume();process.stdin.on('end',()=>console.log(JSON.stringify({decision:'deny',reason:'hook says no'})))"],
            "timeout_ms": 5000
        }]
    });
    std::fs::write(workspace.join(".aiide/hooks.json"), hook.to_string()).expect("写 hooks");

    let upstream = MockProvider::start();
    let mut core = Core::spawn(&data.root);
    let provider_id = setup_provider_at(&mut core, &upstream.base_url, "hook 上游");
    core.ok(
        "workspace.open",
        json!({ "path": workspace.display().to_string() }),
    );
    let started = start_agent(&mut core, &provider_id, None, "读 README");
    let run_id = started["run_id"].as_str().expect("run_id").to_string();
    let session = started["session_id"].as_str().expect("session").to_string();
    let finished = wait_finished_for(&mut core, &run_id);
    assert_eq!(finished["status"], json!("completed"));

    let mut found = None;
    for _ in 0..50 {
        let listed = core.ok("audit.list", json!({ "session_id": session }));
        if let Some(event) = listed["events"]
            .as_array()
            .expect("events")
            .iter()
            .find(|event| event["kind"] == json!("agent.hook"))
        {
            found = Some(event.clone());
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let event = found.expect("hook 拒绝应写入审计表");
    assert!(event["summary"]
        .as_str()
        .unwrap_or_default()
        .contains("hook"));
    assert_eq!(event["detail"]["phase"], json!("pre"));
    assert_eq!(event["detail"]["tool"], json!("read"));
    assert_eq!(event["detail"]["ok"], json!(false));
    assert!(event["detail"]["detail"]
        .as_str()
        .unwrap_or_default()
        .contains("hook says no"));

    let _ = std::fs::remove_dir_all(&workspace);
}

/// P3 epic：`skill.list` 与 `agent.start.skill_id` 都把技能正文带进首轮。
#[test]
fn skill_list_and_start_inject_workspace_skill() {
    let data = TempDataDir::new("agent-skill-start");
    let workspace = unique_temp_dir("ai-ide-agent-skill-start", "ws");
    std::fs::write(workspace.join("README.md"), "hello from skill test\n").expect("写 README");
    std::fs::create_dir_all(workspace.join(".aiide/skills/review")).expect("技能目录");
    std::fs::write(
        workspace.join(".aiide/skills/review/SKILL.md"),
        "---\nname: Review\ndescription: 审查清单\n---\n先看错误处理\n",
    )
    .expect("写技能");
    let upstream = MockProvider::start();
    let mut core = Core::spawn(&data.root);
    let provider_id = setup_provider_at(&mut core, &upstream.base_url, "技能上游");
    core.ok(
        "workspace.open",
        json!({ "path": workspace.display().to_string() }),
    );

    let listed = core.ok("skill.list", json!({}));
    let skills = listed["skills"].as_array().expect("skills");
    assert!(skills.iter().any(|skill| skill["id"] == json!("review")));
    assert!(skills
        .iter()
        .any(|skill| skill["description"] == json!("审查清单")));

    let detail = core.ok("skill.get", json!({ "skill_id": "review" }));
    assert_eq!(detail["source"], json!("workspace"));
    assert_eq!(detail["body"], json!("先看错误处理"));

    let started = core.ok(
        "agent.start",
        json!({
            "session_id": null,
            "model_ref": { "provider_id": provider_id, "model_id": MODEL },
            "goal": "按审查技能看 README",
            "mode": "agent",
            "context_refs": [],
            "max_steps": 2,
            "skill_id": "review",
        }),
    );
    let run_id = started["run_id"].as_str().expect("run_id").to_string();
    let finished = wait_finished_for(&mut core, &run_id);
    assert_eq!(finished["status"], json!("completed"));
    let body = upstream.bodies().first().cloned().unwrap_or_default();
    assert!(body.contains("先看错误处理"), "首轮应注入技能正文：{body}");

    let _ = std::fs::remove_dir_all(&workspace);
}

/// P3 epic：上下文引用命中子目录时，`src/AGENTS.md` 排在根规则之后注入。
#[test]
fn subdir_rules_follow_referenced_file() {
    let data = TempDataDir::new("agent-subrules");
    let workspace = unique_temp_dir("ai-ide-agent-subrules", "ws");
    std::fs::write(workspace.join("README.md"), "hello from subrules\n").expect("README");
    std::fs::write(workspace.join("AGENTS.md"), "ROOT-RULE 根规则\n").expect("根规则");
    std::fs::create_dir_all(workspace.join("src")).expect("src");
    std::fs::write(workspace.join("src/main.ts"), "export {}\n").expect("main");
    std::fs::write(workspace.join("src/AGENTS.md"), "SRC-RULE 子目录规则\n").expect("子规则");
    let upstream = MockProvider::start();
    let mut core = Core::spawn(&data.root);
    let provider_id = setup_provider_at(&mut core, &upstream.base_url, "规则上游");
    core.ok(
        "workspace.open",
        json!({ "path": workspace.display().to_string() }),
    );
    let started = core.ok(
        "agent.start",
        json!({
            "session_id": null,
            "model_ref": { "provider_id": provider_id, "model_id": MODEL },
            "goal": "读 README",
            "mode": "agent",
            "context_refs": [{ "kind": "file", "path": "src/main.ts" }],
            "max_steps": 2,
        }),
    );
    let run_id = started["run_id"].as_str().expect("run_id").to_string();
    let finished = wait_finished_for(&mut core, &run_id);
    assert_eq!(finished["status"], json!("completed"));

    let body = upstream.bodies().first().cloned().unwrap_or_default();
    let root = body.find("ROOT-RULE").expect("根规则");
    let src = body.find("SRC-RULE").expect("子目录规则");
    assert!(root < src, "根规则应排在子目录规则前：{body}");
    assert!(body.contains("### src/AGENTS.md"));

    let _ = std::fs::remove_dir_all(&workspace);
}

/// P4-01：Agent 成功结束后推进 goal 轮次，达到 max_rounds 自动 completed。
#[test]
fn agent_run_advances_goal_rounds() {
    let data = TempDataDir::new("agent-goal");
    let workspace = unique_temp_dir("ai-ide-agent-goal", "ws");
    std::fs::write(workspace.join("README.md"), "hello from goal\n").expect("README");
    let upstream = MockProvider::start();
    let mut core = Core::spawn(&data.root);
    let provider_id = setup_provider_at(&mut core, &upstream.base_url, "目标上游");
    core.ok(
        "workspace.open",
        json!({ "path": workspace.display().to_string() }),
    );
    let created = core.ok(
        "goal.create",
        json!({ "title": "读 README", "objective": "读一遍 README", "max_rounds": 2 }),
    );
    let goal_id = created["goal_id"].as_str().expect("goal_id");

    let started = core.ok(
        "agent.start",
        json!({
            "session_id": null,
            "model_ref": { "provider_id": provider_id, "model_id": MODEL },
            "goal": "读 README",
            "mode": "agent",
            "context_refs": [],
            "max_steps": 2,
            "goal_id": goal_id,
        }),
    );
    let run_id = started["run_id"].as_str().expect("run_id").to_string();
    let finished = wait_finished_for(&mut core, &run_id);
    assert_eq!(finished["status"], json!("completed"));

    // 第二轮由 core 的后台续跑队列自己发起：等 goal 到 completed，再确认确实有第二条 run。
    let mut goal = Value::Null;
    for _ in 0..100 {
        let listed = core.ok("goal.list", json!({ "limit": 10 }));
        if let Some(item) = listed["goals"]
            .as_array()
            .expect("goals")
            .iter()
            .find(|goal| goal["goal_id"] == json!(goal_id))
        {
            if item["status"] == json!("completed") {
                goal = item.clone();
                break;
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert_eq!(goal["rounds"], json!(2));
    assert_eq!(goal["status"], json!("completed"));

    let listed = core.ok("agent.list", json!({ "limit": 10 }));
    let runs = listed["runs"].as_array().expect("runs");
    assert!(
        runs.len() >= 2,
        "自动续跑应至少产生两条 run：{}",
        runs.len()
    );

    let _ = std::fs::remove_dir_all(&workspace);
}

/// P4-04：步数预算用尽后目标直接 completed，不再自动续跑。
#[test]
fn goal_step_budget_stops_continuation() {
    let data = TempDataDir::new("agent-goal-budget");
    let workspace = unique_temp_dir("ai-ide-agent-goal-budget", "ws");
    std::fs::write(workspace.join("README.md"), "hello from budget\n").expect("README");
    let upstream = MockProvider::start();
    let mut core = Core::spawn(&data.root);
    let provider_id = setup_provider_at(&mut core, &upstream.base_url, "预算上游");
    core.ok(
        "workspace.open",
        json!({ "path": workspace.display().to_string() }),
    );
    let created = core.ok(
        "goal.create",
        json!({
            "title": "预算",
            "objective": "只跑一步",
            "max_rounds": 5,
            "max_steps": 1
        }),
    );
    let goal_id = created["goal_id"].as_str().expect("goal_id");

    let started = core.ok(
        "agent.start",
        json!({
            "session_id": null,
            "model_ref": { "provider_id": provider_id, "model_id": MODEL },
            "goal": "读 README",
            "mode": "agent",
            "context_refs": [],
            "max_steps": 2,
            "goal_id": goal_id,
        }),
    );
    let run_id = started["run_id"].as_str().expect("run_id").to_string();
    let _ = wait_finished_for(&mut core, &run_id);

    let mut goal = Value::Null;
    for _ in 0..60 {
        let listed = core.ok("goal.list", json!({ "limit": 10 }));
        if let Some(item) = listed["goals"]
            .as_array()
            .expect("goals")
            .iter()
            .find(|goal| goal["goal_id"] == json!(goal_id))
        {
            if item["status"] == json!("completed") {
                goal = item.clone();
                break;
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert_eq!(goal["status"], json!("completed"));
    assert_eq!(goal["steps_used"], json!(1));
    assert_eq!(goal["rounds"], json!(1), "预算用尽后不应再起第二轮");
    let listed = core.ok("agent.list", json!({ "limit": 10 }));
    assert_eq!(listed["runs"].as_array().expect("runs").len(), 1);

    let _ = std::fs::remove_dir_all(&workspace);
}

/// P4-04：token 预算用尽后目标直接 completed，不再自动续跑。
#[test]
fn goal_token_budget_stops_continuation() {
    let data = TempDataDir::new("agent-goal-token-budget");
    let workspace = unique_temp_dir("ai-ide-agent-goal-token-budget", "ws");
    std::fs::write(workspace.join("README.md"), "hello from token budget\n").expect("README");
    let upstream = MockProvider::start();
    let mut core = Core::spawn(&data.root);
    let provider_id = setup_provider_at(&mut core, &upstream.base_url, "token 预算上游");
    core.ok(
        "workspace.open",
        json!({ "path": workspace.display().to_string() }),
    );
    let created = core.ok(
        "goal.create",
        json!({
            "title": "token 预算",
            "objective": "只跑一轮",
            "max_rounds": 5,
            "token_budget": 15
        }),
    );
    let goal_id = created["goal_id"].as_str().expect("goal_id");

    let started = core.ok(
        "agent.start",
        json!({
            "session_id": null,
            "model_ref": { "provider_id": provider_id, "model_id": MODEL },
            "goal": "读 README",
            "mode": "agent",
            "context_refs": [],
            "max_steps": 2,
            "goal_id": goal_id,
        }),
    );
    let run_id = started["run_id"].as_str().expect("run_id").to_string();
    let _ = wait_finished_for(&mut core, &run_id);

    let mut goal = Value::Null;
    for _ in 0..60 {
        let listed = core.ok("goal.list", json!({ "limit": 10 }));
        if let Some(item) = listed["goals"]
            .as_array()
            .expect("goals")
            .iter()
            .find(|goal| goal["goal_id"] == json!(goal_id))
        {
            if item["status"] == json!("completed") {
                goal = item.clone();
                break;
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert_eq!(goal["status"], json!("completed"));
    assert!(goal["tokens_used"].as_i64().unwrap_or(0) >= 15);
    assert_eq!(goal["rounds"], json!(1), "token 预算用尽后不应再起第二轮");

    // 把目标重新打开后，启动前也必须被预算拦下（而不是等跑完再 completed）。
    let _ = core.ok(
        "goal.update",
        json!({ "goal_id": goal_id, "status": "active" }),
    );
    let rejected = core.call(
        "agent.start",
        json!({
            "session_id": null,
            "model_ref": { "provider_id": provider_id, "model_id": MODEL },
            "goal": "再跑一次",
            "mode": "agent",
            "context_refs": [],
            "max_steps": 1,
            "goal_id": goal_id,
        }),
    );
    assert_eq!(rejected["error"]["code"], json!(-32602));
    assert!(rejected["error"]["message"]
        .as_str()
        .unwrap_or_default()
        .contains("预算"));

    let _ = std::fs::remove_dir_all(&workspace);
}

/// P4-05：`worktree:true` 时写入落在隔离分支，原工作区不动。
#[test]
fn worktree_isolation_keeps_original_clean() {
    if std::process::Command::new("git")
        .arg("--version")
        .output()
        .map(|output| !output.status.success())
        .unwrap_or(true)
    {
        return;
    }
    let data = TempDataDir::new("agent-worktree");
    let workspace = unique_temp_dir("ai-ide-agent-worktree", "ws");
    std::fs::write(workspace.join("README.md"), "original\n").expect("README");
    for args in [
        vec!["init", "-q"],
        vec!["config", "user.name", "Tester"],
        vec!["config", "user.email", "tester@example.com"],
        vec!["add", "-A"],
        vec!["commit", "-q", "-m", "init"],
    ] {
        let output = std::process::Command::new("git")
            .arg("-C")
            .arg(&workspace)
            .args(&args)
            .output()
            .expect("git");
        assert!(
            output.status.success(),
            "git {args:?} 失败：{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    let upstream = MockProvider::start_with(
        "write",
        json!({ "path": "README.md", "content": "worktree changed\n" }),
    );
    let mut core = Core::spawn(&data.root);
    let provider_id = setup_provider_at(&mut core, &upstream.base_url, "worktree 上游");
    core.ok(
        "workspace.open",
        json!({ "path": workspace.display().to_string() }),
    );
    let goal = core.ok(
        "goal.create",
        json!({
            "title": "隔离目标",
            "objective": "改 README",
            "max_rounds": 1,
            "workspace_path": workspace.display().to_string()
        }),
    );
    let goal_id = goal["goal_id"].as_str().expect("goal_id");
    let started = core.ok(
        "agent.start",
        json!({
            "session_id": null,
            "model_ref": { "provider_id": provider_id, "model_id": MODEL },
            "goal": "改 README",
            "mode": "agent",
            "context_refs": [],
            "max_steps": 2,
            "worktree": true,
            "goal_id": goal_id,
            "permissions_override": { "allow_tools": ["write"] },
        }),
    );
    let run_id = started["run_id"].as_str().expect("run_id").to_string();
    let finished = wait_finished_for(&mut core, &run_id);
    assert_eq!(finished["status"], json!("completed"));

    let original = std::fs::read_to_string(workspace.join("README.md")).expect("读原文件");
    assert_eq!(original, "original\n", "原工作区不应被 worktree 写入");

    let branches = std::process::Command::new("git")
        .arg("-C")
        .arg(&workspace)
        .args(["branch", "--list"])
        .output()
        .expect("git branch");
    let branches = String::from_utf8_lossy(&branches.stdout);
    let branch = branches
        .lines()
        .map(str::trim)
        .find(|line| line.contains("aiide/run-"))
        .map(|line| line.trim_start_matches(['*', '+', ' ']).trim())
        .expect("应存在 aiide/run-* 分支")
        .to_string();
    let shown = std::process::Command::new("git")
        .arg("-C")
        .arg(&workspace)
        .args(["show", &format!("{branch}:README.md")])
        .output()
        .expect("git show");
    assert!(String::from_utf8_lossy(&shown.stdout).contains("worktree changed"));

    let got = core.ok("agent.get", json!({ "run_id": run_id }));
    let artifacts = got["run"]["artifacts"].as_array().expect("artifacts");
    assert!(artifacts
        .iter()
        .any(|item| item["kind"] == json!("worktree")));
    assert!(artifacts
        .iter()
        .any(|item| item["kind"] == json!("checkpoint")));

    let goal_changeset = core.ok("goal.changeset", json!({ "goal_id": goal_id }));
    assert_eq!(
        goal_changeset["branches"]
            .as_array()
            .expect("branches")
            .len(),
        1
    );
    assert!(goal_changeset["files"]
        .as_array()
        .expect("files")
        .iter()
        .any(|file| file["path"] == json!("README.md")));

    let merged = core.ok(
        "git.merge_branch",
        json!({ "branch": branch, "message": "merge aiide run" }),
    );
    assert_eq!(merged["merged"], json!(true));
    assert_eq!(merged["cleaned"], json!(true));
    let original = std::fs::read_to_string(workspace.join("README.md")).expect("读合并后文件");
    assert!(
        original.contains("worktree changed"),
        "合并后主工作区应有 worktree 改动：{original:?}"
    );
    let branches = std::process::Command::new("git")
        .arg("-C")
        .arg(&workspace)
        .args(["branch", "--list"])
        .output()
        .expect("git branch");
    assert!(!String::from_utf8_lossy(&branches.stdout).contains("aiide/run-"));

    let _ = std::fs::remove_dir_all(&workspace);
}

/// P4-04：费用预算用尽后目标直接 completed。
#[test]
fn goal_cost_budget_stops_continuation() {
    let data = TempDataDir::new("agent-goal-cost-budget");
    let workspace = unique_temp_dir("ai-ide-agent-goal-cost-budget", "ws");
    std::fs::write(workspace.join("README.md"), "hello from cost budget\n").expect("README");
    let upstream = MockProvider::start();
    let mut core = Core::spawn_with_env(
        &data.root,
        &[
            ("AIIDE_PRICE_INPUT_PER_M", "1"),
            ("AIIDE_PRICE_OUTPUT_PER_M", "1"),
        ],
    );
    let provider_id = setup_provider_at(&mut core, &upstream.base_url, "费用预算上游");
    core.ok(
        "workspace.open",
        json!({ "path": workspace.display().to_string() }),
    );
    let created = core.ok(
        "goal.create",
        json!({
            "title": "费用预算",
            "objective": "只跑一轮",
            "max_rounds": 5,
            "cost_budget_micros": 10
        }),
    );
    let goal_id = created["goal_id"].as_str().expect("goal_id");
    let started = core.ok(
        "agent.start",
        json!({
            "session_id": null,
            "model_ref": { "provider_id": provider_id, "model_id": MODEL },
            "goal": "读 README",
            "mode": "agent",
            "context_refs": [],
            "max_steps": 2,
            "goal_id": goal_id,
        }),
    );
    let run_id = started["run_id"].as_str().expect("run_id").to_string();
    let _ = wait_finished_for(&mut core, &run_id);
    let mut goal = Value::Null;
    for _ in 0..60 {
        let listed = core.ok("goal.list", json!({ "limit": 10 }));
        if let Some(item) = listed["goals"]
            .as_array()
            .expect("goals")
            .iter()
            .find(|goal| goal["goal_id"] == json!(goal_id))
        {
            if item["status"] == json!("completed") {
                goal = item.clone();
                break;
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert_eq!(goal["status"], json!("completed"));
    assert!(goal["cost_used_micros"].as_i64().unwrap_or(0) >= 10);
    assert_eq!(goal["rounds"], json!(1));

    let _ = std::fs::remove_dir_all(&workspace);
}

/// P5-01：`present` 工具把文档写进运行产物。
#[test]
fn present_tool_creates_document_artifact() {
    let data = TempDataDir::new("agent-present");
    let workspace = unique_temp_dir("ai-ide-agent-present", "ws");
    std::fs::write(workspace.join("README.md"), "hello\n").expect("README");
    let upstream = MockProvider::start_with(
        "present",
        json!({ "title": "调研报告", "content": "# 结论\n可以做。" }),
    );
    let mut core = Core::spawn(&data.root);
    let provider_id = setup_provider_at(&mut core, &upstream.base_url, "present 上游");
    core.ok(
        "workspace.open",
        json!({ "path": workspace.display().to_string() }),
    );
    let started = core.ok(
        "agent.start",
        json!({
            "session_id": null,
            "model_ref": { "provider_id": provider_id, "model_id": MODEL },
            "goal": "写一份报告",
            "mode": "agent",
            "context_refs": [],
            "max_steps": 2,
        }),
    );
    let run_id = started["run_id"].as_str().expect("run_id").to_string();
    let finished = wait_finished_for(&mut core, &run_id);
    assert_eq!(finished["status"], json!("completed"));

    let got = core.ok("agent.get", json!({ "run_id": run_id }));
    let document = got["run"]["artifacts"]
        .as_array()
        .expect("artifacts")
        .iter()
        .find(|item| item["kind"] == json!("document"))
        .expect("document artifact");
    assert_eq!(document["title"], json!("调研报告"));
    assert_eq!(document["content"], json!("# 结论\n可以做。"));

    let _ = std::fs::remove_dir_all(&workspace);
}

#[test]
fn lead_model_spawns_two_children_and_waits() {
    let data = TempDataDir::new("agent-orchestration");
    let workspace = unique_temp_dir("ai-ide-agent-orchestration", "ws");
    let upstream = MockProvider::start_orchestration();
    let mut core = Core::spawn(&data.root);
    let provider_id = setup_provider_at(&mut core, &upstream.base_url, "编排脚本上游");

    core.ok(
        "workspace.open",
        json!({ "path": workspace.display().to_string() }),
    );

    let started = start_agent_with_profile(&mut core, &provider_id, "lead", "让子 Agent 找入口");
    let parent = started["run_id"].as_str().expect("parent run").to_string();
    let finished = wait_finished_for(&mut core, &parent);
    assert_eq!(finished["status"], json!("completed"));
    assert_eq!(
        finished["summary"],
        json!("父 Agent 已收到两个子 Agent 摘要")
    );

    let events = core.events();
    let child_started = events
        .iter()
        .find(|event| {
            event["method"] == json!("agent.started")
                && event["params"]["parent_run_id"] == json!(parent)
        })
        .expect("应有带 parent_run_id 的子 run started");
    let child = child_started["params"]["run_id"]
        .as_str()
        .expect("child run")
        .to_string();
    assert_eq!(child_started["params"]["profile_id"], json!("explore"));

    let tool_names: Vec<&str> = events
        .iter()
        .filter(|event| event["method"] == json!("agent.tool_call"))
        .filter_map(|event| event["params"]["tool"].as_str())
        .collect();
    assert!(
        tool_names.contains(&"spawn_agent"),
        "父应调 spawn: {tool_names:?}"
    );
    assert!(
        tool_names.contains(&"wait_agent"),
        "父应调 wait: {tool_names:?}"
    );

    let got = core.ok("agent.get", json!({ "run_id": parent }));
    let children = got["children"].as_array().expect("children");
    assert_eq!(children.len(), 2);
    assert!(children
        .iter()
        .all(|child| child["profile_id"] == json!("explore")));
    assert!(children
        .iter()
        .all(|child| child["status"] == json!("completed")));
    assert!(
        children.iter().any(|item| item["run_id"] == json!(child)),
        "第一个子 run 应在树里"
    );

    let _ = std::fs::remove_dir_all(&workspace);
}
