//! The prices of an asset: recorded, corrected, deleted and read, and the splits a provider
//! reported for it.

use super::*;
use crate::context::asset::domain::{date_to_read, price_page, PricePage};
use crate::shared::domain::iso_date::iso_text;
use std::collections::HashSet;

/// The price of an asset at a date, as read (AGT-071).
#[derive(Debug, Clone)]
pub struct PriceRead {
    /// The asset named.
    pub asset: Asset,
    /// The date the price was asked for.
    pub date: Date,
    /// The price on that date or the closest earlier one; `None` when the asset has no
    /// price up to that date.
    pub price: Option<AssetPrice>,
}

/// One page of an asset's prices over a period (AGT-075).
#[derive(Debug, Clone)]
pub struct ListedPrices {
    /// The asset named.
    pub asset: Asset,
    /// The page asked for.
    pub page: PricePage,
}

impl AssetService {
    /// Converts a decimal f64 price to i64 micro-units at the IPC boundary (ADR-001 / MKT-024).
    /// Caller must have already checked `price_f64.is_finite()`.
    fn f64_to_micros(price_f64: f64) -> i64 {
        (price_f64 * 1_000_000.0).round() as i64
    }

    /// Records (or overwrites) a market price for an asset on a given date (MKT-025).
    /// Validates asset exists (MKT-043), is not archived (AST-006), price > 0 (MKT-021),
    /// date not in future (MKT-022). Publishes AssetPriceUpdated on success (MKT-026).
    pub async fn record_asset_price(
        &self,
        asset_id: &str,
        date: &str,
        price_f64: f64,
    ) -> StdResult<(), AssetError> {
        // MKT-043 + AST-006 — reject unknown or archived asset
        ensure_asset_writable_for_price(&*self.asset_repo, asset_id).await?;
        // MKT-024 — convert f64 decimal to i64 micros at the IPC boundary
        if !price_f64.is_finite() {
            return Err(AssetError::NonFinite);
        }
        let price_micros = Self::f64_to_micros(price_f64);
        // MKT-101 — user-driven write stamps source = Manual
        self.write_price(asset_id, date, price_micros, AssetPriceSource::Manual)
            .await
            .map(|_| ())
    }

    /// Records (or overwrites) a price given in micro-units, as the owner's own (MKT-101):
    /// the command line reads its figure as a decimal, never as a float (CLI-029).
    pub async fn record_asset_price_in_micros(
        &self,
        asset_id: &str,
        date: &str,
        price_micros: i64,
    ) -> StdResult<AssetPrice, AssetError> {
        ensure_asset_writable_for_price(&*self.asset_repo, asset_id).await?;
        self.write_price(asset_id, date, price_micros, AssetPriceSource::Manual)
            .await
    }

    /// MKT-103 — records (or overwrites) a price an agent gave, with the source `Agent`:
    /// the latest write wins, as for every price (MKT-025).
    pub async fn record_asset_price_by_agent(
        &self,
        asset_id: &str,
        date: &str,
        price_micros: i64,
    ) -> StdResult<AssetPrice, AssetError> {
        ensure_asset_writable_for_price(&*self.asset_repo, asset_id).await?;
        self.write_price(asset_id, date, price_micros, AssetPriceSource::Agent)
            .await
    }

    /// AGT-072 — the price an agent would record for `asset_id` at `date`, checked as
    /// `record_asset_price_by_agent` checks it, and the price already at that date it would
    /// replace (MKT-103); nothing written.
    pub async fn preview_price_by_agent(
        &self,
        asset_id: &str,
        date: &str,
        price_micros: i64,
    ) -> StdResult<(AssetPrice, Option<AssetPrice>), AssetError> {
        ensure_asset_writable_for_price(&*self.asset_repo, asset_id).await?;
        let price = AssetPrice::new(
            asset_id.to_string(),
            date.to_string(),
            price_micros,
            AssetPriceSource::Agent,
        )?;
        let replaced = self
            .get_asset_prices(asset_id)
            .await?
            .into_iter()
            .find(|stored| stored.date == price.date);
        Ok((price, replaced))
    }

    /// MKT-021, MKT-022, MKT-025 — validates a price through the entity's factory and
    /// upserts it.
    async fn write_price(
        &self,
        asset_id: &str,
        date: &str,
        price_micros: i64,
        source: AssetPriceSource,
    ) -> StdResult<AssetPrice, AssetError> {
        let price = AssetPrice::new(asset_id.to_string(), date.to_string(), price_micros, source)?;
        self.price_repo.upsert(price.clone()).await.map_err(|e| {
            tracing::error!(target: BACKEND, asset_id = %asset_id, date = %date, source = %price.source, err = ?e, "asset price: upsert failure");
            AssetError::DatabaseError
        })?;
        tracing::info!(target: BACKEND, asset_id = %asset_id, date = %date, source = %price.source, "Asset price recorded");
        // MKT-026 — publish bare signal event
        if let Some(bus) = &self.event_bus {
            bus.publish(Event::AssetPriceUpdated);
        }
        Ok(price)
    }

