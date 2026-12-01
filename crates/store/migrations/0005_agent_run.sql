-- M9 P0：Agent 运行树与消息归属。
--
-- 设计要点（见 docs/26 §3.3）：
--   * message 仍是一张表；Agent 消息多三列，普通对话三列为 NULL / 0。
--   * is_subagent 是「上下文准入」标记而不是展示字段：历史装配只看 0，
--     子 run 的中间消息不会污染主 Agent 的下一轮上下文。
--   * agent_run.workspace_path 存绝对路径而不是运行期 workspace_id：
--     后者每次打开工作区都会变，重启后无法恢复。
--   * 迁移是纯加法：只 ADD COLUMN / CREATE TABLE / CREATE INDEX。
--     回滚依赖 `Store::connect` 在迁移前自动备份的 sessions.db.bak-*，
--     sqlx 不做 down migration。
ALTER TABLE message ADD COLUMN agent_id TEXT;
ALTER TABLE message ADD COLUMN run_id TEXT;
ALTER TABLE message ADD COLUMN is_subagent INTEGER NOT NULL DEFAULT 0;

CREATE INDEX IF NOT EXISTS idx_message_run
    ON message (run_id, created_at);

CREATE TABLE IF NOT EXISTS agent_run (
    id                TEXT    PRIMARY KEY,
    parent_run_id     TEXT    REFERENCES agent_run (id) ON DELETE SET NULL,
    session_id        TEXT    NOT NULL REFERENCES session (id),
    workspace_path    TEXT,
    agent_id          TEXT    NOT NULL,
    profile_id        TEXT    NOT NULL,
    -- running / completed / failed / cancelled / interrupted
    status            TEXT    NOT NULL,
    goal              TEXT    NOT NULL,
    summary           TEXT,
    steps             INTEGER NOT NULL DEFAULT 0,
    prompt_tokens     INTEGER NOT NULL DEFAULT 0,
    completion_tokens INTEGER NOT NULL DEFAULT 0,
    usage_json        TEXT,
    artifacts_json    TEXT    NOT NULL DEFAULT '[]',
    plan_json         TEXT    NOT NULL DEFAULT '[]',
    created_at        INTEGER NOT NULL,
    finished_at       INTEGER
);

CREATE INDEX IF NOT EXISTS idx_agent_run_session
    ON agent_run (session_id, created_at DESC);
CREATE INDEX IF NOT EXISTS idx_agent_run_parent
    ON agent_run (parent_run_id, created_at);
CREATE INDEX IF NOT EXISTS idx_agent_run_status
    ON agent_run (status);

-- 通用设置：先服务「写审批模式」，后续技能 / 团队开关复用。
CREATE TABLE IF NOT EXISTS setting (
    key        TEXT    PRIMARY KEY,
    value      TEXT    NOT NULL,
    updated_at INTEGER NOT NULL
);
