//! M9 P0：Agent 运行树、消息归属与设置的持久化语义。

use ai_ide_protocol::{AgentArtifact, AgentRunStatus};
use ai_ide_store::{NewAgentRun, NewMessage, NewSession, Store};

async fn session(store: &Store) -> String {
    store
        .create_session(NewSession::new("M9 测试").with_workspace_path("E:/ai_ide"))
        .await
        .expect("建会话")
        .id
}

#[tokio::test]
async fn agent_run_round_trip_and_finish() {
    let store = Store::open_in_memory().await.expect("打开内存库");
    let session_id = session(&store).await;

    let run = store
        .insert_agent_run(
            NewAgentRun::new(&session_id, "lead", "lead", "给登录页加限流")
                .with_workspace_path("E:/ai_ide"),
        )
        .await
        .expect("登记运行");
    assert_eq!(run.status, AgentRunStatus::Running);
    assert_eq!(run.session_id, session_id);

    let listed = store
        .list_agent_runs(Some(&session_id), None, None)
        .await
        .expect("列运行");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, run.id);

    let artifact = AgentArtifact {
        id: "cp-1".into(),
        kind: "checkpoint".into(),
        title: "改动前快照".into(),
        path: None,
        content: None,
    };
    store
        .finish_agent_run(
            &run.id,
            AgentRunStatus::Completed,
            Some("完成"),
            3,
            Some(&serde_json::json!({"prompt_tokens": 10, "completion_tokens": 5})),
            std::slice::from_ref(&artifact),
            Some(1_700_000_000_500),
        )
        .await
        .expect("收尾");

    let done = store
        .get_agent_run(&run.id)
        .await
        .expect("读运行")
        .expect("运行存在");
    assert_eq!(done.status, AgentRunStatus::Completed);
    assert_eq!(done.steps, 3);
    assert_eq!(done.summary.as_deref(), Some("完成"));
    assert_eq!(done.artifacts.len(), 1);
    assert_eq!(done.artifacts[0].id, "cp-1");
    assert_eq!(done.finished_at, Some(1_700_000_000_500));
}

#[tokio::test]
async fn mark_running_runs_interrupted_on_restart() {
    let store = Store::open_in_memory().await.expect("打开内存库");
    let session_id = session(&store).await;
    let run = store
        .insert_agent_run(NewAgentRun::new(&session_id, "lead", "lead", "跑一半"))
        .await
        .expect("登记");

    let count = store.mark_running_interrupted().await.expect("扫描");
    assert_eq!(count, 1);
    let run = store.get_agent_run(&run.id).await.unwrap().unwrap();
    assert_eq!(run.status, AgentRunStatus::Interrupted);
    assert!(run.finished_at.is_some());
}

#[tokio::test]
async fn agent_message_fields_round_trip_and_fork_clears_run() {
    let store = Store::open_in_memory().await.expect("打开内存库");
    let session_id = session(&store).await;
    let run = store
        .insert_agent_run(NewAgentRun::new(
            &session_id,
            "explore#2",
            "explore",
            "找入口",
        ))
        .await
        .expect("登记");

    let message = store
        .append_message(
            NewMessage::assistant(&session_id, "找到 src/main.ts").with_agent(
                "explore#2",
                &run.id,
                true,
            ),
        )
        .await
        .expect("追加消息");
    assert_eq!(message.agent_id.as_deref(), Some("explore#2"));
    assert_eq!(message.run_id.as_deref(), Some(run.id.as_str()));
    assert!(message.is_subagent);

    let forked = store
        .fork_session(&session_id, None, None)
        .await
        .expect("分叉");
    assert_eq!(forked.messages.len(), 1);
    assert_eq!(forked.messages[0].agent_id.as_deref(), Some("explore#2"));
    assert_eq!(forked.messages[0].run_id, None);
    assert!(forked.messages[0].is_subagent);
}

#[tokio::test]
async fn setting_round_trip() {
    let store = Store::open_in_memory().await.expect("打开内存库");
    assert_eq!(
        store.get_setting("agent.write_approval").await.unwrap(),
        None
    );

    store
        .set_setting("agent.write_approval", "auto")
        .await
        .expect("写设置");
    assert_eq!(
        store
            .get_setting("agent.write_approval")
            .await
            .unwrap()
            .as_deref(),
        Some("auto")
    );

    store
        .set_setting("agent.write_approval", "ask")
        .await
        .expect("覆盖设置");
    assert_eq!(
        store
            .get_setting("agent.write_approval")
            .await
            .unwrap()
            .as_deref(),
        Some("ask")
    );
}
