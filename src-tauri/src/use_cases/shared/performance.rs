//! Single-account performance series engine (PRF spec, ADR-013): per-period end
//! values, Global Value bridge terms, and Simple Dietz metrics, recomputed on
//! read. Composed by both the `account_performance` and `global_performance` use
//! cases, so neither imports from the other (B18).

use crate::context::account::{
    AccountError, AccountService, CostBasisMethod, Transaction, TransactionType,
};
use crate::context::asset::AssetServiceContract;
use crate::context::currency::CurrencyService;
use crate::shared::domain::iso_date::{from_chrono, iso_text, to_chrono};
use crate::use_cases::shared::performance_periods::{build_monthly, build_yearly, keep_rows_until};
use crate::use_cases::shared::usable_rate::UsableRates;
use crate::use_cases::shared::valuation::{
    end_value_as_of, holding_close_date_as_of, holding_end_value_as_of,
    holding_performance_for_span, holding_performance_for_span_windowed, load_priced_assets,
    load_rate_map, metric_for_span, metric_for_span_windowed, month_periods, position_held_as_of,
    position_transactions, year_periods, PerformanceMetric, PricedAsset, RateMap, PERCENT_SCALE,
};
use chrono::NaiveDate;
use serde::Serialize;
use specta::Type;
use std::collections::HashMap;
use std::result::Result as StdResult;

/// Average days per calendar year (leap-year aware) used to convert an elapsed
/// span into fractional years for the annualized-yield calculation.
const DAYS_PER_YEAR: f64 = 365.25;

/// One calendar period row (PRF-020, PRF-040). In an asset-scoped read
/// (PRF-080) every value describes the scoped position instead of the whole
/// account: `end_value` per PRF-082, the metrics per PRF-083, the bridge terms
/// per PRF-084 (where `dividends` sits outside the bridge identity).
#[derive(Debug, Serialize, Clone, Type)]
pub struct PerformancePeriod {
    /// Calendar year of this row.
    pub year: i32,
    /// Some(1..=12) for month rows; None for year rows (PRF-011).
    pub month: Option<u8>,
    /// Global Value at period end in account-currency micros (PRF-020).
    /// Bridge identity: `end_value = previous_value + cash_flow + asset_flow + dividends + pnl` (PRF-074).
    pub end_value: i64,
    /// Global Value at the previous period end — the bridge baseline (PRF-074). 0 for the first period.
    pub previous_value: i64,
    /// Net external cash flow within the period: deposits − withdrawals, account-currency micros (PRF-070).
    pub cash_flow: i64,
    /// In-kind asset contributions within the period: opening balances and transfers at their entry-date market value (PRF-071).
    pub asset_flow: i64,
    /// Dividend income received within the period, account-currency micros (PRF-072).
    pub dividends: i64,
    /// Investment P&L vs the previous period (realized gains, price movement, free shares and interest); the bridge residual (PRF-073).
    pub pnl: i64,
    /// Performance vs the preceding period of the same granularity (PRF-033).
    /// None when no preceding period exists (PRF-042).
    pub period_over_period: Option<PerformanceMetric>,
    /// Performance from the start of the calendar year, or from the first transaction in the
    /// first year, to this period end (PRF-034).
    /// None for year rows (PRF-037) or when the year-start baseline is absent (PRF-034).
    pub year_to_date: Option<PerformanceMetric>,
    /// Performance from inception to this period end, vs net invested (PRF-035).
    pub since_inception: Option<PerformanceMetric>,
    /// Whether the since-inception percentage is absent for the cause `lifetime_unavailable`
    /// names (PRF-088). False when it is present, and on the first day, which has no
    /// percentage yet, unless an opening balance at a total cost of 0 that day explains it
    /// (PRF-089).
    pub since_inception_explained: bool,
    /// Annualized cumulative since-inception return (CAGR) — populated only for
    /// year rows; None for month rows. `pct` is the annualized rate; `gain`
    /// reuses the cumulative since-inception gain. None when the since-inception
    /// percentage is absent or the cumulative is a total loss (root undefined).
    pub annualized_yield: Option<PerformanceMetric>,
}

