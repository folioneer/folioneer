use crate::context::currency::domain::{PortfolioSetting, PortfolioSettingRepository};
use crate::shared::domain::{
    ChangeDraft, LogicalTimestamp, Operation, Origin, RecordIdentity, RecordKind,
};
use crate::shared::infrastructure::change_recorder::{
    ChangeRecorder, NoopChangeRecorder, RankColumns,
};
use crate::shared::infrastructure::uow::begin_write;
use anyhow::{Context, Result};
use async_trait::async_trait;
use sqlx::{SqliteConnection, SqlitePool};
use std::sync::Arc;

/// SQLite-backed implementation of `PortfolioSettingRepository`.
pub struct SqlitePortfolioSettingRepository {
    pool: SqlitePool,
    change_recorder: Arc<dyn ChangeRecorder>,
}

impl SqlitePortfolioSettingRepository {
    /// Creates a new repository backed by the given connection pool.
    pub fn new(pool: SqlitePool) -> Self {
        Self {
            pool,
            change_recorder: Arc::new(NoopChangeRecorder),
        }
    }

    /// Attaches the change recorder every write appends through (SYN-020).
    pub fn with_change_recorder(mut self, change_recorder: Arc<dyn ChangeRecorder>) -> Self {
        self.change_recorder = change_recorder;
        self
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
        let mut tx = begin_write(&self.pool)
            .await
            .context("Failed to begin portfolio setting write")?;
        let stored = sqlx::query!(
            "SELECT value, sync_logical_timestamp FROM portfolio_settings WHERE name = ?",
            setting.name
        )
        .fetch_optional(&mut *tx)
        .await
        .context("Failed to read portfolio setting before writing it")?;
        if stored
            .as_ref()
            .is_some_and(|row| row.value == setting.value)
        {
            return Ok(());
        }
        sqlx::query!(
            r#"INSERT INTO portfolio_settings (name, value) VALUES (?, ?)
               ON CONFLICT(name) DO UPDATE SET value = excluded.value"#,
            setting.name,
            setting.value
        )
        .execute(&mut *tx)
        .await
        .context("Failed to write portfolio setting")?;
        let (operation, based_on) = match &stored {
            Some(row) => (
                Operation::Updated,
                row.sync_logical_timestamp
                    .as_deref()
                    .and_then(LogicalTimestamp::from_wire),
            ),
            None => (Operation::Created, None),
        };
        let draft = ChangeDraft::new(
            RecordKind::PortfolioSetting,
            RecordIdentity::canonical(RecordKind::PortfolioSetting, &[&setting.name]),
            operation,
            Origin::User,
            based_on,
            Some(serde_json::to_string(setting)?),
        );
        if let Some(rank) = self.change_recorder.record(&mut tx, draft).await? {
            let columns = RankColumns::from(rank);
            sqlx::query!(
                "UPDATE portfolio_settings SET sync_logical_timestamp = ?, sync_origin = ?, sync_device_id = ?
                 WHERE name = ?",
                columns.logical_timestamp,
                columns.origin,
                columns.device_id,
                setting.name
            )
            .execute(&mut *tx)
            .await
            .context("Failed to stamp rank on portfolio setting")?;
        }
        tx.commit()
            .await
            .context("Failed to commit portfolio setting write")
    }

    async fn discard(&self, conn: &mut SqliteConnection) -> Result<()> {
        sqlx::query!("DELETE FROM portfolio_settings")
            .execute(conn)
            .await
            .context("Failed to discard portfolio settings")?;
        Ok(())
    }

    async fn list(&self) -> Result<Vec<PortfolioSetting>> {
        let rows = sqlx::query!("SELECT name, value FROM portfolio_settings ORDER BY name")
            .fetch_all(&self.pool)
            .await
            .context("Failed to list portfolio settings")?;
        Ok(rows
            .into_iter()
            .map(|row| PortfolioSetting {
                name: row.name,
                value: row.value,
            })
            .collect())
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
        assert_eq!(repo.list().await.unwrap(), vec![reference("USD")]);
    }
}
