//! 长期目标 CRUD（P4-01）。首版只持久化，不自动续跑。

use ai_ide_protocol::dto::{
    GitChangesetFile, GitChangesetResult, GitChangesetRun, GoalChangesetParams, GoalCreateParams,
    GoalListParams, GoalListResult, GoalUpdateParams, GoalView,
};
use ai_ide_protocol::{ErrorCode, ErrorObject, Request};
use ai_ide_store::{Goal, GoalPatch, NewGoal, Store};

use crate::peer::Peer;
use crate::state::AppState;

const DEFAULT_ROUNDS: i64 = 3;
const MAX_ROUNDS: i64 = 100;
const MAX_STEPS: i64 = 100_000;
const STATUSES: &[&str] = &["active", "paused", "completed", "blocked"];

fn parse<T: serde::de::DeserializeOwned>(
    params: Option<&serde_json::Value>,
) -> Result<T, ErrorObject> {
    let value = params.cloned().unwrap_or(serde_json::Value::Null);
    serde_json::from_value(value)
        .map_err(|err| ErrorObject::invalid_params(format!("参数不合法：{err}")))
}

fn store_of(state: &AppState) -> Result<Store, ErrorObject> {
    state
        .store()
        .cloned()
        .ok_or_else(|| ErrorObject::internal("存储未就绪"))
}

fn to_view(goal: Goal) -> GoalView {
    GoalView {
        goal_id: goal.id,
        title: goal.title,
        objective: goal.objective,
        status: goal.status,
        session_id: goal.session_id,
        workspace_path: goal.workspace_path,
        max_rounds: goal.max_rounds,
        rounds: goal.rounds,
        max_steps: goal.max_steps,
        steps_used: goal.steps_used,
        token_budget: goal.token_budget,
        tokens_used: goal.tokens_used,
        cost_budget_micros: goal.cost_budget_micros,
        cost_used_micros: goal.cost_used_micros,
        last_run_id: goal.last_run_id,
        created_at_ms: goal.created_at,
        updated_at_ms: goal.updated_at,
    }
}

fn valid_status(status: &str) -> bool {
    STATUSES.contains(&status)
}

pub async fn create(peer: &Peer, state: &AppState, req: &Request) {
    let params: GoalCreateParams = match parse(req.params.as_ref()) {
        Ok(params) => params,
        Err(err) => return peer.respond_error(&req.id, &err).await,
    };
    let title = params.title.trim();
    let objective = params.objective.trim();
    if title.is_empty() || objective.is_empty() {
        return peer
            .respond_error(
                &req.id,
                &ErrorObject::invalid_params("title 与 objective 都不能为空"),
            )
            .await;
    }
    let max_rounds = params
        .max_rounds
        .unwrap_or(DEFAULT_ROUNDS)
        .clamp(1, MAX_ROUNDS);
    let max_steps = params.max_steps.unwrap_or(0).clamp(0, MAX_STEPS);
    let token_budget = params
        .token_budget
        .unwrap_or(0)
        .clamp(0, i64::from(u32::MAX));
    let cost_budget_micros = params.cost_budget_micros.unwrap_or(0).max(0);
    let store = match store_of(state) {
        Ok(store) => store,
        Err(err) => return peer.respond_error(&req.id, &err).await,
    };
    match store
        .create_goal(NewGoal {
            title: title.to_string(),
            objective: objective.to_string(),
            session_id: params.session_id.filter(|value| !value.trim().is_empty()),
            workspace_path: params
                .workspace_path
                .filter(|value| !value.trim().is_empty()),
            max_rounds,
            max_steps,
            token_budget,
            cost_budget_micros,
        })
        .await
    {
        Ok(goal) => peer.respond(&req.id, &to_view(goal)).await,
        Err(err) => {
            let err = ErrorObject::internal(format!("创建目标失败：{err}"));
            peer.respond_error(&req.id, &err).await;
        }
    }
}

pub async fn list(peer: &Peer, state: &AppState, req: &Request) {
    let params: GoalListParams = match parse(req.params.as_ref()) {
        Ok(params) => params,
        Err(err) => return peer.respond_error(&req.id, &err).await,
    };
    if let Some(status) = params.status.as_deref() {
        if !valid_status(status) {
            return peer
                .respond_error(
                    &req.id,
                    &ErrorObject::invalid_params(format!("未知目标状态：{status}")),
                )
                .await;
        }
    }
    let store = match store_of(state) {
        Ok(store) => store,
        Err(err) => return peer.respond_error(&req.id, &err).await,
    };
    match store
        .list_goals(params.status.as_deref(), params.limit.unwrap_or(100))
        .await
    {
        Ok(goals) => {
            peer.respond(
                &req.id,
                &GoalListResult {
                    goals: goals.into_iter().map(to_view).collect(),
                },
            )
            .await
        }
        Err(err) => {
            let err = ErrorObject::internal(format!("列出目标失败：{err}"));
            peer.respond_error(&req.id, &err).await;
        }
    }
}