/// PRF-087 — why the lifetime metrics (since-inception %, annualized yield) cannot be
/// computed: the Simple Dietz denominator over the lifetime span, or one position's average
/// invested, is not positive (PRF-032, PRF-083A).
#[derive(Debug, Serialize, Clone, Type, PartialEq, Eq)]
#[serde(tag = "reason")]
pub enum LifetimeUnavailable {
    /// An opening balance was recorded with a total cost of 0, so it declares no starting
    /// capital; the earliest one in scope is named.
    ZeroCostOpeningBalance {
        /// Account the opening balance belongs to.
        account_id: String,
        /// Asset of the opening balance.
        asset_id: String,
        /// Its date (`YYYY-MM-DD`).
        date: String,
    },
    /// More was taken out than was ever put in: no invested capital to measure against.
    NoInvestedCapital,
}

/// Top-level response for `get_account_performance` — recomputed on read
/// (ADR-013). Also returned by `get_global_performance`, whose cross-account
/// aggregation reports in the reference currency with an empty `account_name`
/// the frontend resolves to a display label (GPF-011).
#[derive(Debug, Serialize, Clone, Type)]
pub struct AccountPerformanceResponse {
    /// Display name of the account; empty for a cross-account aggregation (GPF-011).
    pub account_name: String,
    /// ISO 4217 currency code every figure is reported in.
    pub currency: String,
    /// One row per year, most-recent first (PRF-041). month is None for each row.
    pub yearly: Vec<PerformancePeriod>,
    /// One row per month over the full span, most-recent first (PRF-013, PRF-015).
    pub monthly: Vec<PerformancePeriod>,
    /// Why the lifetime metrics cannot be computed, when a row's since-inception
    /// percentage is absent for a cause (PRF-087, PRF-089); None otherwise.
    pub lifetime_unavailable: Option<LifetimeUnavailable>,
}

/// Computes per-period performance for a single account (PRF-016, PRF-020–035,
/// PRF-040–043, PRF-040A), optionally scoped to one asset's position (PRF-080–084).
/// Orchestrates a cross-context read of account transactions and asset price
/// history (B18, ADR-013).
pub(crate) async fn account_performance_series(
    account_service: &AccountService,
    asset_service: &dyn AssetServiceContract,
    currency_service: &CurrencyService,
    account_id: &str,
    asset_id: Option<&str>,
) -> StdResult<AccountPerformanceResponse, AccountError> {
    let account = account_service
        .get_by_id(account_id)
        .await?
        .ok_or_else(|| AccountError::AccountNotFound {
            account_id: account_id.to_string(),
        })?;

    let transactions = account_service
        .get_all_transactions_for_account(account_id)
        .await?;
    // PRF-040A / PRF-081 — an archived account's rows end with its own latest transaction,
    // whatever the asset read.
    let ends_on = account
        .archived
        .then(|| transactions.iter().map(|t| to_chrono(t.date)).max())
        .flatten();
    // PRF-080/081 — an asset scope narrows the whole computation to that one
    // asset's transactions; every downstream figure derives from this set.
    let transactions: Vec<Transaction> = match asset_id {
        None => transactions,
        Some(asset_id) => position_transactions(&transactions, asset_id),
    };

    // PRF-043 / PRF-081 — no transactions in scope means no data span and an
    // empty result.
    let earliest_date = match transactions.iter().map(|t| to_chrono(t.date)).min() {
        Some(date) => date,
        None => {
            return Ok(AccountPerformanceResponse {
                account_name: account.name,
                currency: account.currency,
                yearly: Vec::new(),
                monthly: Vec::new(),
                lifetime_unavailable: None,
            })
        }
    };

    let priced_assets = load_priced_assets(asset_service, &transactions).await?;

    let today = crate::core::today();
    // FXR-042/035 — pre-resolve FX rates for every foreign holding currency at
    // each period-end the synchronous valuation loop will visit.
    let rate_map = load_rate_map(
        &UsableRates::new(account_service, asset_service, currency_service),
        &account,
        &priced_assets,
        &transactions,
        earliest_date,
        today,
    )
    .await?;
    let mut yearly = build_yearly(
        &transactions,
        &priced_assets,
        &rate_map,
        &account.currency,
        account.cost_basis_method,
        earliest_date,
        today,
        asset_id,
    );
    let mut monthly = build_monthly(
        &transactions,
        &priced_assets,
        &rate_map,
        &account.currency,
        account.cost_basis_method,
        earliest_date,
        today,
        asset_id,
    );

    if let Some(ends_on) = ends_on {
        for rows in [&mut yearly, &mut monthly] {
            keep_rows_until(rows, ends_on);
        }
    }

    let lifetime_unavailable = explain_lifetime(
        [&mut yearly, &mut monthly],
        &transactions,
        earliest_date,
        today,
    );
    Ok(AccountPerformanceResponse {
        account_name: account.name,
        currency: account.currency,
        yearly,
        monthly,
        lifetime_unavailable,
    })
}

