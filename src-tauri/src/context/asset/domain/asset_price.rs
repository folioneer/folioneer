use super::reported_split::{DatedSplitFactor, ReportedSplit};
use crate::context::asset::error::AssetError;
use crate::shared::domain::iso_date::parse_iso_date;
use anyhow::Result;
use async_trait::async_trait;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::result::Result as StdResult;

/// A recorded market price for a financial asset on a specific date.
/// Owned by the `asset` bounded context (MKT spec).
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct AssetPrice {
    /// ID of the asset whose market price this record describes.
    pub asset_id: String,
    /// ISO 8601 calendar date of the price observation (e.g. "2026-04-26").
    #[specta(type = String)]
    pub date: Date,
    /// Market price per unit in the asset's native currency (i64 micro-units, ADR-001).
    pub price: i64,
    /// Provenance of this price record (MKT-100).
    pub source: AssetPriceSource,
}

impl AssetPrice {
    // `with_id()` is not applicable: AssetPrice has no surrogate ID.
    // Its identity is the composite natural key (asset_id, date).

    /// Creates a new AssetPrice after validating price > 0 (MKT-021) and
    /// date is not in the future (MKT-022).
    pub fn new(
        asset_id: String,
        date: Date,
        price: i64,
        source: AssetPriceSource,
    ) -> StdResult<Self, AssetError> {
        if price <= 0 {
            return Err(AssetError::NotPositive);
        }
        // MKT-021 — no larger than the largest amount.
        if price > crate::shared::domain::amount::LARGEST_AMOUNT {
            return Err(AssetError::PriceOutOfRange);
        }
        let today = jiff::ZonedDateTime::now().date();
        if date > today {
            return Err(AssetError::DateInFuture);
        }
        Ok(Self {
            asset_id,
            date,
            price,
            source,
        })
    }

    /// Restores an AssetPrice from storage without validation (B1 — restore factory).
    pub fn restore(asset_id: String, date: Date, price: i64, source: AssetPriceSource) -> Self {
        Self {
            asset_id,
            date,
            price,
            source,
        }
    }
}

/// MKT-022 — a price's date given from outside, read once as it enters: `InvalidDateFormat`
/// unless it is written `YYYY-MM-DD`.
pub fn date_entered(text: &str) -> StdResult<Date, AssetError> {
    parse_iso_date(text).ok_or_else(|| AssetError::InvalidDateFormat {
        date: text.to_string(),
    })
}

/// Provenance qualifier for an AssetPrice record (MKT-100).
#[derive(
    Debug,
    Clone,
    PartialEq,
    Eq,
    serde::Serialize,
    serde::Deserialize,
    specta::Type,
    strum_macros::Display,
    strum_macros::EnumString,
)]
pub enum AssetPriceSource {
    /// User-driven write: manual entry or price-history edit (MKT-101).
    Manual,
    /// Fetched from Yahoo Finance by a fetch task or a price history backfill (MKT-102).
    YahooFinance,
    /// Recorded by an agent the owner allowed (MKT-103, AGT-062).
    Agent,
}

/// A quote returned by a [`PriceProvider`]: the price plus the provider's
/// observation date (MKT-117) — the date the quote is _for_, not the fetch time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Quote {
    /// Market price per unit in the asset's native currency (i64 micros, ADR-001).
    pub price: i64,
    /// Observation date as the provider reported it. `None` when the provider supplies no
    /// date; the dispatcher then falls back to today (MKT-118).
    pub date: Option<Date>,
}

/// A single day's closing price (SPF-030) — always a completed trading day's
/// close, never a live/intraday quote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DatedClose {
    /// The calendar date this close is for.
    pub date: Date,
    /// Closing price per unit in the asset's native currency (i64 micros, ADR-001).
    pub price: i64,
}

/// What a price history backfill recorded over the held period (MKT-194).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct PriceHistoryBackfillOutcome {
    /// Closes recorded on dates that carried no price (MKT-192).
    pub written: u32,
    /// Closes left aside because their date already carried a price.
    pub already_priced: u32,
}

/// External price-data provider trait (MKT-110). A build plugs one in, or none (MKT-210,
/// ADR-020).
/// Returns the latest price as i64 micros (ADR-001) with its observation date (MKT-117).
#[cfg_attr(test, mockall::automock)]
#[async_trait::async_trait]
pub trait PriceProvider: Send + Sync {
    /// Fetches the latest quote for the given provider symbol. The provider takes no
    /// user-supplied credential.
    ///
    /// - `Ok(Some(quote))` — the provider returned a usable price and (optionally) its
    ///   observation date.
    /// - `Ok(None)` — the provider reports "no data" for this symbol (an unknown /
    ///   delisted symbol). Treated as a quiet per-asset skip with a `tracing::debug!`
    ///   line; not a fetch failure.
    /// - `Err(_)` — transient HTTP / parse / IO failure. The dispatcher logs at
    ///   `tracing::warn!` and continues with the next asset (MKT-114).
    async fn fetch_price(&self, symbol: &str) -> anyhow::Result<Option<Quote>>;