    /// Returns the most recently dated market price for the given asset, or None (MKT-031).
    /// No asset-existence check: MKT-031 is a read-only display fallback; an unknown asset
    /// simply returns None, which is indistinguishable from "no price recorded yet".
    pub async fn get_latest_price(&self, asset_id: &str) -> Result<Option<AssetPrice>> {
        self.price_repo.get_latest(asset_id).await
    }

    /// Returns all recorded market prices for the given asset, sorted date descending (MKT-072).
    /// Rejects with `AssetError::AssetNotFound` if the asset does not exist.
    pub async fn get_asset_prices(&self, asset_id: &str) -> StdResult<Vec<AssetPrice>, AssetError> {
        ensure_asset_exists_for_price(&*self.asset_repo, asset_id).await?;
        self.price_repo
            .get_all_for_asset(asset_id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, asset_id = %asset_id, err = ?e, "get_asset_prices: repository failure");
                AssetError::DatabaseError
            })
    }

    /// MKT-104 — the price the asset has on `date`, or the closest earlier one; `None` when
    /// it has no price up to that date. An archived asset is read like any other.
    pub async fn price_as_of(
        &self,
        asset_id: &str,
        date: &str,
    ) -> StdResult<Option<AssetPrice>, AssetError> {
        Ok(self
            .get_asset_prices(asset_id)
            .await?
            .into_iter()
            .filter(|price| price.date.as_str() <= date)
            .max_by(|a, b| a.date.cmp(&b.date)))
    }

    /// AGT-071 — the price the asset named has on `date`, today when none is given, or the
    /// closest earlier one. A date in the future is refused: no price is of it yet.
    pub async fn price_named(
        &self,
        asset: &str,
        date: Option<Date>,
        today: Date,
    ) -> StdResult<PriceRead, AssetError> {
        let date = date_to_read(date, today)?;
        let asset = self.find_asset_by_name(asset).await?;
        let price = self.price_as_of(&asset.id, &iso_text(date)).await?;
        Ok(PriceRead { asset, date, price })
    }

    /// AGT-075 — the prices of the asset named whose dates `from` and `to` keep, both
    /// included, oldest first: the page asked for, with how many there are in all.
    pub async fn prices_listed(
        &self,
        asset: &str,
        from: Option<Date>,
        to: Option<Date>,
        page: usize,
    ) -> StdResult<ListedPrices, AssetError> {
        let asset = self.find_asset_by_name(asset).await?;
        let prices = self.get_asset_prices(&asset.id).await?;
        Ok(ListedPrices {
            asset,
            page: price_page(prices, from, to, page),
        })
    }

    /// Updates the date and/or price of an existing price record (MKT-083/084).
    /// Same-date: in-place upsert. Different-date: atomic delete-old + upsert-new (MKT-084).
    /// Publishes AssetPriceUpdated on success (MKT-085).
    pub async fn update_asset_price(
        &self,
        asset_id: &str,
        original_date: &str,
        new_date: &str,
        price_f64: f64,
    ) -> StdResult<(), AssetError> {
        // Input validation runs before the DB existence check (fail-fast on bad inputs, MKT-082).
        // MKT-082 — finite check before micro conversion
        if !price_f64.is_finite() {
            return Err(AssetError::NonFinite);
        }
        let price_micros = Self::f64_to_micros(price_f64);
        // MKT-082 — validate via domain factory (NotPositive, DateInFuture, InvalidDateFormat); MKT-101 — user-driven write stamps source = Manual
        let new_price = AssetPrice::new(
            asset_id.to_string(),
            new_date.to_string(),
            price_micros,
            AssetPriceSource::Manual,
        )?;
        // AST-006 — reject mutation on archived asset
        ensure_asset_writable_for_price(&*self.asset_repo, asset_id).await?;
        // MKT-083 — reject if original record absent
        ensure_price_exists_for(&*self.price_repo, asset_id, original_date).await?;
        if original_date == new_date {
            // Same date: in-place upsert is atomic by primary key; replace_atomic not needed.
            self.price_repo.upsert(new_price).await.map_err(|e| {
                tracing::error!(target: BACKEND, asset_id = %asset_id, date = %new_date, err = ?e, "update_asset_price: upsert failure");
                AssetError::DatabaseError
            })?;
        } else {
            self.price_repo
                .replace_atomic(asset_id, original_date, new_price)
                .await
                .map_err(|e| {
                    tracing::error!(target: BACKEND, asset_id = %asset_id, from = %original_date, to = %new_date, err = ?e, "update_asset_price: replace_atomic failure");
                    AssetError::DatabaseError
                })?;
        }
        tracing::info!(target: BACKEND, asset_id = %asset_id, from = %original_date, to = %new_date, "Asset price updated");
        if let Some(bus) = &self.event_bus {
            bus.publish(Event::AssetPriceUpdated);
        }
        Ok(())
    }

    /// Deletes a specific price record by (asset_id, date) (MKT-090).
    /// Returns `AssetError::PriceNotFound` if the record does not exist.
    /// Publishes AssetPriceUpdated on success (MKT-091).
    pub async fn delete_asset_price(
        &self,
        asset_id: &str,
        date: &str,
    ) -> StdResult<(), AssetError> {
        // AST-006 — reject mutation on archived asset
        ensure_asset_writable_for_price(&*self.asset_repo, asset_id).await?;
        ensure_price_exists_for(&*self.price_repo, asset_id, date).await?;
        self.price_repo.delete(asset_id, date).await.map_err(|e| {
            tracing::error!(target: BACKEND, asset_id = %asset_id, date = %date, err = ?e, "delete_asset_price: repository failure");
            AssetError::DatabaseError
        })?;
        tracing::info!(target: BACKEND, asset_id = %asset_id, date = %date, "Asset price deleted");
        if let Some(bus) = &self.event_bus {
            bus.publish(Event::AssetPriceUpdated);
        }
        Ok(())
    }

    /// Publishes AssetPriceUpdated without performing any write.
    /// Called by the record_transaction use case after an atomic DB commit (MKT-057, B8).
    pub fn notify_asset_price_updated(&self) {
        if let Some(bus) = &self.event_bus {
            bus.publish(Event::AssetPriceUpdated);
        }
    }

    /// Upserts a scheduled-fetch daily-close series for `asset_id`: one
    /// per-`(asset, date)` upsert per entry (MKT-025, latest-write-wins per
    /// ADR-012), stamped `source = YahooFinance` (MKT-102, SPF-034). Returns the
    /// count of rows written. `closes` already excludes non-trading days
    /// (SPF-032) — an empty series writes nothing and returns `Ok(0)`. No event
    /// is published — the headless scheduled-fetch path never notifies a
    /// running app (SPF-024).
    pub async fn record_daily_closes(
        &self,
        asset_id: &str,
        closes: Vec<DatedClose>,
    ) -> StdResult<u32, AssetError> {
        let mut written: u32 = 0;
        for close in closes {
            // MKT-021 — a close the factory refuses is skipped, the others kept.
            let record = match AssetPrice::new(
                asset_id.to_string(),
                close.date,
                close.price,
                AssetPriceSource::YahooFinance,
            ) {
                Ok(record) => record,
                Err(refused) => {
                    tracing::warn!(target: BACKEND, asset_id = %asset_id, err = ?refused, "record_daily_closes: a close refused; skipped");
                    continue;
                }
            };
            self.price_repo.upsert(record).await.map_err(|e| {
                tracing::error!(target: BACKEND, asset_id = %asset_id, err = ?e, "record_daily_closes: upsert failure");
                AssetError::DatabaseError
            })?;
            written += 1;
        }
        Ok(written)
    }

    /// Records the closes of a price history backfill on the dates that carry no
    /// price for `asset_id`, leaving every recorded price unchanged whatever its
    /// source (MKT-192), stamped `source = YahooFinance` (MKT-102). Publishes one
    /// `AssetPriceUpdated` when at least one close was written (MKT-194).
    pub async fn record_missing_daily_closes(
        &self,
        asset_id: &str,
        closes: Vec<DatedClose>,
    ) -> StdResult<PriceHistoryBackfillOutcome, AssetError> {
        let recorded = self.price_repo.get_all_for_asset(asset_id).await.map_err(|e| {
            tracing::error!(target: BACKEND, asset_id = %asset_id, err = ?e, "record_missing_daily_closes: price listing failure");
            AssetError::DatabaseError
        })?;
        let mut priced_dates: HashSet<String> =
            recorded.into_iter().map(|price| price.date).collect();
        let mut fill = PriceHistoryBackfillOutcome {
            written: 0,
            already_priced: 0,
        };
        for close in closes {
            if !priced_dates.insert(close.date.clone()) {
                fill.already_priced += 1;
                continue;
            }
            // MKT-021 — a close the factory refuses is skipped, the others kept.
            let record = match AssetPrice::new(
                asset_id.to_string(),
                close.date,
                close.price,
                AssetPriceSource::YahooFinance,
            ) {
                Ok(record) => record,
                Err(refused) => {
                    tracing::warn!(target: BACKEND, asset_id = %asset_id, err = ?refused, "record_missing_daily_closes: a close refused; skipped");
                    continue;
                }
            };
            self.price_repo.upsert(record).await.map_err(|e| {
                tracing::error!(target: BACKEND, asset_id = %asset_id, err = ?e, "record_missing_daily_closes: upsert failure");
                AssetError::DatabaseError
            })?;
            fill.written += 1;
        }
        if let Some(bus) = self.event_bus.as_ref().filter(|_| fill.written > 0) {
            bus.publish(Event::AssetPriceUpdated);
        }
        Ok(fill)
    }

    /// MKT-230 — makes `splits` the reported splits of `asset_id` from `from` on: what the
    /// provider no longer reports in that range is removed, an unchanged split writes
    /// nothing. Publishes one `AssetPriceUpdated` when anything changed.
    pub async fn record_reported_splits(
        &self,
        asset_id: &str,
        from: &str,
        splits: &[DatedSplitFactor],
    ) -> StdResult<(), AssetError> {
        let changed = self
            .price_repo
            .record_reported_splits(asset_id, from, splits)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, asset_id = %asset_id, err = ?e, "record_reported_splits: write failure");
                AssetError::DatabaseError
            })?;
        if let Some(bus) = self.event_bus.as_ref().filter(|_| changed) {
            bus.publish(Event::AssetPriceUpdated);
        }
        Ok(())
    }

    /// MKT-230 — the reported splits of `asset_id`, oldest first.
    pub async fn reported_splits(
        &self,
        asset_id: &str,
    ) -> StdResult<Vec<ReportedSplit>, AssetError> {
        self.price_repo
            .get_reported_splits(asset_id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, asset_id = %asset_id, err = ?e, "reported_splits: read failure");
                AssetError::DatabaseError
            })
    }
}

