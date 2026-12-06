//! 定时任务仓储（P4-03 第一刀）：固定间隔触发目标。

use crate::model::{now_millis, NewSchedule, Schedule, SchedulePatch};
use crate::{Result, Store};

const SELECT_SCHEDULE: &str = "SELECT id, goal_id, title, interval_seconds, enabled, next_run_at, \
     last_run_at, created_at, updated_at FROM schedule";

#[derive(Debug, sqlx::FromRow)]
struct ScheduleRow {
    id: String,
    goal_id: String,
    title: String,
    interval_seconds: i64,
    enabled: i64,
    next_run_at: i64,
    last_run_at: Option<i64>,
    created_at: i64,
    updated_at: i64,
}

impl ScheduleRow {
    fn into_schedule(self) -> Schedule {
        Schedule {
            id: self.id,
            goal_id: self.goal_id,
            title: self.title,
            interval_seconds: self.interval_seconds,
            enabled: self.enabled != 0,
            next_run_at: self.next_run_at,
            last_run_at: self.last_run_at,
            created_at: self.created_at,
            updated_at: self.updated_at,
        }
    }
}

impl Store {
    pub async fn create_schedule(&self, new: NewSchedule) -> Result<Schedule> {
        let id = uuid::Uuid::new_v4().to_string();
        let now = now_millis();
        sqlx::query(
            "INSERT INTO schedule (id, goal_id, title, interval_seconds, enabled, next_run_at, \
             last_run_at, created_at, updated_at) \
             VALUES (?1, ?2, ?3, ?4, 1, ?5, NULL, ?6, ?6)",
        )
        .bind(&id)
        .bind(&new.goal_id)
        .bind(&new.title)
        .bind(new.interval_seconds)
        .bind(new.next_run_at)
        .bind(now)
        .execute(&self.pool)
        .await?;
        Ok(Schedule {
            id,
            goal_id: new.goal_id,
            title: new.title,
            interval_seconds: new.interval_seconds,
            enabled: true,
            next_run_at: new.next_run_at,
            last_run_at: None,
            created_at: now,
            updated_at: now,
        })
    }

