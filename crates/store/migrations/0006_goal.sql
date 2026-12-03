-- P4-01：目标表。首版只做持久化与 CRUD，自动续跑在后续切片接。
CREATE TABLE IF NOT EXISTS goal (
    id             TEXT    PRIMARY KEY,
    title          TEXT    NOT NULL,
    objective      TEXT    NOT NULL,
    status         TEXT    NOT NULL,
    session_id     TEXT,
    workspace_path TEXT,
    max_rounds     INTEGER NOT NULL,
    rounds         INTEGER NOT NULL DEFAULT 0,
    last_run_id    TEXT,
    created_at     INTEGER NOT NULL,
    updated_at     INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_goal_status ON goal(status);
CREATE INDEX IF NOT EXISTS idx_goal_session ON goal(session_id);
