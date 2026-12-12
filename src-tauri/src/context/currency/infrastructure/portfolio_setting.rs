use crate::context::currency::domain::{PortfolioSetting, PortfolioSettingRepository};
use anyhow::{Context, Result};
use async_trait::async_trait;
use sqlx::SqlitePool;

/// SQLite-backed implementation of `PortfolioSettingRepository`.
pub struct SqlitePortfolioSettingRepository {
    pool: SqlitePool,
}

impl SqlitePortfolioSettingRepository {
    /// Creates a new repository backed by the given connection pool.
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl PortfolioSettingRepository for SqlitePortfolioSettingRepository {
    async fn get(&self, name: &str) -> Result<Option<String>> {
        sqlx::query_scalar!("SELECT value FROM portfolio_settings WHERE name = ?", name)
            .fetch_optional(&self.pool)
            .await
            .with_context(|| format!("Failed to read portfolio setting {name}"))
    }

    async fn set(&self, setting: &PortfolioSetting) -> Result<()> {
        sqlx::query!(
            r#"INSERT INTO portfolio_settings (name, value) VALUES (?, ?)
               ON CONFLICT(name) DO UPDATE SET value = excluded.value"#,
            setting.name,
            setting.value
        )
        .execute(&self.pool)
        .await
        .context("Failed to write portfolio setting")?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::sqlite::SqlitePoolOptions;

    async fn make_pool() -> SqlitePool {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .expect("test pool");
        sqlx::migrate!("./migrations")
            .run(&pool)
            .await
            .expect("migrations");
        pool
    }

    fn reference(value: &str) -> PortfolioSetting {
        PortfolioSetting {
            name: "reference_currency".to_string(),
            value: value.to_string(),
        }
    }

    // GPF-011 — a setting written is read back, its last value winning.
    #[tokio::test]
    async fn a_setting_written_is_read_back() {
        let pool = make_pool().await;
        let repo = SqlitePortfolioSettingRepository::new(pool.clone());

        assert_eq!(repo.get("reference_currency").await.unwrap(), None);
        repo.set(&reference("CHF")).await.unwrap();
        repo.set(&reference("CHF")).await.unwrap();
        repo.set(&reference("USD")).await.unwrap();

        assert_eq!(
            repo.get("reference_currency").await.unwrap().as_deref(),
            Some("USD")
        );
    }
}