    pub async fn list_schedules(&self, limit: i64) -> Result<Vec<Schedule>> {
        let rows = sqlx::query_as::<_, ScheduleRow>(&format!(
            "{SELECT_SCHEDULE} ORDER BY next_run_at ASC LIMIT ?1"
        ))
        .bind(limit.clamp(1, 500))
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(ScheduleRow::into_schedule).collect())
    }

    /// 已到点且启用的任务；worker 每轮取一批。
    pub async fn due_schedules(&self, now: i64, limit: i64) -> Result<Vec<Schedule>> {
        let rows = sqlx::query_as::<_, ScheduleRow>(&format!(
            "{SELECT_SCHEDULE} WHERE enabled = 1 AND next_run_at <= ?1 \
             ORDER BY next_run_at ASC LIMIT ?2"
        ))
        .bind(now)
        .bind(limit.clamp(1, 100))
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(ScheduleRow::into_schedule).collect())
    }

    pub async fn update_schedule(
        &self,
        id: &str,
        patch: SchedulePatch,
    ) -> Result<Option<Schedule>> {
        let now = now_millis();
        sqlx::query(
            "UPDATE schedule SET \
             title = COALESCE(?1, title), \
             interval_seconds = COALESCE(?2, interval_seconds), \
             enabled = COALESCE(?3, enabled), \
             next_run_at = COALESCE(?4, next_run_at), \
             updated_at = ?5, lease_owner = NULL, lease_until = NULL \
             WHERE id = ?6",
        )
        .bind(patch.title.as_deref())
        .bind(patch.interval_seconds)
        .bind(patch.enabled.map(|value| if value { 1_i64 } else { 0_i64 }))
        .bind(patch.next_run_at)
        .bind(now)
        .bind(id)
        .execute(&self.pool)
        .await?;
        let row = sqlx::query_as::<_, ScheduleRow>(&format!("{SELECT_SCHEDULE} WHERE id = ?1"))
            .bind(id)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(ScheduleRow::into_schedule))
    }

    pub async fn delete_schedule(&self, id: &str) -> Result<bool> {
        let result = sqlx::query("DELETE FROM schedule WHERE id = ?1")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(result.rows_affected() > 0)
    }

    /// 抢占到期任务：用租约避免多个内核重复触发。
    ///
    /// 候选只取「启用且到点」，真正生效靠逐条条件更新；租约过期的任务可以被
    /// 下一个实例接手，进程崩溃后不会永久卡住。
    pub async fn claim_due_schedules(
        &self,
        owner: &str,
        now: i64,
        lease_ms: i64,
        limit: i64,
    ) -> Result<Vec<Schedule>> {
        let candidates = self.due_schedules(now, limit).await?;
        let mut claimed = Vec::new();
        for schedule in candidates {
            let result = sqlx::query(
                "UPDATE schedule SET lease_owner = ?1, lease_until = ?2, updated_at = ?3 \
                 WHERE id = ?4 AND enabled = 1 AND next_run_at <= ?3 \
                 AND (lease_owner IS NULL OR lease_until IS NULL OR lease_until < ?3)",
            )
            .bind(owner)
            .bind(now + lease_ms)
            .bind(now)
            .bind(&schedule.id)
            .execute(&self.pool)
            .await?;
            if result.rows_affected() > 0 {
                claimed.push(schedule);
            }
        }
        Ok(claimed)
    }

    /// 触发后推进下一次；`interval_seconds` 取当前值，避免长间隔漂移。
    pub async fn mark_schedule_ran(&self, id: &str, now: i64) -> Result<Option<Schedule>> {
        sqlx::query(
            "UPDATE schedule SET last_run_at = ?1, \
             next_run_at = ?1 + interval_seconds * 1000, updated_at = ?1, \
             lease_owner = NULL, lease_until = NULL WHERE id = ?2",
        )
        .bind(now)
        .bind(id)
        .execute(&self.pool)
        .await?;
        let row = sqlx::query_as::<_, ScheduleRow>(&format!("{SELECT_SCHEDULE} WHERE id = ?1"))
            .bind(id)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(ScheduleRow::into_schedule))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::NewGoal;

    #[tokio::test]
    async fn claim_is_exclusive_until_lease_expires() {
        let store = Store::open_in_memory().await.expect("内存库");
        let goal = store
            .create_goal(NewGoal {
                title: "定时".into(),
                objective: "跑".into(),
                session_id: None,
                workspace_path: None,
                max_rounds: 3,
                max_steps: 0,
                token_budget: 0,
                cost_budget_micros: 0,
            })
            .await
            .expect("目标");
        let now = crate::model::now_millis();
        let schedule = store
            .create_schedule(NewSchedule {
                goal_id: goal.id,
                title: "每 5 分钟".into(),
                interval_seconds: 300,
                next_run_at: now - 1000,
            })
            .await
            .expect("定时任务");

        let first = store
            .claim_due_schedules("owner-a", now, 60_000, 10)
            .await
            .expect("第一次抢占");
        assert_eq!(first.len(), 1);
        let second = store
            .claim_due_schedules("owner-b", now, 60_000, 10)
            .await
            .expect("租约内第二次");
        assert!(second.is_empty(), "租约内不应被另一个实例抢到");

        let after = store
            .claim_due_schedules("owner-b", now + 61_000, 60_000, 10)
            .await
            .expect("租约过期后");
        assert_eq!(after.len(), 1);

        store
            .mark_schedule_ran(&schedule.id, now + 61_000)
            .await
            .expect("推进");
        let next = store
            .claim_due_schedules("owner-c", now + 61_000, 60_000, 10)
            .await
            .expect("推进后");
        assert!(next.is_empty(), "推进 next_run_at 后不应立刻再触发");
    }
}
