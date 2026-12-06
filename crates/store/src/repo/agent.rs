//! Agent 运行树仓储：`agent_run` 的写入、收尾、列表与重启扫描。

use ai_ide_protocol::{AgentArtifact, AgentRunStatus, AgentTask};

use crate::model::{now_millis, status_from_str, status_to_str, AgentRun, NewAgentRun};
use crate::{Result, Store};

/// 列表默认条数上限。
const DEFAULT_LIMIT: i64 = 50;
/// 列表硬上限，防止 UI 传 `i64::MAX` 把整表拉进内存。
const MAX_LIMIT: i64 = 200;

const AGENT_RUN_COLUMNS: &str =
    "id, parent_run_id, goal_id, session_id, workspace_path, agent_id, \
     profile_id, status, goal, summary, steps, usage_json, artifacts_json, plan_json, created_at, \
     finished_at";

#[derive(Debug, sqlx::FromRow)]
struct AgentRunRow {
    id: String,
    parent_run_id: Option<String>,
    goal_id: Option<String>,
    session_id: String,
    workspace_path: Option<String>,
    agent_id: String,
    profile_id: String,
    status: String,
    goal: String,
    summary: Option<String>,
    steps: i64,
    usage_json: Option<String>,
    artifacts_json: String,
    plan_json: String,
    created_at: i64,
    finished_at: Option<i64>,
}

impl AgentRunRow {
    fn into_run(self) -> Result<AgentRun> {
        let usage = match self.usage_json {
            Some(raw) if !raw.trim().is_empty() => Some(serde_json::from_str(&raw)?),
            _ => None,
        };
        let artifacts: Vec<AgentArtifact> = if self.artifacts_json.trim().is_empty() {
            Vec::new()
        } else {
            serde_json::from_str(&self.artifacts_json)?
        };
        let plan: Vec<AgentTask> = if self.plan_json.trim().is_empty() {
            Vec::new()
        } else {
            serde_json::from_str(&self.plan_json)?
        };

        Ok(AgentRun {
            id: self.id,
            parent_run_id: self.parent_run_id,
            goal_id: self.goal_id,
            session_id: self.session_id,
            workspace_path: self.workspace_path,
            agent_id: self.agent_id,
            profile_id: self.profile_id,
            status: status_from_str(&self.status),
            goal: self.goal,
            summary: self.summary,
            steps: self.steps.max(0) as u32,
            usage,
            artifacts,
            plan,
            created_at: self.created_at,
            finished_at: self.finished_at,
        })
    }
}

impl Store {
    /// 登记一次新运行（`status = running`）。
    pub async fn insert_agent_run(&self, new: NewAgentRun) -> Result<AgentRun> {
        let id = new
            .id
            .clone()
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        let created_at = new.created_at.unwrap_or_else(now_millis);

        sqlx::query(
            "INSERT INTO agent_run (id, parent_run_id, goal_id, session_id, workspace_path, agent_id, \
             profile_id, status, goal, steps, artifacts_json, plan_json, created_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'running', ?8, 0, '[]', '[]', ?9)",
        )
        .bind(&id)
        .bind(new.parent_run_id.as_deref())
        .bind(new.goal_id.as_deref())
        .bind(&new.session_id)
        .bind(new.workspace_path.as_deref())
        .bind(&new.agent_id)
        .bind(&new.profile_id)
        .bind(&new.goal)
        .bind(created_at)
        .execute(&self.pool)
        .await?;

        Ok(AgentRun {
            id,
            parent_run_id: new.parent_run_id,
            goal_id: new.goal_id,
            session_id: new.session_id,
            workspace_path: new.workspace_path,
            agent_id: new.agent_id,
            profile_id: new.profile_id,
            status: AgentRunStatus::Running,
            goal: new.goal,
            summary: None,
            steps: 0,
            usage: None,
            artifacts: Vec::new(),
            plan: Vec::new(),
            created_at,
            finished_at: None,
        })
    }

