use super::super::domain::{
    AssetPrice, AssetPriceRepository, AssetPriceSource, DatedSplitFactor, ReportedSplit,
};
use crate::core::logger::BACKEND;
use crate::shared::infrastructure::uow::begin_write;
use anyhow::{Context, Result};
use async_trait::async_trait;
use sqlx::{Pool, Sqlite, SqliteConnection};
use std::collections::HashSet;
use std::str::FromStr;
use std::sync::{Mutex, OnceLock, PoisonError};

#[derive(sqlx::FromRow)]
struct AssetPriceRow {
    asset_id: String,
    date: String,
    price: i64,
    source: String,
}

/// Restores a stored price source. A value this build does not know — a retired provider —
/// reads as `Manual` and is logged once per distinct value for the life of the process,
/// however many rows and reads carry it.
pub(super) fn source_from_storage(value: &str) -> AssetPriceSource {
    AssetPriceSource::from_str(value).unwrap_or_else(|_| {
        if first_sighting(value) {
            tracing::warn!(
                target: BACKEND,
                value = %value,
                "unknown asset_prices.source value, read as Manual"
            );
        }
        AssetPriceSource::Manual
    })
}

/// Whether `value` is met for the first time in this process.
fn first_sighting(value: &str) -> bool {
    static SIGHTED: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    SIGHTED
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(value.to_string())
}

impl From<AssetPriceRow> for AssetPrice {
    fn from(row: AssetPriceRow) -> Self {
        let source = source_from_storage(&row.source);
        AssetPrice::restore(row.asset_id, row.date, row.price, source)
    }
}

/// SQLite implementation of AssetPriceRepository.
pub struct SqliteAssetPriceRepository {
    pool: Pool<Sqlite>,
}

impl SqliteAssetPriceRepository {
    /// Creates a new repository backed by the given connection pool.
    pub fn new(pool: Pool<Sqlite>) -> Self {
        Self { pool }
    }

    /// Writes `price` on `executor`: insert or overwrite of its `(asset_id, date)` key.
    async fn write_price<'e>(
        &self,
        executor: impl sqlx::Executor<'e, Database = Sqlite>,
        price: &AssetPrice,
    ) -> Result<()> {
        let source = price.source.to_string();
        sqlx::query!(
            "INSERT INTO asset_prices (asset_id, date, price, source) VALUES (?, ?, ?, ?)
             ON CONFLICT(asset_id, date) DO UPDATE SET price = excluded.price, source = excluded.source",
            price.asset_id,
            price.date,
            price.price,
            source,
        )
        .execute(executor)
        .await
        .context("Failed to upsert asset price")?;
        Ok(())
    }

    /// Deletes the `(asset_id, date)` row on `executor`.
    async fn delete_price<'e>(
        &self,
        executor: impl sqlx::Executor<'e, Database = Sqlite>,
        asset_id: &str,
        date: &str,
    ) -> Result<()> {
        sqlx::query!(
            "DELETE FROM asset_prices WHERE asset_id = ? AND date = ?",
            asset_id,
            date,
        )
        .execute(executor)
        .await
        .context("Failed to delete asset price")?;
        Ok(())
    }
}

#[derive(sqlx::FromRow)]
struct ReportedSplitRow {
    asset_id: String,
    date: String,
    new: i64,
    old: i64,
}

impl From<ReportedSplitRow> for ReportedSplit {
    fn from(row: ReportedSplitRow) -> Self {
        ReportedSplit::restore(row.asset_id, row.date, row.new, row.old)
    }
}

impl SqliteAssetPriceRepository {
    /// Writes `split` on `conn` (MKT-230).
    async fn write_reported_split(
        &self,
        conn: &mut SqliteConnection,
        split: &ReportedSplit,
    ) -> Result<()> {
        sqlx::query!(
            "INSERT INTO reported_splits (asset_id, date, new, old) VALUES (?, ?, ?, ?)
             ON CONFLICT(asset_id, date) DO UPDATE SET new = excluded.new, old = excluded.old",
            split.asset_id,
            split.date,
            split.new,
            split.old,
        )
        .execute(&mut *conn)
        .await
        .context("Failed to write reported split")?;
        Ok(())
    }

    /// Removes the reported split of `asset_id` on `date` (MKT-230).
    async fn remove_reported_split(
        &self,
        conn: &mut SqliteConnection,
        asset_id: &str,
        date: &str,
    ) -> Result<()> {
        sqlx::query!(
            "DELETE FROM reported_splits WHERE asset_id = ? AND date = ?",
            asset_id,
            date
        )
        .execute(&mut *conn)
        .await
        .context("Failed to remove reported split")?;
        Ok(())
    }
}

