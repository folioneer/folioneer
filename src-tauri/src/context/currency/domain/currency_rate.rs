use crate::context::currency::error::CurrencyError;
use crate::shared::domain::iso_date::{parse_iso_date, to_chrono};
use anyhow::Result;
use async_trait::async_trait;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::result::Result as StdResult;

use super::currency_pair::validate_iso4217;

/// A dated rate observation for a directed currency pair (FXR entity).
/// Unique by `(from_currency, to_currency, date)`.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct CurrencyRate {
    /// ISO 4217 source currency.
    pub from_currency: String,
    /// ISO 4217 target currency.
    pub to_currency: String,
    /// The date of this observation, answered `YYYY-MM-DD`.
    #[specta(type = String)]
    pub date: Date,
    /// Units of `to_currency` per one unit of `from_currency`, as i64 micros (ADR-001, FXR-010).
    pub rate: i64,
    /// Provenance of this rate (FXR-100).
    pub source: CurrencyRateSource,
}

impl CurrencyRate {
    /// Creates a new CurrencyRate after full validation (FXR-021/022/023):
    /// - `rate_micros > 0`
    /// - `date` is not in the future
    /// - `from_currency` and `to_currency` are recognised ISO 4217 codes
    /// - `from_currency != to_currency`
    pub fn new(
        from_currency: String,
        to_currency: String,
        date: Date,
        rate_micros: i64,
        source: CurrencyRateSource,
    ) -> StdResult<Self, CurrencyError> {
        if rate_micros <= 0 {
            return Err(CurrencyError::NotPositive);
        }
        // FXR-021 — no larger than the largest amount.
        if rate_micros > crate::shared::domain::amount::LARGEST_AMOUNT {
            return Err(CurrencyError::RateOutOfRange);
        }
        let today = chrono::Local::now().date_naive();
        if to_chrono(date) > today {
            return Err(CurrencyError::DateInFuture);
        }
        validate_iso4217(&from_currency)?;
        validate_iso4217(&to_currency)?;
        if from_currency == to_currency {
            return Err(CurrencyError::IdentityPair);
        }
        Ok(Self {
            from_currency,
            to_currency,
            date,
            rate: rate_micros,
            source,
        })
    }

    /// Restores a CurrencyRate from storage without validation.
    pub fn from_storage(
        from_currency: String,
        to_currency: String,
        date: Date,
        rate_micros: i64,
        source: CurrencyRateSource,
    ) -> Self {
        Self {
            from_currency,
            to_currency,
            date,
            rate: rate_micros,
            source,
        }
    }
}

/// FXR-022 — a rate's date given from outside, read once as it enters: `InvalidDateFormat`
/// unless it is written `YYYY-MM-DD`.
pub fn date_entered(text: &str) -> StdResult<Date, CurrencyError> {
    parse_iso_date(text).ok_or_else(|| CurrencyError::InvalidDateFormat {
        date: text.to_string(),
    })
}

/// FXR-035 — the latest of a pair's `rates`, given the latest first (FXR-050), recorded on or
/// before `date`.
pub(crate) fn latest_on_or_before(rates: &[CurrencyRate], date: Date) -> Option<i64> {
    let at = rates.partition_point(|one| one.date > date);
    rates.get(at).map(|one| one.rate)
}

/// Provenance qualifier for a CurrencyRate record (FXR-100).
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
pub enum CurrencyRateSource {
    /// User-driven write: manual entry or edit (FXR-101).
    Manual,
    /// Auto-fetched from the Frankfurter provider (FXR-102).
    Frankfurter,
    /// Auto-fetched from the ECB XML feed fallback (FXR-102).
    Ecb,
    /// Recorded by an AI agent the owner allowed (FXR-103, AGT-104).
    Agent,
}

/// Interface for CurrencyRate persistence.
#[cfg_attr(test, mockall::automock)]
#[async_trait]
pub trait CurrencyRateRepository: Send + Sync {
    /// Upserts a rate: inserts or overwrites by `(from_currency, to_currency, date)`,
    /// latest-write-wins regardless of source (FXR-025, ADR-012).
    async fn upsert_rate(&self, rate: CurrencyRate) -> Result<CurrencyRate>;

