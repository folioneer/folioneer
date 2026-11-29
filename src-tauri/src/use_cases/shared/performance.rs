//! Single-account performance series engine (PRF spec, ADR-013): per-period end
//! values, Global Value bridge terms, and Simple Dietz metrics, recomputed on
//! read. Composed by both the `account_performance` and `global_performance` use
//! cases, so neither imports from the other (B18).

use crate::context::account::{
    AccountError, AccountServiceContract, CostBasisMethod, Transaction, TransactionType,
};
use crate::context::asset::AssetServiceContract;
use crate::context::currency::CurrencyService;
use crate::use_cases::shared::valuation::{
    end_value_as_of, holding_close_date_as_of, holding_end_value_as_of,
    holding_performance_for_span, holding_performance_for_span_windowed, load_priced_assets,
    load_rate_map, metric_for_span, metric_for_span_windowed, month_periods,
    opening_balance_flow_value, parse_date, position_held_as_of, position_transactions,
    share_exchange_flow_value, year_periods, MonthPeriod, PerformanceMetric, PricedAsset, RateMap,
    YearPeriod, PERCENT_SCALE,
};
use chrono::{Datelike, Local, NaiveDate};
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
    /// Performance from the start of the calendar year to this period end (PRF-034).
    /// None for year rows (PRF-037) or when the year-start baseline is absent (PRF-034).
    pub year_to_date: Option<PerformanceMetric>,
    /// Performance from inception to this period end, vs net invested (PRF-035).
    pub since_inception: Option<PerformanceMetric>,
    /// Annualized cumulative since-inception return (CAGR) — populated only for
    /// year rows; None for month rows. `pct` is the annualized rate; `gain`
    /// reuses the cumulative since-inception gain. None when the since-inception
    /// percentage is absent or the cumulative is a total loss (root undefined).
    pub annualized_yield: Option<PerformanceMetric>,
}

/// PRF-087 — why the lifetime metrics (since-inception %, annualized yield) cannot be
/// computed: the Simple Dietz denominator over the lifetime span is not positive (PRF-032).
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
    /// percentage is absent (PRF-087); None otherwise.
    pub lifetime_unavailable: Option<LifetimeUnavailable>,
}

/// Computes per-period performance for a single account (PRF-016, PRF-020–035,
/// PRF-040–043), optionally scoped to one asset's position (PRF-080–084).
/// Orchestrates a cross-context read of account transactions and asset price
/// history (B18, ADR-013).
pub(crate) async fn account_performance_series(
    account_service: &dyn AccountServiceContract,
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
    // PRF-080/081 — an asset scope narrows the whole computation to that one
    // asset's transactions; every downstream figure derives from this set.
    let transactions: Vec<Transaction> = match asset_id {
        None => transactions,
        Some(asset_id) => position_transactions(&transactions, asset_id),
    };

    // PRF-043 / PRF-081 — no transactions in scope means no data span and an
    // empty result.
    let earliest_date = match transactions
        .iter()
        .filter_map(|t| parse_date(&t.date))
        .min()
    {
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

    let today = Local::now().date_naive();
    // FXR-042/035 — pre-resolve FX rates for every foreign holding currency at
    // each period-end the synchronous valuation loop will visit.
    let rate_map = load_rate_map(
        currency_service,
        &priced_assets,
        &account.currency,
        &transactions,
        earliest_date,
        today,
    )
    .await?;
    let yearly = build_yearly(
        &transactions,
        &priced_assets,
        &rate_map,
        &account.currency,
        account.cost_basis_method,
        earliest_date,
        today,
        asset_id,
    );
    let monthly = build_monthly(
        &transactions,
        &priced_assets,
        &rate_map,
        &account.currency,
        account.cost_basis_method,
        earliest_date,
        today,
        asset_id,
    );

    let lifetime_unavailable = lifetime_unavailable(yearly.iter().chain(&monthly), &transactions);
    Ok(AccountPerformanceResponse {
        account_name: account.name,
        currency: account.currency,
        yearly,
        monthly,
        lifetime_unavailable,
    })
}

/// PRF-087 — why the lifetime metrics are absent, when a row's since-inception percentage
/// is: the earliest zero-cost opening balance in scope, or no invested capital at all.
pub(crate) fn lifetime_unavailable<'a>(
    rows: impl IntoIterator<Item = &'a PerformancePeriod>,
    transactions: &[Transaction],
) -> Option<LifetimeUnavailable> {
    let suppressed = rows.into_iter().any(|row| {
        row.since_inception
            .as_ref()
            .is_some_and(|metric| metric.pct.is_none())
    });
    if !suppressed {
        return None;
    }
    let zero_cost = transactions
        .iter()
        .filter(|transaction| {
            transaction.transaction_type == TransactionType::OpeningBalance
                && transaction.total_amount == 0
        })
        .min_by(|a, b| {
            a.date
                .cmp(&b.date)
                .then_with(|| a.created_at.cmp(&b.created_at))
        });
    Some(match zero_cost {
        Some(transaction) => LifetimeUnavailable::ZeroCostOpeningBalance {
            account_id: transaction.account_id.clone(),
            asset_id: transaction.asset_id.clone(),
            date: transaction.date.clone(),
        },
        None => LifetimeUnavailable::NoInvestedCapital,
    })
}