    /// Fetches the daily-close series for `symbol` covering `[from, to]`
    /// inclusive, for the scheduled-fetch backfill window
    /// (SPF-030/031) and the price history backfill (MKT-193). Non-trading days
    /// (weekends, holidays) are simply absent from the series (SPF-032) — not an
    /// error. Each close is the price as traded on its date: a provider whose history
    /// is adjusted for later splits multiplies it back before returning it (MKT-193A).
    ///
    /// - `Ok(Some(closes))` — the provider knows the symbol; the series may be
    ///   empty when the window holds no trading day (MKT-196).
    /// - `Ok(None)` — the provider does not know the symbol (MKT-196).
    /// - `Err(_)` — transport or parse failure: a per-asset skip in the scheduled
    ///   fetch (SPF-041), a rejection in the price history backfill (MKT-195).
    ///
    /// Defaulted so existing single-purpose fakes (e.g. integration-test
    /// providers exercising only `fetch_price`) do not need to implement a
    /// method they never call; a real provider overrides it.
    async fn fetch_daily_closes(
        &self,
        symbol: &str,
        from: Date,
        to: Date,
    ) -> anyhow::Result<Option<Vec<DatedClose>>> {
        let _ = (from, to);
        Err(anyhow::anyhow!(
            "daily close series not supported by this provider for symbol: {symbol}"
        ))
    }

    /// Fetches the splits the provider reports for `symbol` from `from`
    /// through today, oldest first (MKT-230).
    ///
    /// - `Ok(splits)` — what the provider reports; empty when it reports none.
    /// - `Err(_)` — transport or parse failure, or a split it reports that is not two
    ///   positive whole numbers: the backfill is rejected (MKT-195), the scheduled run
    ///   skips the asset (SPF-041), as for the closes (MKT-193B).
    ///
    /// Defaulted to no split: a provider that knows none reports none.
    async fn fetch_splits(
        &self,
        symbol: &str,
        from: Date,
    ) -> anyhow::Result<Vec<DatedSplitFactor>> {
        let _ = (symbol, from);
        Ok(Vec::new())
    }
}

/// Interface for AssetPrice persistence (upsert by (asset_id, date), MKT-025).
#[cfg_attr(test, mockall::automock)]
#[async_trait]
pub trait AssetPriceRepository: Send + Sync {
    /// Upserts a price record: inserts or overwrites by (asset_id, date) (MKT-025).
    async fn upsert(&self, price: AssetPrice) -> Result<()>;
    /// Returns the most recently dated price for the given asset, or None (MKT-031).
    async fn get_latest(&self, asset_id: &str) -> Result<Option<AssetPrice>>;
    /// Returns the most recently dated price of every asset that has one (AST-045).
    async fn get_latest_of_each(&self) -> Result<Vec<AssetPrice>>;
    /// Returns all recorded prices for the given asset, ordered by date descending (MKT-072).
    async fn get_all_for_asset(&self, asset_id: &str) -> Result<Vec<AssetPrice>>;
    /// Returns the price record for the given (asset_id, date) pair, or None (MKT-083).
    async fn get_by_asset_and_date(&self, asset_id: &str, date: Date)
        -> Result<Option<AssetPrice>>;
    /// Deletes the price record for the given (asset_id, date) pair; no-op if absent (MKT-090).
    async fn delete(&self, asset_id: &str, date: Date) -> Result<()>;
    /// MKT-230 — makes `splits` the reported splits of `asset_id` dated from `from` on, in
    /// one transaction: an unchanged split writes nothing, a changed one is overwritten, one
    /// no longer reported is removed. Returns whether anything changed.
    async fn record_reported_splits(
        &self,
        asset_id: &str,
        from: Date,
        splits: &[DatedSplitFactor],
    ) -> Result<bool>;
    /// MKT-230 — the reported splits of `asset_id`, oldest first.
    async fn get_reported_splits(&self, asset_id: &str) -> Result<Vec<ReportedSplit>>;
    /// Atomically deletes the record at `original_date` and upserts `new_price` (MKT-084).
    async fn replace_atomic(
        &self,
        asset_id: &str,
        original_date: Date,
        new_price: AssetPrice,
    ) -> Result<()>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::domain::iso_date::day;

    // -------------------------------------------------------------------------
    // MKT-100 / MKT-101 — AssetPriceSource enum + new() fourth param
    // These tests fail until AssetPriceSource is declared and new() / restore()
    // gain the `source` parameter.
    // -------------------------------------------------------------------------

    // MKT-100 — AssetPriceSource::Manual variant exists and is the value stamped
    // by the user-driven write path (MKT-101).
    #[test]
    fn new_accepts_source_manual() {
        let ap = AssetPrice::new(
            "asset-1".to_string(),
            day("2026-01-01"),
            100_000_000,
            AssetPriceSource::Manual,
        )
        .unwrap();
        assert_eq!(ap.source, AssetPriceSource::Manual);
    }