    /// Deletes the rate for the given `(from_currency, to_currency, date)`.
    /// Returns `Ok(())` regardless of whether the row existed (no-op when absent).
    async fn delete_rate(&self, from_currency: &str, to_currency: &str, date: Date) -> Result<()>;

    /// Replaces the rate the pair holds on `original_date` by `rate`, in one write: the
    /// original day's row goes, and `rate` is written as `upsert_rate` writes it.
    async fn replace_rate(&self, original_date: Date, rate: CurrencyRate) -> Result<()>;

    /// Returns all rates for the given pair, ordered by `date` descending (FXR-050).
    async fn list_rates_for_pair(
        &self,
        from_currency: &str,
        to_currency: &str,
    ) -> Result<Vec<CurrencyRate>>;

    /// Returns the rate for the exact `(from_currency, to_currency, date)` key,
    /// or `None` when it does not exist.
    async fn get_by_key(
        &self,
        from_currency: &str,
        to_currency: &str,
        date: Date,
    ) -> Result<Option<CurrencyRate>>;

    /// Returns the most-recent rate for the pair whose date is on or before
    /// `as_of`, or `None` when the pair has no such rate (FXR-035). Used by the
    /// valuation lift to value a foreign holding as of a given date.
    async fn latest_rate_on_or_before(
        &self,
        from_currency: &str,
        to_currency: &str,
        as_of: Date,
    ) -> Result<Option<CurrencyRate>>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::domain::iso_date::day;

    // FXR-021 — new() rejects rate == 0
    #[test]
    fn new_rejects_zero_rate() {
        let err = CurrencyRate::new(
            "USD".to_string(),
            "EUR".to_string(),
            day("2026-01-01"),
            0,
            CurrencyRateSource::Manual,
        )
        .unwrap_err();
        assert!(matches!(err, CurrencyError::NotPositive), "got: {err:?}");
    }

    // FXR-021 — a rate past the largest amount is refused; one at it is kept.
    #[test]
    fn new_rejects_a_rate_past_the_largest_amount() {
        use crate::shared::domain::amount::LARGEST_AMOUNT;
        let rate = |rate| {
            CurrencyRate::new(
                "USD".to_string(),
                "EUR".to_string(),
                day("2026-01-01"),
                rate,
                CurrencyRateSource::Manual,
            )
        };
        let err = rate(LARGEST_AMOUNT + 1).unwrap_err();
        assert!(matches!(err, CurrencyError::RateOutOfRange), "got: {err:?}");
        assert!(rate(LARGEST_AMOUNT).is_ok());
    }

    // FXR-021 — new() rejects negative rate
    #[test]
    fn new_rejects_negative_rate() {
        let err = CurrencyRate::new(
            "USD".to_string(),
            "EUR".to_string(),
            day("2026-01-01"),
            -1,
            CurrencyRateSource::Manual,
        )
        .unwrap_err();
        assert!(matches!(err, CurrencyError::NotPositive), "got: {err:?}");
    }

    // FXR-022 — a malformed date is refused as it enters, one written without its zeros included
    #[test]
    fn fxr_022_a_malformed_date_is_refused_as_it_enters() {
        for malformed in ["not-a-date", "2026-4-6"] {
            let err = date_entered(malformed).unwrap_err();
            assert!(
                matches!(&err, CurrencyError::InvalidDateFormat { date } if date == malformed),
                "got: {err:?}"
            );
        }
    }

    // FXR-022 — new() rejects a future date
    #[test]
    fn new_rejects_future_date() {
        let err = CurrencyRate::new(
            "USD".to_string(),
            "EUR".to_string(),
            day("2099-12-31"),
            920_000,
            CurrencyRateSource::Manual,
        )
        .unwrap_err();
        assert!(matches!(err, CurrencyError::DateInFuture), "got: {err:?}");
    }

