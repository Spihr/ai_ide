-- P4-04 第三刀：目标费用预算（微美元；价格由设置/环境变量提供）。
ALTER TABLE goal ADD COLUMN cost_budget_micros INTEGER NOT NULL DEFAULT 0;
ALTER TABLE goal ADD COLUMN cost_used_micros INTEGER NOT NULL DEFAULT 0;
