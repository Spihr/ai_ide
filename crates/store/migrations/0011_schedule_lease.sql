-- P4-03：调度租约，避免多个内核同时触发同一任务。
ALTER TABLE schedule ADD COLUMN lease_owner TEXT;
ALTER TABLE schedule ADD COLUMN lease_until INTEGER;
