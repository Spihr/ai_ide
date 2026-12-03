//! P4-01：`goal.create/list/update` 端到端（不跑 Agent，只验持久化与状态机入口）。

mod common;

use common::{Core, TempDataDir};
use serde_json::json;

#[test]
fn goal_crud_persists_and_validates_status() {
    let data = TempDataDir::new("goal-crud");
    let mut core = Core::spawn(&data.root);

    let created = core.ok(
        "goal.create",
        json!({
            "title": "补齐超时配置",
            "objective": "给 config 模块补上重试与超时",
            "max_rounds": 2
        }),
    );
    let goal_id = created["goal_id"].as_str().expect("goal_id").to_string();
    assert_eq!(created["status"], json!("active"));
    assert_eq!(created["rounds"], json!(0));
    assert_eq!(created["max_rounds"], json!(2));

    let listed = core.ok("goal.list", json!({ "status": "active" }));
    let goals = listed["goals"].as_array().expect("goals");
    assert_eq!(goals.len(), 1);
    assert_eq!(goals[0]["goal_id"], json!(goal_id));

    let updated = core.ok(
        "goal.update",
        json!({ "goal_id": goal_id, "status": "paused", "title": "暂停一下" }),
    );
    assert_eq!(updated["status"], json!("paused"));
    assert_eq!(updated["title"], json!("暂停一下"));

    let paused = core.ok("goal.list", json!({ "status": "paused" }));
    assert_eq!(paused["goals"].as_array().expect("goals").len(), 1);

    let err = core.call(
        "goal.update",
        json!({ "goal_id": goal_id, "status": "nope" }),
    );
    assert_eq!(err["error"]["code"], json!(-32602));
    let err = core.call("goal.update", json!({ "goal_id": "missing", "title": "x" }));
    assert_eq!(err["error"]["code"], json!(-32602));
    let err = core.call(
        "goal.create",
        json!({ "title": "  ", "objective": "有目标" }),
    );
    assert_eq!(err["error"]["code"], json!(-32602));
}