/// Builds the yearly series, most-recent first (PRF-012, PRF-040, PRF-041).
#[allow(clippy::too_many_arguments)]
fn build_yearly(
    transactions: &[Transaction],
    priced_assets: &HashMap<String, PricedAsset>,
    rate_map: &RateMap,
    account_currency: &str,
    method: CostBasisMethod,
    earliest_date: NaiveDate,
    today: NaiveDate,
    asset_scope: Option<&str>,
) -> Vec<PerformancePeriod> {
    // PRF-040 — the span opens on the period containing the first transaction.
    // PRF-042 — that earliest row has no preceding period, so its
    // period_over_period is None; its performance is carried by since_inception.
    let periods = year_periods(earliest_date, today);
    let first_year = earliest_date.year();
    let mut rows = Vec::with_capacity(periods.len());
    let mut previous_end_value: i64 = 0;
    for YearPeriod {
        year,
        period_start,
        period_end,
    } in periods
    {
        let end_value = end_value_for_scope(
            transactions,
            priced_assets,
            rate_map,
            account_currency,
            method,
            period_end,
            asset_scope,
        );

        let period_over_period = if year == first_year {
            None
        } else {
            windowed_metric_for_scope(
                transactions,
                priced_assets,
                rate_map,
                account_currency,
                previous_end_value,
                end_value,
                period_start,
                period_end,
                asset_scope,
            )
        };
        // PRF-085 — a closed scoped position freezes its cumulative metrics at
        // the close date, so the Dietz weights stop shifting after the close.
        let cumulative_end = cumulative_metric_end(transactions, period_end, asset_scope);
        let since_inception = Some(since_inception_metric(
            transactions,
            end_value,
            earliest_date,
            cumulative_end,
            asset_scope,
        ));
        // Annualize the cumulative since-inception return over the elapsed years.
        let annualized_yield = since_inception
            .as_ref()
            .and_then(|metric| annualized_yield_metric(metric, earliest_date, cumulative_end));
        let bridge = bridge_for_scope(
            transactions,
            priced_assets,
            rate_map,
            account_currency,
            period_start,
            period_end,
            asset_scope,
        );
        let pnl = residual_pnl(end_value, previous_end_value, &bridge, asset_scope);

        rows.push(PerformancePeriod {
            year,
            month: None,
            end_value,
            previous_value: previous_end_value,
            cash_flow: bridge.cash_flow,
            asset_flow: bridge.asset_flow,
            dividends: bridge.dividends,
            pnl,
            period_over_period,
            // PRF-037 — year_to_date is omitted on year rows.
            year_to_date: None,
            since_inception,
            annualized_yield,
        });
        previous_end_value = end_value;
    }
    rows.reverse();
    rows
}

