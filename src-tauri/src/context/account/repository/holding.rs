use anyhow::{Context, Result};
use async_trait::async_trait;
use sqlx::{Pool, Sqlite};

use super::date_in_row;
use crate::context::account::domain::{Holding, HoldingRepository};

#[derive(sqlx::FromRow)]
struct HoldingRow {
    id: String,
    account_id: String,
    asset_id: String,
    quantity: i64,
    average_price: i64,
    total_realized_pnl: i64,
    last_sold_date: Option<String>,
}

impl TryFrom<HoldingRow> for Holding {
    type Error = anyhow::Error;

    fn try_from(row: HoldingRow) -> Result<Self> {
        Ok(Holding::restore(
            row.id,
            row.account_id,
            row.asset_id,
            row.quantity,
            row.average_price,
            row.total_realized_pnl,
            row.last_sold_date.as_deref().map(date_in_row).transpose()?,
        ))
    }
}

/// SQLite implementation of the HoldingRepository.
#[derive(Clone)]
pub struct SqliteHoldingRepository {
    pool: Pool<Sqlite>,
}

impl SqliteHoldingRepository {
    /// Creates a new SqliteHoldingRepository.
    pub fn new(pool: Pool<Sqlite>) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl HoldingRepository for SqliteHoldingRepository {
    async fn get_by_account(&self, account_id: &str) -> Result<Vec<Holding>> {
        let rows = sqlx::query_as!(
            HoldingRow,
            r#"SELECT id, account_id, asset_id, quantity, average_price, total_realized_pnl, last_sold_date FROM holdings WHERE account_id = ?"#,
            account_id
        )
        .fetch_all(&self.pool)
        .await
        .with_context(|| format!("Failed to fetch holdings for account {}", account_id))?;

        rows.into_iter().map(Holding::try_from).collect()
    }

    async fn get_by_account_asset(
        &self,
        account_id: &str,
        asset_id: &str,
    ) -> Result<Option<Holding>> {
        let row = sqlx::query_as!(
            HoldingRow,
            r#"SELECT id, account_id, asset_id, quantity, average_price, total_realized_pnl, last_sold_date FROM holdings WHERE account_id = ? AND asset_id = ?"#,
            account_id,
            asset_id
        )
        .fetch_optional(&self.pool)
        .await
        .with_context(|| {
            format!(
                "Failed to fetch holding for account {} asset {}",
                account_id, asset_id
            )
        })?;

        row.map(Holding::try_from).transpose()
    }

    async fn upsert(&self, holding: Holding) -> Result<Holding> {
        let last_sold_date = holding
            .last_sold_date
            .map(crate::shared::domain::iso_date::iso_text);
        sqlx::query!(
            r#"INSERT INTO holdings (id, account_id, asset_id, quantity, average_price, total_realized_pnl, last_sold_date)
               VALUES (?, ?, ?, ?, ?, ?, ?)
               ON CONFLICT(account_id, asset_id) DO UPDATE SET
                   quantity = excluded.quantity,
                   average_price = excluded.average_price,
                   total_realized_pnl = excluded.total_realized_pnl,
                   last_sold_date = excluded.last_sold_date"#,
            holding.id,
            holding.account_id,
            holding.asset_id,
            holding.quantity,
            holding.average_price,
            holding.total_realized_pnl,
            last_sold_date
        )
        .execute(&self.pool)
        .await
        .with_context(|| {
            format!(
                "Failed to upsert holding for account {} asset {}",
                holding.account_id, holding.asset_id
            )
        })?;

        Ok(holding)
    }

    async fn delete(&self, id: &str) -> Result<()> {
        sqlx::query!(r#"DELETE FROM holdings WHERE id = ?"#, id)
            .execute(&self.pool)
            .await
            .with_context(|| format!("Failed to delete holding {}", id))?;

        Ok(())
    }

    async fn has_active_holdings_for_asset(&self, asset_id: &str) -> Result<bool> {
        let count = sqlx::query_scalar!(
            r#"SELECT COUNT(*) FROM holdings WHERE asset_id = ? AND quantity > 0"#,
            asset_id
        )
        .fetch_one(&self.pool)
        .await
        .with_context(|| format!("Failed to check active holdings for asset {}", asset_id))?;

        Ok(count > 0)
    }

    async fn count_active_for_account(&self, account_id: &str) -> Result<u32> {
        let count = sqlx::query_scalar!(
            r#"SELECT COUNT(*) as "count: i64" FROM holdings WHERE account_id = ? AND quantity > 0"#,
            account_id
        )
        .fetch_one(&self.pool)
        .await
        .with_context(|| format!("Failed to count active holdings for account {}", account_id))?;

        Ok(count as u32)
    }

    async fn delete_by_account_asset(&self, account_id: &str, asset_id: &str) -> Result<()> {
        sqlx::query!(
            r#"DELETE FROM holdings WHERE account_id = ? AND asset_id = ?"#,
            account_id,
            asset_id
        )
        .execute(&self.pool)
        .await
        .with_context(|| {
            format!(
                "Failed to delete holding for account {} asset {}",
                account_id, asset_id
            )
        })?;

        Ok(())
    }
}