    /// 收尾一次运行；`finished_at` 缺省取当前时间。
    #[allow(clippy::too_many_arguments)]
    pub async fn finish_agent_run(
        &self,
        id: &str,
        status: AgentRunStatus,
        summary: Option<&str>,
        steps: u32,
        usage: Option<&serde_json::Value>,
        artifacts: &[AgentArtifact],
        finished_at: Option<i64>,
    ) -> Result<()> {
        let usage_json = usage.map(serde_json::to_string).transpose()?;
        let artifacts_json = serde_json::to_string(artifacts)?;
        let finished_at = finished_at.unwrap_or_else(now_millis);

        sqlx::query(
            "UPDATE agent_run SET status = ?1, summary = ?2, steps = ?3, usage_json = ?4, \
             artifacts_json = ?5, finished_at = ?6 WHERE id = ?7",
        )
        .bind(status_to_str(status))
        .bind(summary)
        .bind(i64::from(steps))
        .bind(usage_json.as_deref())
        .bind(&artifacts_json)
        .bind(finished_at)
        .bind(id)
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    /// 更新计划（P2 的 `todo_write` 用；P0 只建列不调用）。
    pub async fn update_agent_run_plan(&self, id: &str, plan: &[AgentTask]) -> Result<()> {
        let plan_json = serde_json::to_string(plan)?;
        sqlx::query("UPDATE agent_run SET plan_json = ?1 WHERE id = ?2")
            .bind(plan_json)
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// 按会话 / 工作区列运行，按创建时间倒序。
    pub async fn list_agent_runs(
        &self,
        session_id: Option<&str>,
        workspace_path: Option<&str>,
        limit: Option<i64>,
    ) -> Result<Vec<AgentRun>> {
        let mut sql = format!("SELECT {AGENT_RUN_COLUMNS} FROM agent_run WHERE 1 = 1");
        if session_id.is_some() {
            sql.push_str(" AND session_id = ?");
        }
        if workspace_path.is_some() {
            sql.push_str(" AND workspace_path = ?");
        }
        sql.push_str(" ORDER BY created_at DESC, rowid DESC LIMIT ?");

        let mut query = sqlx::query_as::<_, AgentRunRow>(&sql);
        if let Some(session_id) = session_id {
            query = query.bind(session_id);
        }
        if let Some(workspace_path) = workspace_path {
            query = query.bind(workspace_path);
        }
        let limit = limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);
        query = query.bind(limit);

        let rows = query.fetch_all(&self.pool).await?;
        rows.into_iter().map(AgentRunRow::into_run).collect()
    }

    /// 按目标列运行（P5-02 goal 聚合），按创建时间倒序。
    pub async fn list_agent_runs_by_goal(
        &self,
        goal_id: &str,
        limit: Option<i64>,
    ) -> Result<Vec<AgentRun>> {
        let limit = limit.unwrap_or(MAX_LIMIT).clamp(1, MAX_LIMIT);
        let rows = sqlx::query_as::<_, AgentRunRow>(&format!(
            "SELECT {AGENT_RUN_COLUMNS} FROM agent_run WHERE goal_id = ? \
             ORDER BY created_at DESC, rowid DESC LIMIT ?"
        ))
        .bind(goal_id)
        .bind(limit)
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter().map(AgentRunRow::into_run).collect()
    }

    /// 按 id 读一次运行。
    pub async fn get_agent_run(&self, id: &str) -> Result<Option<AgentRun>> {
        let row = sqlx::query_as::<_, AgentRunRow>(&format!(
            "SELECT {AGENT_RUN_COLUMNS} FROM agent_run WHERE id = ?"
        ))
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;
        row.map(AgentRunRow::into_run).transpose()
    }

    /// 内核启动时把上次退出时仍在跑的运行标成中断。返回被标记的条数。
    pub async fn mark_running_interrupted(&self) -> Result<u64> {
        let finished_at = now_millis();
        let affected = sqlx::query(
            "UPDATE agent_run SET status = 'interrupted', finished_at = ?1 WHERE status = 'running'",
        )
        .bind(finished_at)
        .execute(&self.pool)
        .await?
        .rows_affected();
        Ok(affected)
    }
}
