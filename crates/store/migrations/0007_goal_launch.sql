-- P4-01 续跑：保存发起该目标时使用的启动参数，供重启后恢复。
ALTER TABLE goal ADD COLUMN launch_json TEXT;
