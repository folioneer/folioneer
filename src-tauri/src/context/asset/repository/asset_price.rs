use super::super::domain::{
    AssetPrice, AssetPriceRepository, AssetPriceSource, DatedSplitFactor, ReportedSplit,
};
use crate::core::logger::BACKEND;
use crate::shared::domain::iso_date::{iso_text, stored_date};
use crate::shared::infrastructure::uow::begin_write;
use anyhow::{Context, Result};
use async_trait::async_trait;
use jiff::civil::Date;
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

/// The date a row holds, refused when the text is none (ADR-028).
fn date_in_row(text: &str) -> Result<Date> {
    stored_date(text).ok_or_else(|| anyhow::anyhow!("unreadable date in DB: '{text}'"))
}

impl TryFrom<AssetPriceRow> for AssetPrice {
    type Error = anyhow::Error;

    fn try_from(row: AssetPriceRow) -> Result<Self> {
        let source = source_from_storage(&row.source);
        let date = date_in_row(&row.date)?;
        Ok(AssetPrice::restore(row.asset_id, date, row.price, source))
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
        let date = iso_text(price.date);
        sqlx::query!(
            "INSERT INTO asset_prices (asset_id, date, price, source) VALUES (?, ?, ?, ?)
             ON CONFLICT(asset_id, date) DO UPDATE SET price = excluded.price, source = excluded.source",
            price.asset_id,
            date,
            price.price,
            source,
        )
        .execute(executor)
        .await
        .context("Failed to upsert asset price")?;
        Ok(())
    }

    /// Deletes the asset's row of that day on `connection`.
    async fn delete_price(
        &self,
        connection: &mut SqliteConnection,
        asset_id: &str,
        date: Date,
    ) -> Result<()> {
        let Some(key) = stored_key(&mut *connection, asset_id, date).await? else {
            return Ok(());
        };
        sqlx::query!(
            "DELETE FROM asset_prices WHERE asset_id = ? AND date = ?",
            asset_id,
            key,
        )
        .execute(connection)
        .await
        .context("Failed to delete asset price")?;
        Ok(())
    }
}

/// The text the asset's row of that day is stored under, when it has one. Until 0.28 a date
/// typed `2026-4-6` was stored as typed and is its row's key: the row is found by the day it
/// names, after the one written `YYYY-MM-DD`.
async fn stored_key<'e>(
    executor: impl sqlx::Executor<'e, Database = Sqlite>,
    asset_id: &str,
    date: Date,
) -> Result<Option<String>> {
    let written = iso_text(date);
    let keys = sqlx::query_scalar!(
        "SELECT date FROM asset_prices WHERE asset_id = ? AND (date = ? OR length(date) < 10)
         ORDER BY length(date) DESC",
        asset_id,
        written,
    )
    .fetch_all(executor)
    .await
    .context("Failed to look for the price of a day")?;
    Ok(keys.into_iter().find(|key| stored_date(key) == Some(date)))
}

#[derive(sqlx::FromRow)]
struct ReportedSplitRow {
    asset_id: String,
    date: String,
    new: i64,
    old: i64,
}

impl TryFrom<ReportedSplitRow> for ReportedSplit {
    type Error = anyhow::Error;

    fn try_from(row: ReportedSplitRow) -> Result<Self> {
        let date = date_in_row(&row.date)?;
        Ok(ReportedSplit::restore(row.asset_id, date, row.new, row.old))
    }
}