/// Cross-aggregate asset-existence check used by read-only price reads
/// (`get_asset_prices`). Translates `Ok(None)` into
/// `AssetError::AssetNotFound { id }` and any repository error into
/// `AssetError::DatabaseError` after preserving the diagnostic chain
/// via `tracing::error!`.
async fn ensure_asset_exists_for_price(
    repo: &dyn AssetRepository,
    asset_id: &str,
) -> StdResult<(), AssetError> {
    match repo.get_by_id(asset_id).await {
        Ok(Some(_)) => Ok(()),
        Ok(None) => Err(AssetError::AssetNotFound {
            id: asset_id.to_string(),
        }),
        Err(e) => {
            tracing::error!(target: BACKEND, asset_id = %asset_id, err = ?e, "ensure_asset_exists_for_price: repository failure");
            Err(AssetError::DatabaseError)
        }
    }
}

/// Cross-aggregate writable-asset check used by mutating price commands
/// (`record_asset_price`, `update_asset_price`, `delete_asset_price`). Adds
/// the AST-006 archive guard on top of the existence check: rejects when the
/// asset is archived with `AssetError::Archived`. Read paths
/// keep using `ensure_asset_exists_for_price` since AST-006 only blocks
/// mutations, not reads.
async fn ensure_asset_writable_for_price(
    repo: &dyn AssetRepository,
    asset_id: &str,
) -> StdResult<(), AssetError> {
    match repo.get_by_id(asset_id).await {
        Ok(Some(asset)) => {
            if asset.is_archived {
                Err(AssetError::Archived)
            } else {
                Ok(())
            }
        }
        Ok(None) => Err(AssetError::AssetNotFound {
            id: asset_id.to_string(),
        }),
        Err(e) => {
            tracing::error!(target: BACKEND, asset_id = %asset_id, err = ?e, "ensure_asset_writable_for_price: repository failure");
            Err(AssetError::DatabaseError)
        }
    }
}

/// Price-row existence check used by `update_asset_price` and
/// `delete_asset_price`. Translates `Ok(None)` into
/// `AssetError::PriceNotFound { asset_id, date }` and any
/// repository error into `AssetError::DatabaseError`.
async fn ensure_price_exists_for(
    repo: &dyn AssetPriceRepository,
    asset_id: &str,
    date: &str,
) -> StdResult<(), AssetError> {
    match repo.get_by_asset_and_date(asset_id, date).await {
        Ok(Some(_)) => Ok(()),
        Ok(None) => Err(AssetError::PriceNotFound {
            asset_id: asset_id.to_string(),
            date: date.to_string(),
        }),
        Err(e) => {
            tracing::error!(target: BACKEND, asset_id = %asset_id, date = %date, err = ?e, "ensure_price_exists_for: repository failure");
            Err(AssetError::DatabaseError)
        }
    }
}

#[cfg(test)]
#[path = "prices_tests.rs"]
mod tests;