#[async_trait]
impl AssetPriceRepository for SqliteAssetPriceRepository {
    async fn upsert(&self, price: AssetPrice) -> Result<()> {
        self.write_price(&self.pool, &price).await
    }

    async fn get_latest(&self, asset_id: &str) -> Result<Option<AssetPrice>> {
        let row = sqlx::query_as!(
            AssetPriceRow,
            "SELECT asset_id, date, price, source FROM asset_prices WHERE asset_id = ? ORDER BY date DESC LIMIT 1",
            asset_id,
        )
        .fetch_optional(&self.pool)
        .await
        .context("Failed to fetch latest asset price")?;

        Ok(row.map(AssetPrice::from))
    }

    async fn get_all_for_asset(&self, asset_id: &str) -> Result<Vec<AssetPrice>> {
        let rows = sqlx::query_as!(
            AssetPriceRow,
            "SELECT asset_id, date, price, source FROM asset_prices WHERE asset_id = ? ORDER BY date DESC",
            asset_id,
        )
        .fetch_all(&self.pool)
        .await
        .context("Failed to fetch asset prices")?;

        Ok(rows.into_iter().map(AssetPrice::from).collect())
    }

    async fn get_by_asset_and_date(
        &self,
        asset_id: &str,
        date: &str,
    ) -> Result<Option<AssetPrice>> {
        let row = sqlx::query_as!(
            AssetPriceRow,
            "SELECT asset_id, date, price, source FROM asset_prices WHERE asset_id = ? AND date = ?",
            asset_id,
            date,
        )
        .fetch_optional(&self.pool)
        .await
        .context("Failed to fetch asset price by date")?;

        Ok(row.map(AssetPrice::from))
    }

    async fn delete(&self, asset_id: &str, date: &str) -> Result<()> {
        self.delete_price(&self.pool, asset_id, date).await
    }

    async fn record_reported_splits(
        &self,
        asset_id: &str,
        from: &str,
        splits: &[DatedSplitFactor],
    ) -> Result<bool> {
        let mut tx = begin_write(&self.pool)
            .await
            .context("Failed to begin reported splits write")?;
        let held = sqlx::query!(
            "SELECT date, new, old FROM reported_splits WHERE asset_id = ? AND date >= ?",
            asset_id,
            from
        )
        .fetch_all(&mut *tx)
        .await
        .context("Failed to read reported splits")?;
        let mut changed = false;
        for row in &held {
            if !splits.iter().any(|split| split.date == row.date) {
                self.remove_reported_split(&mut tx, asset_id, &row.date)
                    .await?;
                changed = true;
            }
        }
        // One split per date, the last reported winning: a record is written once.
        let mut read: Vec<&DatedSplitFactor> = Vec::new();
        // A split dated before the range is not the range's to keep: a later reading of
        // that range could not remove it.
        for factor in splits.iter().filter(|factor| factor.date.as_str() >= from) {
            read.retain(|kept| kept.date != factor.date);
            read.push(factor);
        }
        for factor in read {
            let split = ReportedSplit::of_asset(asset_id, factor);
            let unchanged = held
                .iter()
                .any(|row| row.date == split.date && row.new == split.new && row.old == split.old);
            if unchanged {
                continue;
            }
            self.write_reported_split(&mut tx, &split).await?;
            changed = true;
        }
        tx.commit()
            .await
            .context("Failed to commit reported splits write")?;
        Ok(changed)
    }

    async fn get_reported_splits(&self, asset_id: &str) -> Result<Vec<ReportedSplit>> {
        let rows = sqlx::query_as!(
            ReportedSplitRow,
            "SELECT asset_id, date, new, old FROM reported_splits WHERE asset_id = ? ORDER BY date",
            asset_id,
        )
        .fetch_all(&self.pool)
        .await
        .context("Failed to fetch reported splits")?;
        Ok(rows.into_iter().map(ReportedSplit::from).collect())
    }

    async fn replace_atomic(
        &self,
        asset_id: &str,
        original_date: &str,
        new_price: AssetPrice,
    ) -> Result<()> {
        debug_assert_eq!(
            asset_id, new_price.asset_id,
            "replace_atomic: asset_id parameter must match new_price.asset_id"
        );
        let mut tx = begin_write(&self.pool)
            .await
            .context("Failed to begin transaction")?;

        self.delete_price(&mut *tx, asset_id, original_date).await?;
        self.write_price(&mut *tx, &new_price).await?;

        tx.commit()
            .await
            .context("Failed to commit price replacement")?;
        Ok(())
    }
}

#[cfg(test)]
#[path = "asset_price_tests.rs"]
mod tests;
