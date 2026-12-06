//! 定时任务 worker（P4-03）：到点把目标的 `launch_json` 重新投进后台队列。

use std::sync::Arc;
use std::time::Duration;

use ai_ide_protocol::dto::AgentStartParams;
use ai_ide_protocol::{methods, Request};
use ai_ide_store::now_millis;

use crate::peer::Peer;
use crate::state::AppState;

const TICK: Duration = Duration::from_secs(15);

pub async fn run(peer: Arc<Peer>, state: Arc<AppState>) {
    let owner = format!("core-{}", uuid::Uuid::new_v4());
    loop {
        tick(&peer, &state, &owner).await;
        tokio::time::sleep(TICK).await;
    }
}

async fn tick(peer: &Arc<Peer>, state: &Arc<AppState>, owner: &str) {
    let Some(store) = state.store() else {
        return;
    };
    let Ok(due) = store
        .claim_due_schedules(owner, now_millis(), 60_000, 50)
        .await
    else {
        return;
    };
    for schedule in due {
        let goal = store.get_goal(&schedule.goal_id).await.ok().flatten();
        let Some(goal) = goal else {
            let _ = store
                .update_schedule(
                    &schedule.id,
                    ai_ide_store::SchedulePatch {
                        enabled: Some(false),
                        ..Default::default()
                    },
                )
                .await;
            continue;
        };
        let exhausted = goal.status != "active"
            || goal.rounds >= goal.max_rounds
            || (goal.max_steps > 0 && goal.steps_used >= goal.max_steps)
            || (goal.token_budget > 0 && goal.tokens_used >= goal.token_budget);
        if exhausted {
            let _ = store
                .update_schedule(
                    &schedule.id,
                    ai_ide_store::SchedulePatch {
                        enabled: Some(false),
                        ..Default::default()
                    },
                )
                .await;
            continue;
        }
        let Some(launch) = goal.launch_json.as_deref() else {
            continue;
        };
        let Ok(mut params) = serde_json::from_str::<AgentStartParams>(launch) else {
            continue;
        };
        params.goal = goal.objective.clone();
        params.goal_id = Some(goal.id.clone());
        let Ok(value) = serde_json::to_value(params) else {
            continue;
        };
        let req = Request {
            jsonrpc: "2.0".to_string(),
            id: format!("schedule-{}", uuid::Uuid::new_v4()),
            method: methods::agent::START.to_string(),
            params: Some(value),
        };
        crate::background::enqueue_agent_start(Arc::clone(peer), Arc::clone(state), req);
        let _ = store.mark_schedule_ran(&schedule.id, now_millis()).await;
    }
}
