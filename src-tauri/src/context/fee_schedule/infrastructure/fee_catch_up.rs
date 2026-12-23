use anyhow::{Context, Result};
use async_trait::async_trait;
use sqlx::{Pool, Sqlite};

use super::StoredDate;
use crate::context::fee_schedule::domain::{FeeCatchUpPosition, FeeCatchUpRepository};
use crate::shared::domain::iso_date::iso_text;
use crate::shared::infrastructure::uow::{begin_write, UnitOfWork};

#[derive(sqlx::FromRow)]
struct FeeCatchUpPositionRow {
    account_id: String,
    asset_id: String,
    last_applied_period: String,
}

impl TryFrom<FeeCatchUpPositionRow> for FeeCatchUpPosition {
    type Error = anyhow::Error;

    fn try_from(row: FeeCatchUpPositionRow) -> Result<Self> {
        Ok(FeeCatchUpPosition {
            account_id: row.account_id,
            asset_id: row.asset_id,
            last_applied_period: StoredDate(row.last_applied_period).day()?,
        })
    }
}

/// SQLite-backed implementation of `FeeCatchUpRepository`. Owns the
/// `fee_catch_up_positions` table.
pub struct SqliteFeeCatchUpRepository {
    pool: Pool<Sqlite>,
}

impl SqliteFeeCatchUpRepository {
    /// Creates a new repository backed by the given connection pool.
    pub fn new(pool: Pool<Sqlite>) -> Self {
        Self { pool }
    }
}

/// Moves the stored cursor to `incoming` on `executor`, never backwards (FEE-043).
async fn upsert_position<'e>(
    executor: impl sqlx::Executor<'e, Database = Sqlite>,
    incoming: &FeeCatchUpPosition,
) -> Result<FeeCatchUpPosition> {
    let last_applied_period = iso_text(incoming.last_applied_period);
    let stored = sqlx::query_as!(
        FeeCatchUpPositionRow,
        r#"INSERT INTO fee_catch_up_positions (account_id, asset_id, last_applied_period)
           VALUES (?, ?, ?)
           ON CONFLICT(account_id, asset_id) DO UPDATE SET
               last_applied_period = MAX(last_applied_period, excluded.last_applied_period)
           RETURNING account_id, asset_id, last_applied_period"#,
        incoming.account_id,
        incoming.asset_id,
        last_applied_period
    )
    .fetch_one(executor)
    .await
    .context("upsert fee catch-up position")?;
    stored.try_into()
}

#[async_trait]
impl FeeCatchUpRepository for SqliteFeeCatchUpRepository {
    async fn get_by_account_asset(
        &self,
        account_id: &str,
        asset_id: &str,
    ) -> Result<Option<FeeCatchUpPosition>> {
        let row = sqlx::query_as!(
            FeeCatchUpPositionRow,
            r#"SELECT account_id, asset_id, last_applied_period
               FROM fee_catch_up_positions WHERE account_id = ? AND asset_id = ?"#,
            account_id,
            asset_id
        )
        .fetch_optional(&self.pool)
        .await
        .context("get_by_account_asset fee catch-up position")?;
        row.map(FeeCatchUpPosition::try_from).transpose()
    }

    async fn get_by_account(&self, account_id: &str) -> Result<Vec<FeeCatchUpPosition>> {
        let rows = sqlx::query_as!(
            FeeCatchUpPositionRow,
            r#"SELECT account_id, asset_id, last_applied_period
               FROM fee_catch_up_positions WHERE account_id = ?"#,
            account_id
        )
        .fetch_all(&self.pool)
        .await
        .context("get_by_account fee catch-up positions")?;
        rows.into_iter().map(FeeCatchUpPosition::try_from).collect()
    }

    async fn upsert(&self, incoming: FeeCatchUpPosition) -> Result<FeeCatchUpPosition> {
        // FEE-049 — in a transaction of its own: the statement returns its row, and on the
        // pool a commit failing after that row would go unseen.
        let mut tx = begin_write(&self.pool)
            .await
            .context("begin upsert fee catch-up position")?;
        let stored = upsert_position(&mut *tx, &incoming).await?;
        tx.commit()
            .await
            .context("commit upsert fee catch-up position")?;
        Ok(stored)
    }

    async fn upsert_in(&self, unit: &mut UnitOfWork, incoming: FeeCatchUpPosition) -> Result<()> {
        upsert_position(unit.connection(), &incoming).await?;
        Ok(())
    }

    async fn delete_by_account_asset(&self, account_id: &str, asset_id: &str) -> Result<()> {
        sqlx::query!(
            "DELETE FROM fee_catch_up_positions WHERE account_id = ? AND asset_id = ?",
            account_id,
            asset_id
        )
        .execute(&self.pool)
        .await
        .context("delete fee catch-up position")?;
        Ok(())
    }

