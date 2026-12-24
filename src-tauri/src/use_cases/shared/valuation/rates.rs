//! The rates a period's valuation needs, resolved before its synchronous loop (FXR-042).

use std::collections::{BTreeSet, HashMap};
use std::result::Result as StdResult;

use chrono::NaiveDate;

use super::{month_periods, parse_date, year_periods, PricedAsset};
use crate::context::account::{AccountError, Transaction, TransactionType};
use crate::context::asset::AssetClass;
use crate::context::currency::CurrencyService;
use crate::core::logger::BACKEND;
use crate::shared::domain::iso_date::iso_text;

/// FX conversion rates pre-resolved per `(asset_currency, valuation_date)` in
/// account-currency micros (FXR-035/042). Only foreign pairs with a usable rate
/// on or before the date appear; a missing entry means "no usable rate" → the
/// holding contributes 0 (FXR-034). Pre-resolved up front because the per-period
/// valuation runs in a synchronous loop.
pub(crate) type RateMap = HashMap<(String, NaiveDate), i64>;

/// Pre-resolves FX rates for each foreign holding currency at every period-end
/// the synchronous valuation loop will visit (FXR-035/042). Identity pairs are
/// excluded — same-currency holdings need no conversion.
pub(crate) async fn load_rate_map(
    currency_service: &CurrencyService,
    priced_assets: &HashMap<String, PricedAsset>,
    account_currency: &str,
    transactions: &[Transaction],
    earliest_date: NaiveDate,
    today: NaiveDate,
) -> StdResult<RateMap, AccountError> {
    let mut dates = period_end_dates(earliest_date, today);
    // PRF-086 — opening balances and transfers are valued at their own
    // transaction date, so those dates need a pre-resolved rate too.
    dates.extend(market_valued_flow_dates(transactions));
    let dates: Vec<NaiveDate> = dates.into_iter().collect();
    load_rate_map_for_dates(currency_service, priced_assets, account_currency, &dates).await
}

/// PRF-086 — the transaction dates of the flows valued at their own-date market
/// price: opening balances and transfers (the dates `opening_balance_flow_value`
/// resolves). Free shares and interest are earned, no flow (PRF-076).
pub(crate) fn market_valued_flow_dates(transactions: &[Transaction]) -> BTreeSet<NaiveDate> {
    transactions
        .iter()
        .filter(|t| {
            matches!(
                t.transaction_type,
                TransactionType::OpeningBalance
                    | TransactionType::TransferIn
                    | TransactionType::TransferOut
            )
        })
        .filter_map(|t| parse_date(&iso_text(t.date)))
        .collect()
}

/// Pre-resolves FX rates for each foreign holding currency at the caller-supplied
/// dates only (FXR-035/042). Identity pairs are excluded — same-currency holdings
/// need no conversion. Shared with `account_summary` (B24 service-level reuse).
pub(crate) async fn load_rate_map_for_dates(
    currency_service: &CurrencyService,
    priced_assets: &HashMap<String, PricedAsset>,
    account_currency: &str,
    dates: &[NaiveDate],
) -> StdResult<RateMap, AccountError> {
    let mut foreign_currencies: Vec<String> = priced_assets
        .values()
        .filter(|p| p.class != AssetClass::Cash && p.currency != account_currency)
        .map(|p| p.currency.clone())
        .collect();
    foreign_currencies.sort();
    foreign_currencies.dedup();

    let mut rate_map: RateMap = HashMap::new();
    if foreign_currencies.is_empty() {
        return Ok(rate_map);
    }

    for date in dates {
        let as_of = date.format("%Y-%m-%d").to_string();
        for currency in &foreign_currencies {
            if let Some(rate) = currency_service
                .resolve_rate_micros(currency, account_currency, &as_of)
                .await
                .map_err(|e| {
                    tracing::error!(target: BACKEND, currency = %currency, as_of = %as_of, err = ?e, "load_rate_map_for_dates: resolve_rate_micros failed");
                    AccountError::DatabaseError
                })?
            {
                rate_map.insert((currency.clone(), *date), rate);
            }
        }
    }
    Ok(rate_map)
}

/// Enumerates every period-end date the valuation loop visits, collected from the
/// same `year_periods` / `month_periods` the `build_*` methods iterate (including
/// the prior-year-end YTD baseline) so FX rates can be pre-resolved for the
/// synchronous valuation (FXR-035/042) without drifting from the series.
pub(super) fn period_end_dates(earliest_date: NaiveDate, today: NaiveDate) -> BTreeSet<NaiveDate> {
    // A set deduplicates the prior-year-end baselines (one per month in a year)
    // and any overlap between the yearly and monthly series.
    let mut dates = BTreeSet::new();
    for period in year_periods(earliest_date, today) {
        dates.insert(period.period_end);
    }
    for period in month_periods(earliest_date, today) {
        dates.insert(period.period_end);
        dates.insert(period.year_start_baseline);
    }
    dates
}