/// Builds the monthly series over the full span, most-recent first (PRF-040, PRF-041).
#[allow(clippy::too_many_arguments)]
fn build_monthly(
    transactions: &[Transaction],
    priced_assets: &HashMap<String, PricedAsset>,
    rate_map: &RateMap,
    account_currency: &str,
    method: CostBasisMethod,
    earliest_date: NaiveDate,
    today: NaiveDate,
    asset_scope: Option<&str>,
) -> Vec<PerformancePeriod> {
    // PRF-040 — the span opens on the month containing the first transaction.
    // PRF-042 — that earliest row has no preceding period, so its
    // period_over_period is None; its performance is carried by since_inception.
    let periods = month_periods(earliest_date, today);
    let (first_year, first_month) = (earliest_date.year(), earliest_date.month());
    let mut rows = Vec::with_capacity(periods.len());
    let mut previous_end_value: i64 = 0;
    for MonthPeriod {
        year,
        month,
        period_start,
        period_end,
        year_start,
        year_start_baseline,
    } in periods
    {
        let end_value = end_value_for_scope(
            transactions,
            priced_assets,
            rate_map,
            account_currency,
            method,
            period_end,
            asset_scope,
        );

        let is_first_period = year == first_year && month == first_month;
        let period_over_period = if is_first_period {
            None
        } else {
            windowed_metric_for_scope(
                transactions,
                priced_assets,
                rate_map,
                account_currency,
                previous_end_value,
                end_value,
                period_start,
                period_end,
                asset_scope,
            )
        };

        // PRF-085 — a closed scoped position freezes its cumulative metrics at
        // the close date, so the Dietz weights stop shifting after the close.
        let cumulative_end = cumulative_metric_end(transactions, period_end, asset_scope);

        // PRF-034 — year-to-date baseline is the prior 31 December end value.
        let year_start_baseline_value = end_value_for_scope(
            transactions,
            priced_assets,
            rate_map,
            account_currency,
            method,
            year_start_baseline,
            asset_scope,
        );
        let year_to_date = windowed_metric_for_scope(
            transactions,
            priced_assets,
            rate_map,
            account_currency,
            year_start_baseline_value,
            end_value,
            year_start,
            cumulative_end,
            asset_scope,
        );

        let since_inception = Some(since_inception_metric(
            transactions,
            end_value,
            earliest_date,
            cumulative_end,
            asset_scope,
        ));
        let bridge = bridge_for_scope(
            transactions,
            priced_assets,
            rate_map,
            account_currency,
            period_start,
            period_end,
            asset_scope,
        );
        let pnl = residual_pnl(end_value, previous_end_value, &bridge, asset_scope);

        rows.push(PerformancePeriod {
            year,
            month: Some(month as u8),
            end_value,
            previous_value: previous_end_value,
            cash_flow: bridge.cash_flow,
            asset_flow: bridge.asset_flow,
            dividends: bridge.dividends,
            pnl,
            period_over_period,
            year_to_date,
            since_inception,
            // Annualized yield is a year-row concept only.
            annualized_yield: None,
        });
        previous_end_value = end_value;
    }
    rows.reverse();
    rows
}

/// The flow terms of the per-period Global Value bridge (PRF-070–072), in
/// account-currency micros. The remaining term, `pnl`, is the residual the caller
/// derives so the bridge `end_value = previous_value + cash_flow + asset_flow +
/// dividends + pnl` balances exactly (PRF-073/074).
pub(crate) struct PeriodBridge {
    /// Deposits − withdrawals within the period (PRF-070).
    pub(crate) cash_flow: i64,
    /// Opening balances and transfers at their entry-date market value within the period (PRF-071).
    pub(crate) asset_flow: i64,
    /// Dividend income received within the period (PRF-072).
    pub(crate) dividends: i64,
}

