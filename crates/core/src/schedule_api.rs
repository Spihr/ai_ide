//! 定时任务（P4-03 第一刀）：固定间隔触发目标。

use ai_ide_protocol::dto::{
    ScheduleCreateParams, ScheduleDeleteParams, ScheduleDeleteResult, ScheduleListParams,
    ScheduleListResult, ScheduleUpdateParams, ScheduleView,
};
use ai_ide_protocol::{ErrorCode, ErrorObject, Request};
use ai_ide_store::{NewSchedule, Schedule, SchedulePatch, Store};

use crate::peer::Peer;
use crate::state::AppState;

const MIN_INTERVAL: i64 = 60;
const MAX_INTERVAL: i64 = 30 * 24 * 60 * 60;

fn parse<T: serde::de::DeserializeOwned>(
    params: Option<&serde_json::Value>,
) -> Result<T, ErrorObject> {
    serde_json::from_value(params.cloned().unwrap_or(serde_json::Value::Null))
        .map_err(|err| ErrorObject::invalid_params(format!("参数不合法：{err}")))
}

fn store_of(state: &AppState) -> Result<Store, ErrorObject> {
    state
        .store()
        .cloned()
        .ok_or_else(|| ErrorObject::internal("存储未就绪"))
}

fn to_view(schedule: Schedule) -> ScheduleView {
    ScheduleView {
        schedule_id: schedule.id,
        goal_id: schedule.goal_id,
        title: schedule.title,
        interval_seconds: schedule.interval_seconds,
        enabled: schedule.enabled,
        next_run_at_ms: schedule.next_run_at,
        last_run_at_ms: schedule.last_run_at,
        created_at_ms: schedule.created_at,
        updated_at_ms: schedule.updated_at,
    }
}

fn valid_interval(seconds: i64) -> bool {
    (MIN_INTERVAL..=MAX_INTERVAL).contains(&seconds)
}

pub async fn create(peer: &Peer, state: &AppState, req: &Request) {
    let params: ScheduleCreateParams = match parse(req.params.as_ref()) {
        Ok(params) => params,
        Err(err) => return peer.respond_error(&req.id, &err).await,
    };
    let title = params.title.trim();
    if title.is_empty() {
        return peer
            .respond_error(&req.id, &ErrorObject::invalid_params("title 不能为空"))
            .await;
    }
    if !valid_interval(params.interval_seconds) {
        return peer
            .respond_error(
                &req.id,
                &ErrorObject::invalid_params("interval_seconds 必须在 60–2592000 之间"),
            )
            .await;
    }
    let store = match store_of(state) {
        Ok(store) => store,
        Err(err) => return peer.respond_error(&req.id, &err).await,
    };
    if store
        .get_goal(&params.goal_id)
        .await
        .ok()
        .flatten()
        .is_none()
    {
        return peer
            .respond_error(&req.id, &ErrorObject::invalid_params("目标不存在"))
            .await;
    }
    let now = ai_ide_store::now_millis();
    match store
        .create_schedule(NewSchedule {
            goal_id: params.goal_id,
            title: title.to_string(),
            interval_seconds: params.interval_seconds,
            next_run_at: now + params.interval_seconds * 1000,
        })
        .await
    {
        Ok(schedule) => peer.respond(&req.id, &to_view(schedule)).await,
        Err(err) => {
            let err = ErrorObject::internal(format!("创建定时任务失败：{err}"));
            peer.respond_error(&req.id, &err).await;
        }
    }
}

pub async fn list(peer: &Peer, state: &AppState, req: &Request) {
    let params: ScheduleListParams = match parse(req.params.as_ref()) {
        Ok(params) => params,
        Err(err) => return peer.respond_error(&req.id, &err).await,
    };
    let store = match store_of(state) {
        Ok(store) => store,
        Err(err) => return peer.respond_error(&req.id, &err).await,
    };
    match store.list_schedules(params.limit.unwrap_or(100)).await {
        Ok(schedules) => {
            peer.respond(
                &req.id,
                &ScheduleListResult {
                    schedules: schedules.into_iter().map(to_view).collect(),
                },
            )
            .await
        }
        Err(err) => {
            let err = ErrorObject::internal(format!("列出定时任务失败：{err}"));
            peer.respond_error(&req.id, &err).await;
        }
    }
}

pub async fn update(peer: &Peer, state: &AppState, req: &Request) {
    let params: ScheduleUpdateParams = match parse(req.params.as_ref()) {
        Ok(params) => params,
        Err(err) => return peer.respond_error(&req.id, &err).await,
    };
    if params.title.is_none()
        && params.interval_seconds.is_none()
        && params.enabled.is_none()
        && params.next_run_at_ms.is_none()
    {
        return peer
            .respond_error(
                &req.id,
                &ErrorObject::invalid_params("至少给一个要更新的字段"),
            )
            .await;
    }
    if let Some(seconds) = params.interval_seconds {
        if !valid_interval(seconds) {
            return peer
                .respond_error(
                    &req.id,
                    &ErrorObject::invalid_params("interval_seconds 必须在 60–2592000 之间"),
                )
                .await;
        }
    }
    let store = match store_of(state) {
        Ok(store) => store,
        Err(err) => return peer.respond_error(&req.id, &err).await,
    };
    let patch = SchedulePatch {
        title: params.title.map(|value| value.trim().to_string()),
        interval_seconds: params.interval_seconds,
        enabled: params.enabled,
        next_run_at: params.next_run_at_ms,
    };
    match store.update_schedule(&params.schedule_id, patch).await {
        Ok(Some(schedule)) => peer.respond(&req.id, &to_view(schedule)).await,
        Ok(None) => {
            let err = ErrorObject::new(ErrorCode::INVALID_PARAMS, "定时任务不存在");
            peer.respond_error(&req.id, &err).await;
        }
        Err(err) => {
            let err = ErrorObject::internal(format!("更新定时任务失败：{err}"));
            peer.respond_error(&req.id, &err).await;
        }
    }
}

pub async fn delete(peer: &Peer, state: &AppState, req: &Request) {
    let params: ScheduleDeleteParams = match parse(req.params.as_ref()) {
        Ok(params) => params,
        Err(err) => return peer.respond_error(&req.id, &err).await,
    };
    let store = match store_of(state) {
        Ok(store) => store,
        Err(err) => return peer.respond_error(&req.id, &err).await,
    };
    match store.delete_schedule(&params.schedule_id).await {
        Ok(deleted) => {
            peer.respond(&req.id, &ScheduleDeleteResult { ok: true, deleted })
                .await
        }
        Err(err) => {
            let err = ErrorObject::internal(format!("删除定时任务失败：{err}"));
            peer.respond_error(&req.id, &err).await;
        }
    }
}
