-- P4-04 第一刀：目标级步数预算（token 预算需要先接 usage，后续刀）。
ALTER TABLE goal ADD COLUMN max_steps INTEGER NOT NULL DEFAULT 0;
ALTER TABLE goal ADD COLUMN steps_used INTEGER NOT NULL DEFAULT 0;