/// PRF-070/071/072 — the cash, in-kind-asset and dividend flows occurring within
/// `[period_start, period_end]`. Purchases and sells are cash↔asset swaps and carry
/// no bridge flow — a sell's only lasting Global Value effect (its realized gain)
/// surfaces in the residual `pnl` instead.
fn period_bridge(
    transactions: &[Transaction],
    priced_assets: &HashMap<String, PricedAsset>,
    rate_map: &RateMap,
    account_currency: &str,
    period_start: NaiveDate,
    period_end: NaiveDate,
) -> PeriodBridge {
    let mut cash_flow: i128 = 0;
    let mut asset_flow: i128 = 0;
    let mut dividends: i128 = 0;

    for transaction in transactions {
        let within = matches!(
            parse_date(&transaction.date),
            Some(date) if date >= period_start && date <= period_end
        );
        if !within {
            continue;
        }
        match transaction.transaction_type {
            TransactionType::Deposit => cash_flow += transaction.total_amount as i128,
            TransactionType::Withdrawal => cash_flow -= transaction.total_amount as i128,
            // PRF-086 — an opening balance contributes its entry-date market
            // value (fallback typed cost), keeping the transfer pnl-neutral.
            TransactionType::OpeningBalance => {
                asset_flow += opening_balance_flow_value(
                    transaction,
                    priced_assets,
                    rate_map,
                    account_currency,
                ) as i128;
            }
            // TRF-026/027 — a transfer enters or leaves in kind, valued as an opening balance.
            TransactionType::TransferIn => {
                asset_flow += opening_balance_flow_value(
                    transaction,
                    priced_assets,
                    rate_map,
                    account_currency,
                ) as i128;
            }
            TransactionType::TransferOut => {
                asset_flow -= opening_balance_flow_value(
                    transaction,
                    priced_assets,
                    rate_map,
                    account_currency,
                ) as i128;
            }
            // DIV-023 — a dividend credits cash income from a holding.
            TransactionType::Dividend => dividends += transaction.total_amount as i128,
            // Cash↔asset swaps; net zero to Global Value (a sell's realized gain → residual pnl).
            // PRF-076 — free shares (FSD-070) and interest (INT-023/024) are earned, not
            // brought in: their value lands in the residual pnl.
            // FEE-071 — a management fee is not a flow; its drag surfaces via the reduced
            // position value at period end, not as a flow adjustment.
            // SPL-050 — a split is not a flow.
            // SHX-026 — an exchange moves value between two holdings of the account.
            TransactionType::Purchase
            | TransactionType::Sell
            | TransactionType::Fraction
            | TransactionType::FreeShares
            | TransactionType::Interest
            | TransactionType::ManagementFee
            | TransactionType::Split
            | TransactionType::WriteOff
            | TransactionType::ShareExchangeGiven
            | TransactionType::ShareExchangeReceived
            | TransactionType::ShareExchangeCash => {}
        }
    }

    debug_assert!(
        [cash_flow, asset_flow, dividends]
            .iter()
            .all(|v| *v <= i64::MAX as i128 && *v >= i64::MIN as i128),
        "period_bridge i64 overflow: cash_flow={cash_flow} asset_flow={asset_flow} dividends={dividends}"
    );
    PeriodBridge {
        cash_flow: cash_flow as i64,
        asset_flow: asset_flow as i64,
        dividends: dividends as i64,
    }
}

/// PRF-020 (account scope) / PRF-082 (asset scope) — the value a period row
/// reports as of `period_end`: the account's Global Value, or the scoped asset's
/// position market value.
fn end_value_for_scope(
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
fn windowed_metric_for_scope(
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
                start_value,
                end_value,
                period_start,
                period_end,
            )
        }
    }
}

/// PRF-070–072 (account scope) / PRF-084 (asset scope) — the bridge flow terms
/// for the scope the series describes.
#[allow(clippy::too_many_arguments)]
fn bridge_for_scope(
    transactions: &[Transaction],
    priced_assets: &HashMap<String, PricedAsset>,
    rate_map: &RateMap,
    account_currency: &str,
    period_start: NaiveDate,
    period_end: NaiveDate,
    asset_scope: Option<&str>,
) -> PeriodBridge {
    match asset_scope {
        None => period_bridge(
            transactions,
            priced_assets,
            rate_map,
            account_currency,
            period_start,
            period_end,
        ),
        Some(_) => holding_period_bridge(
            transactions,
            priced_assets,
            rate_map,
            account_currency,
            period_start,
            period_end,
        ),
    }
}

