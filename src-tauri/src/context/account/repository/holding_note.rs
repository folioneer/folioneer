use anyhow::{Context, Result};
use async_trait::async_trait;
use sqlx::{Pool, Sqlite};
use std::str::FromStr;

use crate::context::account::domain::{HoldingNote, HoldingNoteRepository, ThresholdDirection};
use crate::shared::infrastructure::uow::UnitOfWork;

#[derive(sqlx::FromRow)]
struct HoldingNoteRow {
    account_id: String,
    asset_id: String,
    text: String,
    threshold_price: Option<i64>,
    threshold_direction: Option<String>,
}

impl TryFrom<HoldingNoteRow> for HoldingNote {
    type Error = anyhow::Error;

    fn try_from(row: HoldingNoteRow) -> Result<Self> {
        let threshold_direction = row
            .threshold_direction
            .map(|direction| {
                ThresholdDirection::from_str(&direction).map_err(|_| {
                    anyhow::anyhow!("unknown threshold direction in DB: '{direction}'")
                })
            })
            .transpose()?;
        Ok(HoldingNote::from_storage(
            row.account_id,
            row.asset_id,
            row.text,
            row.threshold_price,
            threshold_direction,
        ))
    }
}

/// SQLite-backed implementation of `HoldingNoteRepository`.
pub struct SqliteHoldingNoteRepository {
    pool: Pool<Sqlite>,
}

impl SqliteHoldingNoteRepository {
    /// Creates a new repository backed by the given connection pool.
    pub fn new(pool: Pool<Sqlite>) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl HoldingNoteRepository for SqliteHoldingNoteRepository {
    async fn upsert(&self, note: &HoldingNote) -> Result<()> {
        let threshold_direction = note.threshold_direction.map(|d| d.to_string());
        sqlx::query!(
            r#"INSERT INTO holding_notes (account_id, asset_id, text, threshold_price, threshold_direction)
               VALUES (?, ?, ?, ?, ?)
               ON CONFLICT(account_id, asset_id) DO UPDATE SET
                   text = excluded.text,
                   threshold_price = excluded.threshold_price,
                   threshold_direction = excluded.threshold_direction"#,
            note.account_id,
            note.asset_id,
            note.text,
            note.threshold_price,
            threshold_direction
        )
        .execute(&self.pool)
        .await
        .context("upsert holding note")?;
        Ok(())
    }

    async fn delete(&self, account_id: &str, asset_id: &str) -> Result<()> {
        sqlx::query!(
            "DELETE FROM holding_notes WHERE account_id = ? AND asset_id = ?",
            account_id,
            asset_id
        )
        .execute(&self.pool)
        .await
        .context("delete holding note")?;
        Ok(())
    }

    async fn delete_all_of_account_in(
        &self,
        unit: &mut UnitOfWork,
        account_id: &str,
    ) -> Result<()> {
        sqlx::query!("DELETE FROM holding_notes WHERE account_id = ?", account_id)
            .execute(unit.connection())
            .await
            .context("delete the account's holding notes")?;
        Ok(())
    }

    async fn get_for_account(&self, account_id: &str) -> Result<Vec<HoldingNote>> {
        let rows = sqlx::query_as!(
            HoldingNoteRow,
            r#"SELECT account_id, asset_id, text, threshold_price, threshold_direction
               FROM holding_notes WHERE account_id = ?"#,
            account_id
        )
        .fetch_all(&self.pool)
        .await
        .context("get_for_account holding notes")?;
        rows.into_iter().map(HoldingNote::try_from).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::sqlite::SqlitePoolOptions;

    async fn make_pool() -> Pool<Sqlite> {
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

    async fn seed_account_and_asset(pool: &Pool<Sqlite>) {
        sqlx::query!(
            "INSERT INTO accounts (id, name, bank_name, currency, management_fees_enabled)
             VALUES ('acc-1', 'Test Account', '', 'EUR', 1),
                    ('acc-2', 'Other Account', '', 'EUR', 1)"
        )
        .execute(pool)
        .await
        .expect("seed account");
        sqlx::query!(
            "INSERT INTO assets (id, name, reference, asset_class, currency, risk_level, category_id, is_archived)
             VALUES ('asset-1', 'Test Asset', 'REF', 'Stocks', 'EUR', 3, 'default-uncategorized', 0)"
        )
        .execute(pool)
        .await
        .expect("seed asset");
    }

    fn note(account_id: &str) -> HoldingNote {
        HoldingNote::from_storage(
            account_id.to_string(),
            "asset-1".to_string(),
            "watch".to_string(),
            None,
            None,
        )
    }

    // ACC-006A — every note of the account, and no other's, is removed inside
    // the unit.
    #[tokio::test]
    async fn delete_all_of_account_in_removes_each_note() {
        let pool = make_pool().await;
        seed_account_and_asset(&pool).await;
        let repo = SqliteHoldingNoteRepository::new(pool.clone());
        for account in ["acc-1", "acc-2"] {
            repo.upsert(&note(account)).await.unwrap();
        }
        use crate::shared::infrastructure::uow::{SqliteTransactionManager, TransactionManager};
        let mut unit = SqliteTransactionManager::new(pool.clone())
            .begin()
            .await
            .unwrap();

        repo.delete_all_of_account_in(&mut unit, "acc-1")
            .await
            .unwrap();
        unit.commit().await.unwrap();

        let left = repo.get_for_account("acc-1").await.unwrap();
        assert!(left.is_empty(), "{left:?}");
        assert_eq!(repo.get_for_account("acc-2").await.unwrap().len(), 1);
    }
}
