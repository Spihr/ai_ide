-- P4-03 第一刀：按目标定时触发（固定间隔）。
CREATE TABLE IF NOT EXISTS schedule (
    id               TEXT    PRIMARY KEY,
    goal_id          TEXT    NOT NULL,
    title            TEXT    NOT NULL,
    interval_seconds INTEGER NOT NULL,
    enabled          INTEGER NOT NULL DEFAULT 1,
    next_run_at      INTEGER NOT NULL,
    last_run_at      INTEGER,
    created_at       INTEGER NOT NULL,
    updated_at       INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_schedule_due ON schedule(enabled, next_run_at);