/// PRF-084 — the bridge flow terms for one asset's position within
/// `[period_start, period_end]`. `cash_flow` is the net money the position
/// absorbed or released through trades: Purchase (`+total_amount`), Sell
/// (`−total_amount`). `asset_flow` is the
/// opening balances and transfers at their entry-date market value (PRF-086);
/// free shares and interest are earned, no flow. `dividends` is the asset's
/// dividend income within the period — income that accrues to the account's
/// cash, not to the scoped position value, so `residual_pnl` leaves it outside
/// the scoped bridge identity.
///
/// `transactions` must be pre-filtered to the scoped asset.
fn holding_period_bridge(
    transactions: &[Transaction],
    priced_assets: &HashMap<String, PricedAsset>,
    rate_map: &RateMap,
    account_currency: &str,
    period_start: NaiveDate,
    period_end: NaiveDate,
) -> PeriodBridge {
    let mut cash_flow: i128 = 0;
    let mut asset_flow: i128 = 0;
    let mut dividends: i128 = 0;

    for transaction in transactions {
        let within = matches!(
            parse_date(&transaction.date),
            Some(date) if date >= period_start && date <= period_end
        );
        if !within {
            continue;
        }
        match transaction.transaction_type {
            TransactionType::Purchase => {
                cash_flow += transaction.total_amount as i128;
            }
            // PRF-086 — an opening balance has no cash leg: it is an in-kind
            // contribution at its entry-date market value (fallback typed cost).
            TransactionType::OpeningBalance => {
                asset_flow += opening_balance_flow_value(
                    transaction,
                    priced_assets,
                    rate_map,
                    account_currency,
                ) as i128;
            }
            // TRF-026/027 — a transfer enters or leaves in kind, valued as an opening balance.
            TransactionType::TransferIn => {
                asset_flow += opening_balance_flow_value(
                    transaction,
                    priced_assets,
                    rate_map,
                    account_currency,
                ) as i128;
            }
            TransactionType::TransferOut => {
                asset_flow -= opening_balance_flow_value(
                    transaction,
                    priced_assets,
                    rate_map,
                    account_currency,
                ) as i128;
            }
            TransactionType::Sell | TransactionType::Fraction => {
                cash_flow -= transaction.total_amount as i128
            }
            // SHX-027 — a share exchange's parts are flows of their positions at the value of
            // the shares received (the given side valued by `position_transactions`), and the
            // cash part at the cash credited, as a sale's proceeds.
            TransactionType::ShareExchangeReceived => {
                asset_flow += share_exchange_flow_value(transaction) as i128
            }
            TransactionType::ShareExchangeGiven => asset_flow -= transaction.total_amount as i128,
            TransactionType::ShareExchangeCash => cash_flow -= transaction.total_amount as i128,
            TransactionType::Dividend => dividends += transaction.total_amount as i128,
            // Deposit/Withdrawal move the account's cash, never a position;
            // PRF-084 — free shares and interest are earned, no flow of the
            // position; FEE-071 — a management fee's drag surfaces via the reduced
            // position value at period end, not as a flow. SPL-050 — a split
            // is not a flow.
            TransactionType::Deposit
            | TransactionType::Withdrawal
            | TransactionType::FreeShares
            | TransactionType::Interest
            | TransactionType::ManagementFee
            | TransactionType::Split
            | TransactionType::WriteOff => {}
        }
    }

    debug_assert!(
        [cash_flow, asset_flow, dividends]
            .iter()
            .all(|v| *v <= i64::MAX as i128 && *v >= i64::MIN as i128),
        "holding_period_bridge i64 overflow: cash_flow={cash_flow} asset_flow={asset_flow} dividends={dividends}"
    );
    PeriodBridge {
        cash_flow: cash_flow as i64,
        asset_flow: asset_flow as i64,
        dividends: dividends as i64,
    }
}

/// PRF-073 — pnl as the bridge residual: makes the bridge balance exactly and
/// equals realized gains + price movement by the value decomposition (PRF-074).
/// In asset scope (PRF-084) the dividend income accrues to the account's cash,
/// outside the scoped position value, so it stays out of the residual and the
/// scoped identity is `end_value = previous_value + cash_flow + asset_flow + pnl`.
pub(crate) fn residual_pnl(
    end_value: i64,
    previous_value: i64,
    bridge: &PeriodBridge,
    asset_scope: Option<&str>,
) -> i64 {
    let dividends: i128 = if asset_scope.is_some() {
        0
    } else {
        bridge.dividends as i128
    };
    let pnl: i128 = end_value as i128
        - previous_value as i128
        - bridge.cash_flow as i128
        - bridge.asset_flow as i128
        - dividends;
    debug_assert!(
        pnl <= i64::MAX as i128 && pnl >= i64::MIN as i128,
        "pnl residual i64 overflow"
    );
    pnl as i64
}

