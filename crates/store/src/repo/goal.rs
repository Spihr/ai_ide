//! 目标仓储（P4-01）：创建 / 列表 / 读取 / 局部更新。

use crate::model::{now_millis, Goal, GoalPatch, NewGoal};
use crate::{Result, Store};

const SELECT_GOAL: &str = "SELECT id, title, objective, status, session_id, workspace_path, \
     max_rounds, rounds, max_steps, steps_used, token_budget, tokens_used, \
     cost_budget_micros, cost_used_micros, last_run_id, launch_json, created_at, updated_at FROM goal";

#[derive(Debug, sqlx::FromRow)]
struct GoalRow {
    id: String,
    title: String,
    objective: String,
    status: String,
    session_id: Option<String>,
    workspace_path: Option<String>,
    max_rounds: i64,
    rounds: i64,
    max_steps: i64,
    steps_used: i64,
    token_budget: i64,
    tokens_used: i64,
    cost_budget_micros: i64,
    cost_used_micros: i64,
    last_run_id: Option<String>,
    launch_json: Option<String>,
    created_at: i64,
    updated_at: i64,
}

impl GoalRow {
    fn into_goal(self) -> Goal {
        Goal {
            id: self.id,
            title: self.title,
            objective: self.objective,
            status: self.status,
            session_id: self.session_id,
            workspace_path: self.workspace_path,
            max_rounds: self.max_rounds,
            rounds: self.rounds,
            max_steps: self.max_steps,
            steps_used: self.steps_used,
            token_budget: self.token_budget,
            tokens_used: self.tokens_used,
            cost_budget_micros: self.cost_budget_micros,
            cost_used_micros: self.cost_used_micros,
            last_run_id: self.last_run_id,
            launch_json: self.launch_json,
            created_at: self.created_at,
            updated_at: self.updated_at,
        }
    }
}

impl Store {
    /// 新建目标；id 由本层生成。
    pub async fn create_goal(&self, new: NewGoal) -> Result<Goal> {
        let id = uuid::Uuid::new_v4().to_string();
        let now = now_millis();
        sqlx::query(
            "INSERT INTO goal (id, title, objective, status, session_id, workspace_path, \
             max_rounds, rounds, max_steps, steps_used, token_budget, tokens_used, \
             cost_budget_micros, cost_used_micros, last_run_id, launch_json, created_at, updated_at) \
             VALUES (?1, ?2, ?3, 'active', ?4, ?5, ?6, 0, ?7, 0, ?8, 0, ?9, 0, NULL, NULL, ?10, ?10)",
        )
        .bind(&id)
        .bind(&new.title)
        .bind(&new.objective)
        .bind(new.session_id.as_deref())
        .bind(new.workspace_path.as_deref())
        .bind(new.max_rounds)
        .bind(new.max_steps)
        .bind(new.token_budget)
        .bind(new.cost_budget_micros)
        .bind(now)
        .execute(&self.pool)
        .await?;
        Ok(Goal {
            id,
            title: new.title,
            objective: new.objective,
            status: "active".to_string(),
            session_id: new.session_id,
            workspace_path: new.workspace_path,
            max_rounds: new.max_rounds,
            rounds: 0,
            max_steps: new.max_steps,
            steps_used: 0,
            token_budget: new.token_budget,
            tokens_used: 0,
            cost_budget_micros: new.cost_budget_micros,
            cost_used_micros: 0,
            last_run_id: None,
            launch_json: None,
            created_at: now,
            updated_at: now,
        })
    }

    /// 按状态过滤（`None` 表示全部），按 `updated_at` 倒序。
    pub async fn list_goals(&self, status: Option<&str>, limit: i64) -> Result<Vec<Goal>> {
        let limit = limit.clamp(1, 500);
        let rows = match status {
            Some(status) => {
                sqlx::query_as::<_, GoalRow>(&format!(
                    "{SELECT_GOAL} WHERE status = ?1 ORDER BY updated_at DESC LIMIT ?2"
                ))
                .bind(status)
                .bind(limit)
                .fetch_all(&self.pool)
                .await?
            }
            None => {
                sqlx::query_as::<_, GoalRow>(&format!(
                    "{SELECT_GOAL} ORDER BY updated_at DESC LIMIT ?1"
                ))
                .bind(limit)
                .fetch_all(&self.pool)
                .await?
            }
        };
        Ok(rows.into_iter().map(GoalRow::into_goal).collect())
    }

    pub async fn get_goal(&self, id: &str) -> Result<Option<Goal>> {
        let row = sqlx::query_as::<_, GoalRow>(&format!("{SELECT_GOAL} WHERE id = ?1"))
            .bind(id)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(GoalRow::into_goal))
    }

    /// 局部更新；至少给一个字段。返回更新后的行，目标不存在时 `None`。
    pub async fn update_goal(&self, id: &str, patch: GoalPatch) -> Result<Option<Goal>> {
        let now = now_millis();
        sqlx::query(
            "UPDATE goal SET \
             title = COALESCE(?1, title), \
             objective = COALESCE(?2, objective), \
             status = COALESCE(?3, status), \
             max_rounds = COALESCE(?4, max_rounds), \
             max_steps = COALESCE(?5, max_steps), \
             token_budget = COALESCE(?6, token_budget), \
             cost_budget_micros = COALESCE(?7, cost_budget_micros), \
             updated_at = ?8 \
             WHERE id = ?9",
        )
        .bind(patch.title.as_deref())
        .bind(patch.objective.as_deref())
        .bind(patch.status.as_deref())
        .bind(patch.max_rounds)
        .bind(patch.max_steps)
        .bind(patch.token_budget)
        .bind(patch.cost_budget_micros)
        .bind(now)
        .bind(id)
        .execute(&self.pool)
        .await?;
        self.get_goal(id).await
    }

    /// 保存启动参数（P4-01 重启恢复）。
    pub async fn set_goal_launch(&self, id: &str, launch_json: &str) -> Result<()> {
        sqlx::query("UPDATE goal SET launch_json = ?1, updated_at = ?2 WHERE id = ?3")
            .bind(launch_json)
            .bind(now_millis())
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// 运行收尾时记账：轮次 +1、步数累加；达到轮次或步数上限自动完成。
    pub async fn advance_goal(
        &self,
        id: &str,
        run_id: &str,
        steps: u32,
        tokens: u64,
        cost_micros: u64,
    ) -> Result<Option<Goal>> {
        let now = now_millis();
        sqlx::query(
            "UPDATE goal SET rounds = rounds + 1, steps_used = steps_used + ?1, \
             tokens_used = tokens_used + ?2, cost_used_micros = cost_used_micros + ?3, \
             last_run_id = ?4, updated_at = ?5, \
             status = CASE \
                 WHEN rounds + 1 >= max_rounds THEN 'completed' \
                 WHEN max_steps > 0 AND steps_used + ?1 >= max_steps THEN 'completed' \
                 WHEN token_budget > 0 AND tokens_used + ?2 >= token_budget THEN 'completed' \
                 WHEN cost_budget_micros > 0 AND cost_used_micros + ?3 >= cost_budget_micros THEN 'completed' \
                 ELSE status END \
             WHERE id = ?6",
        )
        .bind(i64::from(steps))
        .bind(tokens as i64)
        .bind(cost_micros as i64)
        .bind(run_id)
        .bind(now)
        .bind(id)
        .execute(&self.pool)
        .await?;
        self.get_goal(id).await
    }
}