pub async fn changeset(peer: &Peer, state: &AppState, req: &Request) {
    let params: GoalChangesetParams = match parse(req.params.as_ref()) {
        Ok(params) => params,
        Err(err) => return peer.respond_error(&req.id, &err).await,
    };
    let store = match store_of(state) {
        Ok(store) => store,
        Err(err) => return peer.respond_error(&req.id, &err).await,
    };
    let goal = match store.get_goal(&params.goal_id).await {
        Ok(Some(goal)) => goal,
        Ok(None) => {
            let err = ErrorObject::invalid_params("目标不存在");
            return peer.respond_error(&req.id, &err).await;
        }
        Err(err) => {
            let err = ErrorObject::internal(format!("读取目标失败：{err}"));
            return peer.respond_error(&req.id, &err).await;
        }
    };
    let Some(root) = goal.workspace_path.clone() else {
        let err = ErrorObject::invalid_params("目标没有工作区，无法聚合变更集");
        return peer.respond_error(&req.id, &err).await;
    };
    let runs = match store
        .list_agent_runs_by_goal(&goal.id, params.limit.or(Some(200)))
        .await
    {
        Ok(runs) => runs,
        Err(err) => {
            let err = ErrorObject::internal(format!("读取目标运行失败：{err}"));
            return peer.respond_error(&req.id, &err).await;
        }
    };
    let mut branches: Vec<String> = Vec::new();
    for run in &runs {
        for artifact in &run.artifacts {
            if artifact.kind == "worktree" && !branches.contains(&artifact.id) {
                branches.push(artifact.id.clone());
            }
        }
    }
    if branches.is_empty() {
        return peer
            .respond(
                &req.id,
                &GitChangesetResult {
                    branches: Vec::new(),
                    files: Vec::new(),
                    runs: Vec::new(),
                    total_additions: 0,
                    total_deletions: 0,
                },
            )
            .await;
    }
    let git = state.git();
    let branches_for_task = branches.clone();
    let root_for_task = std::path::PathBuf::from(&root);
    let result = tokio::task::spawn_blocking(move || {
        let repo = git
            .repo_for(&root_for_task)
            .map_err(|err| format!("不是 git 仓库：{err}"))?;
        repo.changeset(&branches_for_task)
            .map_err(|err| format!("聚合变更集失败：{err}"))
    })
    .await;
    match result {
        Ok(Ok(changeset)) => {
            let result = GitChangesetResult {
                branches: changeset.branches,
                files: changeset
                    .files
                    .into_iter()
                    .map(|file| GitChangesetFile {
                        path: file.path,
                        additions: file.additions,
                        deletions: file.deletions,
                        branches: file.branches,
                    })
                    .collect(),
                runs: changeset
                    .runs
                    .into_iter()
                    .map(|run| GitChangesetRun {
                        branch: run.branch,
                        files: run
                            .files
                            .into_iter()
                            .map(|file| GitChangesetFile {
                                path: file.path,
                                additions: file.additions,
                                deletions: file.deletions,
                                branches: file.branches,
                            })
                            .collect(),
                        total_additions: run.total_additions,
                        total_deletions: run.total_deletions,
                    })
                    .collect(),
                total_additions: changeset.total_additions,
                total_deletions: changeset.total_deletions,
            };
            peer.respond(&req.id, &result).await
        }
        Ok(Err(err)) => {
            peer.respond_error(&req.id, &ErrorObject::internal(err))
                .await
        }
        Err(err) => {
            peer.respond_error(&req.id, &ErrorObject::internal(format!("任务失败：{err}")))
                .await
        }
    }
}

pub async fn update(peer: &Peer, state: &AppState, req: &Request) {
    let params: GoalUpdateParams = match parse(req.params.as_ref()) {
        Ok(params) => params,
        Err(err) => return peer.respond_error(&req.id, &err).await,
    };
    if params.title.is_none()
        && params.objective.is_none()
        && params.status.is_none()
        && params.max_rounds.is_none()
        && params.max_steps.is_none()
        && params.token_budget.is_none()
        && params.cost_budget_micros.is_none()
    {
        return peer
            .respond_error(
                &req.id,
                &ErrorObject::invalid_params("title / objective / status / max_rounds 至少给一个"),
            )
            .await;
    }
    if let Some(status) = params.status.as_deref() {
        if !valid_status(status) {
            return peer
                .respond_error(
                    &req.id,
                    &ErrorObject::invalid_params(format!("未知目标状态：{status}")),
                )
                .await;
        }
    }
    if let Some(title) = params.title.as_deref() {
        if title.trim().is_empty() {
            return peer
                .respond_error(&req.id, &ErrorObject::invalid_params("title 不能为空白"))
                .await;
        }
    }
    let store = match store_of(state) {
        Ok(store) => store,
        Err(err) => return peer.respond_error(&req.id, &err).await,
    };
    let patch = GoalPatch {
        title: params.title.map(|value| value.trim().to_string()),
        objective: params.objective,
        status: params.status,
        max_rounds: params.max_rounds.map(|value| value.clamp(1, MAX_ROUNDS)),
        max_steps: params.max_steps.map(|value| value.clamp(0, MAX_STEPS)),
        token_budget: params
            .token_budget
            .map(|value| value.clamp(0, i64::from(u32::MAX))),
        cost_budget_micros: params.cost_budget_micros.map(|value| value.max(0)),
    };
    match store.update_goal(&params.goal_id, patch).await {
        Ok(Some(goal)) => peer.respond(&req.id, &to_view(goal)).await,
        Ok(None) => {
            let err = ErrorObject::new(ErrorCode::INVALID_PARAMS, "目标不存在");
            peer.respond_error(&req.id, &err).await;
        }
        Err(err) => {
            let err = ErrorObject::internal(format!("更新目标失败：{err}"));
            peer.respond_error(&req.id, &err).await;
        }
    }
}
