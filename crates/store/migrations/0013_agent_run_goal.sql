-- P5-02：run 关联 goal，支持按目标聚合变更集。
ALTER TABLE agent_run ADD COLUMN goal_id TEXT;
CREATE INDEX IF NOT EXISTS idx_agent_run_goal ON agent_run(goal_id, created_at);
