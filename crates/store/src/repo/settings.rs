//! 通用设置：`setting` 表的键值读写。
//!
//! 只放「跨进程要记住、又不属于会话/消息」的小配置：写审批模式、团队开关等。
//! 值一律字符串，调用方自己解释；不做 JSON 解析，避免同一条设置在不同调用点
//! 被解释成两种形状。

use crate::model::now_millis;
use crate::Result;

impl crate::Store {
    /// 读一条设置；不存在返回 `None`。
    pub async fn get_setting(&self, key: &str) -> Result<Option<String>> {
        let value = sqlx::query_scalar::<_, String>("SELECT value FROM setting WHERE key = ?")
            .bind(key)
            .fetch_optional(&self.pool)
            .await?;
        Ok(value)
    }

    /// 写一条设置（同键覆盖）。
    pub async fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        sqlx::query(
            "INSERT INTO setting (key, value, updated_at) VALUES (?1, ?2, ?3) \
             ON CONFLICT (key) DO UPDATE SET value = excluded.value, \
             updated_at = excluded.updated_at",
        )
        .bind(key)
        .bind(value)
        .bind(now_millis())
        .execute(&self.pool)
        .await?;
        Ok(())
    }
}