    // MKT-100 — AssetPriceSource::YahooFinance variant exists and round-trips through new().
    #[test]
    fn new_accepts_source_yahoo_finance() {
        let ap = AssetPrice::new(
            "asset-1".to_string(),
            day("2026-01-01"),
            100_000_000,
            AssetPriceSource::YahooFinance,
        )
        .unwrap();
        assert_eq!(ap.source, AssetPriceSource::YahooFinance);
    }

    // MKT-100 — restore() round-trips the source field (B7 restore factory).
    #[test]
    fn restore_roundtrips_source() {
        let ap = AssetPrice::restore(
            "x".to_string(),
            day("2026-01-01"),
            1_000_000,
            AssetPriceSource::YahooFinance,
        );
        assert_eq!(ap.source, AssetPriceSource::YahooFinance);
    }

    // MKT-021 — a price passing the largest amount is refused; one at the limit is recorded.
    #[test]
    fn new_rejects_a_price_past_the_largest_amount() {
        use crate::shared::domain::amount::LARGEST_AMOUNT;
        let price = |price| {
            AssetPrice::new(
                "a".to_string(),
                day("2026-01-01"),
                price,
                AssetPriceSource::Manual,
            )
        };
        let err = price(LARGEST_AMOUNT + 1).unwrap_err();
        assert!(matches!(err, AssetError::PriceOutOfRange), "got: {err:?}");
        assert!(price(LARGEST_AMOUNT).is_ok());
    }

    // MKT-021 — new() rejects price <= 0
    #[test]
    fn new_rejects_non_positive_price() {
        let err = AssetPrice::new(
            "a".to_string(),
            day("2026-01-01"),
            0,
            AssetPriceSource::Manual,
        )
        .unwrap_err();
        assert!(matches!(err, AssetError::NotPositive), "got: {err:?}");
        let err = AssetPrice::new(
            "a".to_string(),
            day("2026-01-01"),
            -1,
            AssetPriceSource::Manual,
        )
        .unwrap_err();
        assert!(matches!(err, AssetError::NotPositive), "got: {err:?}");
    }

    // MKT-022 — a malformed date is refused as it enters, the offending input echoed back
    #[test]
    fn mkt_022_a_malformed_date_is_refused_as_it_enters() {
        let err = date_entered("not-a-date").unwrap_err();
        assert!(
            matches!(&err, AssetError::InvalidDateFormat { date } if date == "not-a-date"),
            "got: {err:?}"
        );
    }

    // MKT-022 — a date written without its zeros would be a second key for that day.
    #[test]
    fn mkt_022_a_date_written_without_its_zeros_is_refused_as_it_enters() {
        let err = date_entered("2026-4-6").unwrap_err();
        assert!(
            matches!(&err, AssetError::InvalidDateFormat { date } if date == "2026-4-6"),
            "got: {err:?}"
        );
    }

    // MKT-022 — new() rejects a date that is in the future
    #[test]
    fn new_rejects_future_date() {
        let err = AssetPrice::new(
            "a".to_string(),
            day("2099-12-31"),
            1_000_000,
            AssetPriceSource::Manual,
        )
        .unwrap_err();
        assert!(matches!(err, AssetError::DateInFuture), "got: {err:?}");
    }

    // MKT-021/022 — new() accepts a valid past price and date
    #[test]
    fn new_accepts_valid_past_price_and_date() {
        let ap = AssetPrice::new(
            "asset-1".to_string(),
            day("2026-01-01"),
            100_000_000,
            AssetPriceSource::Manual,
        )
        .unwrap();
        assert_eq!(ap.asset_id, "asset-1");
        assert_eq!(ap.date, day("2026-01-01"));
        assert_eq!(ap.price, 100_000_000);
    }

    // B1 restore — restore() round-trips fields without validation (negative price + future date accepted)
    #[test]
    fn restore_roundtrips_without_validation() {
        let ap = AssetPrice::restore(
            "x".to_string(),
            day("2099-01-01"),
            -1,
            AssetPriceSource::Manual,
        );
        assert_eq!(ap.asset_id, "x");
        assert_eq!(ap.date, day("2099-01-01"));
        assert_eq!(ap.price, -1);
    }
}

#[cfg(test)]
mod provider_default_tests {
    use super::*;
    use crate::shared::domain::iso_date::day;

    /// A provider of latest prices only.
    struct LatestOnly;

    #[async_trait]
    impl PriceProvider for LatestOnly {
        async fn fetch_price(&self, _symbol: &str) -> anyhow::Result<Option<Quote>> {
            Ok(None)
        }
    }

    // A provider that gives no series of daily closes says so: it never
    // answers "no data", which would read as an asset without history.
    #[tokio::test]
    async fn a_provider_without_daily_closes_fails_instead_of_answering_no_data() {
        let answer = LatestOnly
            .fetch_daily_closes("AAPL", day("2026-01-01"), day("2026-01-31"))
            .await;
        assert!(answer.is_err());
    }
}