/// PRF-087 / PRF-089 — why the lifetime metrics are absent, when a row's since-inception
/// percentage is: the earliest zero-cost opening balance in scope, or no invested capital at
/// all. Each row the cause explains is marked. A row that ends on `earliest_date`, the first
/// transaction's day, has no day to weigh: only a zero-cost opening balance of that day
/// explains it.
pub(crate) fn explain_lifetime(
    [yearly, monthly]: [&mut [PerformancePeriod]; 2],
    transactions: &[Transaction],
    earliest_date: NaiveDate,
    today: NaiveDate,
) -> Option<LifetimeUnavailable> {
    let zero_cost = transactions
        .iter()
        .filter(|transaction| {
            transaction.transaction_type == TransactionType::OpeningBalance
                && transaction.total_amount == 0
        })
        .min_by(|a, b| a.replay_order(b));
    let first_day_explained =
        zero_cost.is_some_and(|transaction| transaction.date == from_chrono(earliest_date));
    let year_ends_that_day = year_periods(earliest_date, today)
        .first()
        .is_some_and(|period| period.period_end == earliest_date);
    let month_ends_that_day = month_periods(earliest_date, today)
        .first()
        .is_some_and(|period| period.period_end == earliest_date);

    let mut explained = false;
    for (rows, first_ends_that_day) in
        [(yearly, year_ends_that_day), (monthly, month_ends_that_day)]
    {
        // The rows are most-recent first (PRF-041): the last one holds the first transaction.
        let first = rows.len().saturating_sub(1);
        for (index, row) in rows.iter_mut().enumerate() {
            let absent = row
                .since_inception
                .as_ref()
                .is_some_and(|metric| metric.pct.is_none());
            let first_day = index == first && first_ends_that_day;
            row.since_inception_explained = absent && (!first_day || first_day_explained);
            explained |= row.since_inception_explained;
        }
    }
    explained.then(|| match zero_cost {
        Some(transaction) => LifetimeUnavailable::ZeroCostOpeningBalance {
            account_id: transaction.account_id.clone(),
            asset_id: transaction.asset_id.clone(),
            date: iso_text(transaction.date),
        },
        None => LifetimeUnavailable::NoInvestedCapital,
    })
}

/// PRF-020 (account scope) / PRF-082 (asset scope) — the value a period row
/// reports as of `period_end`: the account's Global Value, or the scoped asset's
/// position market value.
pub(super) fn end_value_for_scope(
    transactions: &[Transaction],
    priced_assets: &HashMap<String, PricedAsset>,
    rate_map: &RateMap,
    account_currency: &str,
    method: CostBasisMethod,
    period_end: NaiveDate,
    asset_scope: Option<&str>,
) -> i64 {
    match asset_scope {
        None => end_value_as_of(
            transactions,
            priced_assets,
            rate_map,
            account_currency,
            method,
            period_end,
        ),
        Some(asset_id) => holding_end_value_as_of(
            transactions,
            asset_id,
            priced_assets,
            rate_map,
            account_currency,
            method,
            period_end,
        ),
    }
}

/// PRF-031/032 (account scope) / PRF-083 (asset scope) — the calendar-window
/// span metric with the flow set matching the scope: Deposit/Withdrawal/
/// OpeningBalance for the account, the asset's own Purchase/Sell/OpeningBalance
/// (dividends added to gain) for a scoped position. Windowed metrics value an
/// opening balance at its entry-date market value (PRF-086). A scoped window the
/// position was not held at the start of has no figure, as account details give
/// none (ACD-057): its baseline is the end of the day before `period_start`.
#[allow(clippy::too_many_arguments)]
pub(super) fn windowed_metric_for_scope(
    transactions: &[Transaction],
    priced_assets: &HashMap<String, PricedAsset>,
    rate_map: &RateMap,
    account_currency: &str,
    start_value: i64,
    end_value: i64,
    period_start: NaiveDate,
    period_end: NaiveDate,
    asset_scope: Option<&str>,
) -> Option<PerformanceMetric> {
    match asset_scope {
        None => Some(metric_for_span_windowed(
            transactions,
            priced_assets,
            rate_map,
            account_currency,
            start_value,
            end_value,
            period_start,
            period_end,
        )),
        Some(asset_id) => {
            let baseline = period_start.pred_opt()?;
            if !position_held_as_of(transactions, asset_id, baseline) {
                return None;
            }
            let asset_transactions: Vec<&Transaction> = transactions.iter().collect();
            Some(holding_performance_for_span_windowed(
                &asset_transactions,
                priced_assets,
                rate_map,
                account_currency,
                start_value,
                end_value,
                period_start,
                period_end,
            ))
        }
    }
}