    async fn delete_all_of_account_in(
        &self,
        unit: &mut UnitOfWork,
        account_id: &str,
    ) -> Result<()> {
        sqlx::query!(
            "DELETE FROM fee_catch_up_positions WHERE account_id = ?",
            account_id
        )
        .execute(unit.connection())
        .await
        .context("delete the account's fee catch-up positions")?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::domain::iso_date::day;
    use sqlx::sqlite::SqlitePoolOptions;

    async fn setup_pool() -> Pool<Sqlite> {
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

    /// Seeds an account and an asset so the FK on fee_catch_up_positions is satisfied.
    async fn seed_account_and_asset(pool: &Pool<Sqlite>, account_id: &str, asset_id: &str) {
        sqlx::query!(
            "INSERT INTO accounts (id, name, bank_name, currency, management_fees_enabled)
             VALUES (?, 'Test Account', '', 'EUR', 1)",
            account_id,
        )
        .execute(pool)
        .await
        .expect("seed account");
        sqlx::query!(
            "INSERT INTO assets (id, name, reference, asset_class, currency, risk_level, category_id, is_archived)
             VALUES (?, 'Test Asset', 'REF', 'Stocks', 'EUR', 3, 'default-uncategorized', 0)",
            asset_id,
        )
        .execute(pool)
        .await
        .expect("seed asset");
    }

    fn position(account_id: &str, asset_id: &str, period: &str) -> FeeCatchUpPosition {
        FeeCatchUpPosition {
            account_id: account_id.to_string(),
            asset_id: asset_id.to_string(),
            last_applied_period: day(period),
        }
    }

    // FEE-043 — upsert persists a first catch-up position, read back by (account, asset).
    #[tokio::test]
    async fn upsert_persists_first_catch_up_position() {
        let pool = setup_pool().await;
        seed_account_and_asset(&pool, "acc-1", "asset-1").await;
        let repo = SqliteFeeCatchUpRepository::new(pool);

        repo.upsert(position("acc-1", "asset-1", "2026-07-31"))
            .await
            .unwrap();

        let stored = repo
            .get_by_account_asset("acc-1", "asset-1")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(stored.last_applied_period, day("2026-07-31"));
    }

    // FEE-049 — a cursor whose commit fails is an error, never reported as saved.
    #[tokio::test]
    async fn fee_049_a_cursor_whose_commit_fails_is_an_error() {
        let pool = setup_pool().await;
        seed_account_and_asset(&pool, "acc-1", "asset-1").await;
        let repo = SqliteFeeCatchUpRepository::new(pool.clone());
        pool.acquire()
            .await
            .unwrap()
            .lock_handle()
            .await
            .unwrap()
            .set_commit_hook(|| false);

        let saved = repo
            .upsert(position("acc-1", "asset-1", "2026-07-31"))
            .await;

        assert!(saved.is_err(), "{saved:?}");
        assert!(repo.get_by_account("acc-1").await.unwrap().is_empty());
    }

    // ACC-006A — every catch-up position of the account, and no other's, is removed inside
    // the unit.
    #[tokio::test]
    async fn delete_all_of_account_in_removes_each_position() {
        let pool = setup_pool().await;
        seed_account_and_asset(&pool, "acc-1", "asset-1").await;
        seed_account_and_asset(&pool, "acc-2", "asset-2").await;
        let repo = SqliteFeeCatchUpRepository::new(pool.clone());
        for (account, asset) in [("acc-1", "asset-1"), ("acc-2", "asset-2")] {
            repo.upsert(position(account, asset, "2026-07-31"))
                .await
                .unwrap();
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

        let left = repo.get_by_account("acc-1").await.unwrap();
        assert!(left.is_empty(), "{left:?}");
        assert_eq!(repo.get_by_account("acc-2").await.unwrap().len(), 1);
    }

    // FEE-043 — an OLDER incoming period never moves the stored cursor backwards.
    #[tokio::test]
    async fn upsert_never_moves_backwards() {
        let pool = setup_pool().await;
        seed_account_and_asset(&pool, "acc-1", "asset-1").await;
        let repo = SqliteFeeCatchUpRepository::new(pool);

        repo.upsert(position("acc-1", "asset-1", "2026-08-31"))
            .await
            .unwrap();
        // A long-paused device publishes an older position — must not regress August.
        repo.upsert(position("acc-1", "asset-1", "2026-07-31"))
            .await
            .unwrap();

        let stored = repo
            .get_by_account_asset("acc-1", "asset-1")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            stored.last_applied_period,
            day("2026-08-31"),
            "FEE-043: the later of stored and incoming prevails"
        );
    }

    // FEE-043 — a NEWER incoming period advances the cursor (the symmetric case).
    #[tokio::test]
    async fn upsert_advances_on_newer_incoming() {
        let pool = setup_pool().await;
        seed_account_and_asset(&pool, "acc-1", "asset-1").await;
        let repo = SqliteFeeCatchUpRepository::new(pool);

        repo.upsert(position("acc-1", "asset-1", "2026-07-31"))
            .await
            .unwrap();
        repo.upsert(position("acc-1", "asset-1", "2026-08-31"))
            .await
            .unwrap();

        let stored = repo
            .get_by_account_asset("acc-1", "asset-1")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(stored.last_applied_period, day("2026-08-31"));
    }

    // get_by_account_asset — None when generation has never run for this holding.
    #[tokio::test]
    async fn get_by_account_asset_none_when_absent() {
        let pool = setup_pool().await;
        seed_account_and_asset(&pool, "acc-1", "asset-1").await;
        let repo = SqliteFeeCatchUpRepository::new(pool);

        assert!(repo
            .get_by_account_asset("acc-1", "asset-1")
            .await
            .unwrap()
            .is_none());
    }
}
