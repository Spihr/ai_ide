-- P4-04 第二刀：目标级 token 预算（input+output 累计）。
ALTER TABLE goal ADD COLUMN token_budget INTEGER NOT NULL DEFAULT 0;
ALTER TABLE goal ADD COLUMN tokens_used INTEGER NOT NULL DEFAULT 0;