impl SqliteAssetPriceRepository {
    /// Writes `split` on `conn` (MKT-230).
    async fn write_reported_split(
        &self,
        conn: &mut SqliteConnection,
        split: &ReportedSplit,
    ) -> Result<()> {
        let date = iso_text(split.date);
        sqlx::query!(
            "INSERT INTO reported_splits (asset_id, date, new, old) VALUES (?, ?, ?, ?)
             ON CONFLICT(asset_id, date) DO UPDATE SET new = excluded.new, old = excluded.old",
            split.asset_id,
            date,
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
        date: Date,
    ) -> Result<()> {
        let date = iso_text(date);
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

        row.map(AssetPrice::try_from).transpose()
    }

    async fn get_latest_of_each(&self) -> Result<Vec<AssetPrice>> {
        let rows = sqlx::query_as!(
            AssetPriceRow,
            "SELECT asset_id, date, price, source FROM asset_prices AS latest WHERE date = (SELECT MAX(date) FROM asset_prices WHERE asset_id = latest.asset_id)",
        )
        .fetch_all(&self.pool)
        .await
        .context("Failed to fetch the latest price of each asset")?;

        rows.into_iter().map(AssetPrice::try_from).collect()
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

        rows.into_iter().map(AssetPrice::try_from).collect()
    }

    async fn get_by_asset_and_date(
        &self,
        asset_id: &str,
        date: Date,
    ) -> Result<Option<AssetPrice>> {
        let Some(key) = stored_key(&self.pool, asset_id, date).await? else {
            return Ok(None);
        };
        let row = sqlx::query_as!(
            AssetPriceRow,
            "SELECT asset_id, date, price, source FROM asset_prices WHERE asset_id = ? AND date = ?",
            asset_id,
            key,
        )
        .fetch_optional(&self.pool)
        .await
        .context("Failed to fetch asset price by date")?;

        row.map(AssetPrice::try_from).transpose()
    }

    async fn delete(&self, asset_id: &str, date: Date) -> Result<()> {
        let mut tx = begin_write(&self.pool)
            .await
            .context("Failed to begin transaction")?;
        self.delete_price(&mut tx, asset_id, date).await?;
        tx.commit()
            .await
            .context("Failed to commit price deletion")?;
        Ok(())
    }

    async fn record_reported_splits(
        &self,
        asset_id: &str,
        from: Date,
        splits: &[DatedSplitFactor],
    ) -> Result<bool> {
        let mut tx = begin_write(&self.pool)
            .await
            .context("Failed to begin reported splits write")?;
        let from_text = iso_text(from);
        let rows = sqlx::query!(
            "SELECT date, new, old FROM reported_splits WHERE asset_id = ? AND date >= ?",
            asset_id,
            from_text
        )
        .fetch_all(&mut *tx)
        .await
        .context("Failed to read reported splits")?;
        let mut held: Vec<(Date, i64, i64)> = Vec::with_capacity(rows.len());
        for row in rows {
            held.push((date_in_row(&row.date)?, row.new, row.old));
        }
        let mut changed = false;
        for (date, ..) in &held {
            if !splits.iter().any(|split| split.date == *date) {
                self.remove_reported_split(&mut tx, asset_id, *date).await?;
                changed = true;
            }
        }
        // One split per date, the last reported winning: a record is written once.
        let mut read: Vec<&DatedSplitFactor> = Vec::new();
        // A split dated before the range is not the range's to keep: a later reading of
        // that range could not remove it.
        for factor in splits.iter().filter(|factor| factor.date >= from) {
            read.retain(|kept| kept.date != factor.date);
            read.push(factor);
        }
        for factor in read {
            let split = ReportedSplit::of_asset(asset_id, factor);
            let unchanged = held.contains(&(split.date, split.new, split.old));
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
        rows.into_iter().map(ReportedSplit::try_from).collect()
    }

    async fn replace_atomic(
        &self,
        asset_id: &str,
        original_date: Date,
        new_price: AssetPrice,
    ) -> Result<()> {
        debug_assert_eq!(
            asset_id, new_price.asset_id,
            "replace_atomic: asset_id parameter must match new_price.asset_id"
        );
        let mut tx = begin_write(&self.pool)
            .await
            .context("Failed to begin transaction")?;

        self.delete_price(&mut tx, asset_id, original_date).await?;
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
