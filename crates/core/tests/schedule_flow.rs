//! P4-03：`schedule.create/list/update/delete` 端到端（不等待真实触发）。

mod common;

use common::{Core, TempDataDir};
use serde_json::json;

#[test]
fn schedule_crud_and_validation() {
    let data = TempDataDir::new("schedule-crud");
    let mut core = Core::spawn(&data.root);

    let goal = core.ok(
        "goal.create",
        json!({ "title": "定时目标", "objective": "定时跑", "max_rounds": 3 }),
    );
    let goal_id = goal["goal_id"].as_str().expect("goal_id");

    let created = core.ok(
        "schedule.create",
        json!({ "goal_id": goal_id, "title": "每 5 分钟", "interval_seconds": 300 }),
    );
    let schedule_id = created["schedule_id"]
        .as_str()
        .expect("schedule_id")
        .to_string();
    assert_eq!(created["enabled"], json!(true));
    assert_eq!(created["interval_seconds"], json!(300));

    let listed = core.ok("schedule.list", json!({}));
    assert_eq!(listed["schedules"].as_array().expect("schedules").len(), 1);

    let updated = core.ok(
        "schedule.update",
        json!({ "schedule_id": schedule_id, "enabled": false, "title": "暂停" }),
    );
    assert_eq!(updated["enabled"], json!(false));
    assert_eq!(updated["title"], json!("暂停"));

    let deleted = core.ok("schedule.delete", json!({ "schedule_id": schedule_id }));
    assert_eq!(deleted["deleted"], json!(true));
    let listed = core.ok("schedule.list", json!({}));
    assert!(listed["schedules"]
        .as_array()
        .expect("schedules")
        .is_empty());

    let err = core.call(
        "schedule.create",
        json!({ "goal_id": goal_id, "title": "太快", "interval_seconds": 1 }),
    );
    assert_eq!(err["error"]["code"], json!(-32602));
    let err = core.call(
        "schedule.create",
        json!({ "goal_id": "missing", "title": "无目标", "interval_seconds": 300 }),
    );
    assert_eq!(err["error"]["code"], json!(-32602));
}