/// PRF-085 — the span end for a row's cumulative metrics (since-inception,
/// year-to-date, annualized yield): the close date when the scoped position is
/// closed as of `period_end`, otherwise `period_end` itself. Account scope never
/// freezes (its since-inception flows are deposits/withdrawals, not trades).
fn cumulative_metric_end(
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
fn since_inception_metric(
    transactions: &[Transaction],
    end_value: i64,
    earliest_date: NaiveDate,
    period_end: NaiveDate,
    asset_scope: Option<&str>,
) -> PerformanceMetric {
    lifetime_metric_for_scope(
        transactions,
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
mod lifetime_unavailable_tests {
    use super::*;
    use crate::shared::domain::quantity::from_surface;

    fn row(since_pct: Option<i64>) -> PerformancePeriod {
        PerformancePeriod {
            year: 2026,
            month: None,
            end_value: 0,
            previous_value: 0,
            cash_flow: 0,
            asset_flow: 0,
            dividends: 0,
            pnl: 0,
            period_over_period: None,
            year_to_date: None,
            since_inception: Some(PerformanceMetric {
                gain: 0,
                pct: since_pct,
            }),
            annualized_yield: None,
        }
    }

    fn opening(id: &str, asset: &str, date: &str, total: i64) -> Transaction {
        Transaction::restore(
            id.to_string(),
            "acc-1".to_string(),
            asset.to_string(),
            TransactionType::OpeningBalance,
            date.to_string(),
            from_surface(1_000_000),
            0,
            1_000_000,
            0,
            total,
            None,
            None,
            format!("{date}T00:00:00Z"),
        )
    }

    // PRF-087 — nothing to explain while every since-inception percentage is present.
    #[test]
    fn prf_087_no_cause_when_nothing_is_suppressed() {
        let transactions = [opening("o1", "aapl", "2024-01-05", 0)];
        assert_eq!(
            lifetime_unavailable([&row(Some(1)), &row(Some(2))], &transactions),
            None
        );
    }

    // PRF-087 — the earliest zero-cost opening balance in scope is named.
    #[test]
    fn prf_087_names_the_earliest_zero_cost_opening_balance() {
        let transactions = [
            opening("o2", "msft", "2024-03-01", 0),
            opening("o0", "cw8", "2023-06-01", 500_000_000),
            opening("o1", "aapl", "2024-01-05", 0),
        ];
        assert_eq!(
            lifetime_unavailable([&row(Some(1)), &row(None)], &transactions),
            Some(LifetimeUnavailable::ZeroCostOpeningBalance {
                account_id: "acc-1".to_string(),
                asset_id: "aapl".to_string(),
                date: "2024-01-05".to_string(),
            })
        );
    }

    // PRF-087 — without a zero-cost opening balance, the cause is no invested capital.
    #[test]
    fn prf_087_otherwise_no_invested_capital() {
        let transactions = [opening("o0", "cw8", "2023-06-01", 500_000_000)];
        assert_eq!(
            lifetime_unavailable([&row(None)], &transactions),
            Some(LifetimeUnavailable::NoInvestedCapital)
        );
    }
}

#[cfg(test)]
mod period_bridge_tests {
    use super::*;
    use crate::use_cases::shared::valuation::test_fixtures::{
        a_year_of_transactions, day, euro_rate_on_the_grant_date, priced_assets,
    };

    // PRF-070/071/072 — the terms of a period's bridge, on figures computed by hand:
    // cash 100 − 20; in kind the opening balance 3 × 10; dividends 6. The interest and
    // the free shares are earned, no flow: their value lands in the P&L. The first and
    // the last day of the period count, the days around it do not.
    #[test]
    fn the_bridge_of_a_period_sums_what_the_owner_brought_and_the_dividends() {
        let bridge = period_bridge(
            &a_year_of_transactions(),
            &priced_assets(),
            &euro_rate_on_the_grant_date(),
            "USD",
            day("2024-01-01"),
            day("2024-12-31"),
        );
        assert_eq!(bridge.cash_flow, 80_000_000);
        assert_eq!(bridge.asset_flow, 30_000_000);
        assert_eq!(bridge.dividends, 6_000_000);
    }

    // SHX-026 / PRF-070 — a share exchange moves nothing in or out of the account; SHX-027 /
    // PRF-084 — it is a flow of its positions at the value of the shares received, its cash
    // part the given position's proceeds.
    #[test]
    fn a_share_exchange_is_no_flow_of_the_account_and_flows_of_its_positions() {
        use crate::use_cases::shared::valuation::position_transactions;
        use crate::use_cases::shared::valuation::test_fixtures::an_exchange_worth_800;
        let parts = an_exchange_worth_800();
        let bridge = |transactions: &[Transaction], scoped: bool| {
            let span = (day("2024-01-01"), day("2024-12-31"));
            if scoped {
                holding_period_bridge(
                    transactions,
                    &HashMap::new(),
                    &RateMap::new(),
                    "EUR",
                    span.0,
                    span.1,
                )
            } else {
                period_bridge(
                    transactions,
                    &HashMap::new(),
                    &RateMap::new(),
                    "EUR",
                    span.0,
                    span.1,
                )
            }
        };
        let account = bridge(&parts, false);
        assert_eq!((account.cash_flow, account.asset_flow), (0, 0));
        let old = bridge(&position_transactions(&parts, "old"), true);
        assert_eq!(
            (old.cash_flow, old.asset_flow),
            (-100_000_000, -800_000_000)
        );
        let new = bridge(&position_transactions(&parts, "new"), true);
        assert_eq!((new.cash_flow, new.asset_flow), (0, 800_000_000));
    }

    // FRA-022 — a Fraction counts as a sale: no flow of the account, and its cash a flow out
    // of its position.
    #[test]
    fn a_fraction_counts_as_a_sale_in_the_bridges() {
        let fraction = Transaction::new(
            "acc".to_string(),
            "stock".to_string(),
            TransactionType::Fraction,
            "2024-06-01".to_string(),
            500_000,
            60_000_000,
            1_000_000,
            0,
            30_000_000,
            None,
            None,
        )
        .expect("a fraction");
        let span = (day("2024-01-01"), day("2024-12-31"));
        let none = (&HashMap::new(), &RateMap::new());
        let account = period_bridge(
            std::slice::from_ref(&fraction),
            none.0,
            none.1,
            "EUR",
            span.0,
            span.1,
        );
        assert_eq!((account.cash_flow, account.asset_flow), (0, 0));
        let position = holding_period_bridge(&[fraction], none.0, none.1, "EUR", span.0, span.1);
        assert_eq!((position.cash_flow, position.asset_flow), (-30_000_000, 0));
    }

    // PRF-084 / PRF-076 — a position's free shares and interest are earned, no flow
    // of it: the dollar stock's in-kind flow is its opening balance 3 × 10 alone, and
    // the euro stock, free shares only, has none.
    #[test]
    fn a_positions_credits_are_no_flow_of_its_bridge() {
        let position = |asset_id: &str| -> Vec<Transaction> {
            a_year_of_transactions()
                .into_iter()
                .filter(|transaction| transaction.asset_id == asset_id)
                .collect()
        };
        let dollar_stock = holding_period_bridge(
            &position("stock-usd"),
            &priced_assets(),
            &euro_rate_on_the_grant_date(),
            "USD",
            day("2024-01-01"),
            day("2024-12-31"),
        );
        assert_eq!(
            (dollar_stock.cash_flow, dollar_stock.asset_flow),
            (0, 30_000_000)
        );
        let bridge = holding_period_bridge(
            &position("stock-eur"),
            &priced_assets(),
            &euro_rate_on_the_grant_date(),
            "USD",
            day("2024-01-01"),
            day("2024-12-31"),
        );
        assert_eq!((bridge.cash_flow, bridge.asset_flow), (0, 0));
    }
}