/// PRF-035 — the lifetime span metric with the flow set matching the scope.
/// Unlike the windowed variant (PRF-086), an opening balance keeps its typed
/// cost here, so the pre-account gain stays in since-inception performance.
fn lifetime_metric_for_scope(
    transactions: &[Transaction],
    priced_assets: &HashMap<String, PricedAsset>,
    start_value: i64,
    end_value: i64,
    period_start: NaiveDate,
    period_end: NaiveDate,
    asset_scope: Option<&str>,
) -> PerformanceMetric {
    match asset_scope {
        None => metric_for_span(
            transactions,
            start_value,
            end_value,
            period_start,
            period_end,
        ),
        Some(_) => {
            let asset_transactions: Vec<&Transaction> = transactions.iter().collect();
            holding_performance_for_span(
                &asset_transactions,
                priced_assets,
                start_value,
                end_value,
                period_start,
                period_end,
            )
        }
    }
}

/// PRF-085 — the span end for a row's cumulative metrics (since-inception,
/// year-to-date, annualized yield): the close date when the scoped position is
/// closed as of `period_end`, otherwise `period_end` itself. Account scope never
/// freezes (its since-inception flows are deposits/withdrawals, not trades).
pub(super) fn cumulative_metric_end(
    transactions: &[Transaction],
    period_end: NaiveDate,
    asset_scope: Option<&str>,
) -> NaiveDate {
    match asset_scope {
        None => period_end,
        Some(_) => holding_close_date_as_of(transactions, period_end).unwrap_or(period_end),
    }
}

/// PRF-035 — since-inception metric: start value is 0 and the flow is the total
/// net invested over the lifetime span `[inception_start, period_end]`.
pub(super) fn since_inception_metric(
    transactions: &[Transaction],
    priced_assets: &HashMap<String, PricedAsset>,
    end_value: i64,
    earliest_date: NaiveDate,
    period_end: NaiveDate,
    asset_scope: Option<&str>,
) -> PerformanceMetric {
    lifetime_metric_for_scope(
        transactions,
        priced_assets,
        0,
        end_value,
        earliest_date,
        period_end,
        asset_scope,
    )
}

/// Annualized cumulative since-inception return (CAGR) for a year row. Annualizes
/// the cash-flow-adjusted cumulative return carried by `since_inception` over the
/// elapsed years from inception (`earliest_date`) to `period_end`. The headline
/// `pct` is the annualized rate; `gain` reuses the cumulative since-inception gain.
///
/// `f64` is used because this is a derived percentage, not a money value (money
/// stays integer micro-units elsewhere).
///
/// Returns None when the since-inception percentage is absent (PRF-032 denominator
/// 0) or when the cumulative is a total loss (`1 + cumulative <= 0`, root undefined).
/// A sub-1-year first period is not annualized — extrapolating a fraction of a year
/// would overstate the return — so the cumulative is reported as-is.
pub(crate) fn annualized_yield_metric(
    since_inception: &PerformanceMetric,
    earliest_date: NaiveDate,
    period_end: NaiveDate,
) -> Option<PerformanceMetric> {
    // Cumulative since-inception return as a fraction (micro-percent → ratio).
    let cumulative = since_inception.pct? as f64 / PERCENT_SCALE as f64;
    let base = 1.0 + cumulative;
    if base <= 0.0 {
        return None;
    }
    let years = (period_end - earliest_date).num_days() as f64 / DAYS_PER_YEAR;
    let cagr = if years >= 1.0 {
        base.powf(1.0 / years) - 1.0
    } else {
        cumulative
    };
    Some(PerformanceMetric {
        gain: since_inception.gain,
        pct: Some((cagr * PERCENT_SCALE as f64).round() as i64),
    })
}

#[cfg(test)]
#[path = "performance_lifetime_tests.rs"]
mod lifetime_unavailable_tests;