    // FXR-023 — new() rejects an unknown from_currency
    #[test]
    fn new_rejects_unknown_from_currency() {
        let err = CurrencyRate::new(
            "XX".to_string(),
            "EUR".to_string(),
            day("2026-01-01"),
            920_000,
            CurrencyRateSource::Manual,
        )
        .unwrap_err();
        assert!(
            matches!(&err, CurrencyError::InvalidCurrency { currency } if currency == "XX"),
            "got: {err:?}"
        );
    }

    // FXR-023 — new() rejects an unknown to_currency
    #[test]
    fn new_rejects_unknown_to_currency() {
        let err = CurrencyRate::new(
            "USD".to_string(),
            "ZZ".to_string(),
            day("2026-01-01"),
            920_000,
            CurrencyRateSource::Manual,
        )
        .unwrap_err();
        assert!(
            matches!(&err, CurrencyError::InvalidCurrency { currency } if currency == "ZZ"),
            "got: {err:?}"
        );
    }

    // FXR-011/023 — new() rejects an identity pair
    #[test]
    fn new_rejects_identity_pair() {
        let err = CurrencyRate::new(
            "EUR".to_string(),
            "EUR".to_string(),
            day("2026-01-01"),
            920_000,
            CurrencyRateSource::Manual,
        )
        .unwrap_err();
        assert!(matches!(err, CurrencyError::IdentityPair), "got: {err:?}");
    }

    // FXR-021/022/023 — new() accepts a fully valid rate
    #[test]
    fn new_accepts_valid_rate() {
        let rate = CurrencyRate::new(
            "USD".to_string(),
            "EUR".to_string(),
            day("2026-01-01"),
            920_000,
            CurrencyRateSource::Manual,
        )
        .unwrap();
        assert_eq!(rate.from_currency, "USD");
        assert_eq!(rate.to_currency, "EUR");
        assert_eq!(rate.date, day("2026-01-01"));
        assert_eq!(rate.rate, 920_000);
        assert_eq!(rate.source, CurrencyRateSource::Manual);
    }

    // from_storage round-trips without validation (future date + identity pair accepted)
    #[test]
    fn from_storage_roundtrips_without_validation() {
        let rate = CurrencyRate::from_storage(
            "XX".to_string(),
            "XX".to_string(),
            day("2099-01-01"),
            -1,
            CurrencyRateSource::Ecb,
        );
        assert_eq!(rate.from_currency, "XX");
        assert_eq!(rate.to_currency, "XX");
        assert_eq!(rate.date, day("2099-01-01"));
        assert_eq!(rate.rate, -1);
        assert_eq!(rate.source, CurrencyRateSource::Ecb);
    }

    // FXR-100 — CurrencyRateSource::Frankfurter variant exists
    #[test]
    fn source_frankfurter_variant_exists() {
        let rate = CurrencyRate::new(
            "USD".to_string(),
            "EUR".to_string(),
            day("2026-01-01"),
            920_000,
            CurrencyRateSource::Frankfurter,
        )
        .unwrap();
        assert_eq!(rate.source, CurrencyRateSource::Frankfurter);
    }

    // FXR-100 — CurrencyRateSource::Ecb variant exists
    #[test]
    fn source_ecb_variant_exists() {
        let rate = CurrencyRate::new(
            "USD".to_string(),
            "EUR".to_string(),
            day("2026-01-01"),
            920_000,
            CurrencyRateSource::Ecb,
        )
        .unwrap();
        assert_eq!(rate.source, CurrencyRateSource::Ecb);
    }

    // FXR-035 — the date's own rate, else the last before it; none before the first.
    #[test]
    fn fxr_035_the_latest_rate_on_or_before_a_date() {
        let rate = |date: &str, rate| {
            let source = CurrencyRateSource::Manual;
            CurrencyRate::from_storage("USD".into(), "EUR".into(), day(date), rate, source)
        };
        let rates = [rate("2024-07-01", 900_000), rate("2024-01-02", 800_000)];
        let on = |date: &str| latest_on_or_before(&rates, day(date));
        assert_eq!(on("2024-07-01"), Some(900_000));
        assert_eq!(on("2024-06-30"), Some(800_000));
        assert_eq!(on("2024-01-01"), None);
    }
}
