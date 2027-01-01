//! GPF-012–041 — the cross-account performance aggregation in the reference currency: the
//! computation the global performance and the profiles overview (PFL-055) share (B18).

use crate::context::account::{
    Account, AccountError, AccountService, CostBasisMethod, Transaction, TransactionType,
};
use crate::context::asset::AssetServiceContract;
use crate::context::currency::CurrencyService;
use crate::core::logger::BACKEND;
use crate::use_cases::shared::performance::{
    annualized_yield_metric, explain_lifetime, AccountPerformanceResponse, PerformancePeriod,
};
use crate::use_cases::shared::performance_bridge::{residual_pnl, PeriodBridge};
use crate::use_cases::shared::usable_rate::UsableRates;
use crate::use_cases::shared::valuation::{
    at_rate, convert_at_rate, end_value_as_of, external_cash_flows, external_cash_flows_windowed,
    held_at_cost, holding_close_date_as_of, holding_end_value_as_of, load_priced_assets,
    load_rate_map_for_dates, market_valued_flow_dates, metric_for_span_over_flows, month_of,
    month_periods, names_in_order, opening_balance_flow_value, position_flows,
    position_flows_windowed, position_held_as_of, position_transactions, share_exchange_flow_value,
    year_of, year_periods, DatedFlow, MonthPeriod, PerformanceMetric, PricedAsset, RateMap,
    YearPeriod,
};
use jiff::civil::Date;
use std::collections::{BTreeSet, HashMap};
use std::result::Result as StdResult;
use std::sync::Arc;

/// One account's figures in the reference currency (GPF-020 to GPF-040).
mod converted_account;
/// The aggregated percentages (GPF-031).
mod metrics;
/// The dates the accounts' rates to the reference currency are read on (GPF-030).
mod reference_rates;
use converted_account::ConvertedAccount;
use metrics::*;
pub(crate) use reference_rates::reference_rate_dates;

/// Identity conversion rate in micros for reference-currency accounts.
const IDENTITY_RATE_MICROS: i64 = 1_000_000;

/// GPF-012–041 — aggregates the performance of a set of accounts over the account, asset and
/// currency services; held by each use case that needs it.
pub(crate) struct PerformanceAggregator {
    account_service: Arc<AccountService>,
    asset_service: Arc<dyn AssetServiceContract>,
    currency_service: Arc<CurrencyService>,
}

impl PerformanceAggregator {
    /// The aggregator over the three services.
    pub(crate) fn new(
        account_service: Arc<AccountService>,
        asset_service: Arc<dyn AssetServiceContract>,
        currency_service: Arc<CurrencyService>,
    ) -> Self {
        Self {
            account_service,
            asset_service,
            currency_service,
        }
    }

    /// GPF-012–041 — the cross-account aggregation: every included account's
    /// own-currency figures are computed with the single-account machinery and
    /// converted to the reference currency before summation.
    pub(crate) async fn aggregate_across_accounts(
        &self,
        accounts: Vec<Account>,
        asset_scope: Option<&str>,
    ) -> StdResult<AccountPerformanceResponse, AccountError> {
        let today = crate::core::today();
        let reference = self.currency_service.reference_currency().await.map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "aggregate_across_accounts: reference currency not read");
            AccountError::DatabaseError
        })?;

        // GPF-012 — an account participates only with at least one dated
        // in-scope transaction.
        let mut included: Vec<(Account, Vec<Transaction>)> = Vec::new();
        for account in accounts {
            let transactions = self
                .account_service
                .get_all_transactions_for_account(&account.id)
                .await?;
            let transactions: Vec<Transaction> = match asset_scope {
                None => transactions,
                Some(asset_id) => position_transactions(&transactions, asset_id),
            };
            if !transactions.is_empty() {
                included.push((account, transactions));
            }
        }

        // GPF-015 — an empty portfolio (no included account) has no data span.
        let earliest_date = included
            .iter()
            .flat_map(|(_, transactions)| transactions.iter().map(|transaction| transaction.date))
            .min();
        let Some(earliest_date) = earliest_date else {
            return Ok(empty_response(&reference));
        };

        // Every date the aggregation values: yearly and monthly period ends, and the
        // monthly periods' prior-year-end YTD baselines (FXR-035/042 pre-resolution set).
        let mut valued_dates: BTreeSet<Date> = BTreeSet::new();
        for period in year_periods(earliest_date, today) {
            valued_dates.insert(period.period_end);
        }
        for period in month_periods(earliest_date, today) {
            valued_dates.insert(period.period_end);
            valued_dates.insert(period.year_start_baseline);
        }
        let valued_dates: Vec<Date> = valued_dates.into_iter().collect();

        let rates = UsableRates::new(
            &self.account_service,
            self.asset_service.as_ref(),
            &self.currency_service,
        );
        let mut converted_accounts = Vec::with_capacity(included.len());
        for (account, transactions) in included {
            converted_accounts.push(
                self.prepare_account(
                    &rates,
                    account,
                    transactions,
                    &valued_dates,
                    asset_scope,
                    &reference,
                )
                .await?,
            );
        }

        let flows = aggregated_flows(&converted_accounts);

        let position =
            asset_scope.map(|asset_id| ScopedPosition::new(asset_id, &converted_accounts));

        let mut yearly = build_yearly_aggregated(
            &converted_accounts,
            &flows,
            position.as_ref(),
            asset_scope,
            earliest_date,
            today,
        );
        let mut monthly = build_monthly_aggregated(
            &converted_accounts,
            &flows,
            position.as_ref(),
            asset_scope,
            earliest_date,
            today,
        );

        // PRF-087 — the cause, across every included account's transactions in scope.
        let all_transactions: Vec<Transaction> = converted_accounts
            .iter()
            .flat_map(|account| account.transactions.iter().cloned())
            .collect();
        let lifetime_unavailable = explain_lifetime(
            [&mut yearly, &mut monthly],
            &all_transactions,
            earliest_date,
            today,
        );
        Ok(AccountPerformanceResponse {
            account_name: String::new(),
            currency: reference,
            yearly,
            monthly,
            lifetime_unavailable,
        })
    }

    /// Preloads one included account's valuation inputs and converts its dated
    /// flows to the reference currency (GPF-020/030): the asset price
    /// histories, the asset-currency → account-currency rate map for the valued
    /// dates, the account-currency → reference-currency rates for the valued
    /// dates and the flow-relevant transaction dates, and the converted Simple
    /// Dietz flows.
    async fn prepare_account(
        &self,
        rates: &UsableRates<'_>,
        account: Account,
        transactions: Vec<Transaction>,
        valued_dates: &[Date],
        asset_scope: Option<&str>,
        reference: &str,
    ) -> StdResult<ConvertedAccount, AccountError> {
        let priced_assets = load_priced_assets(self.asset_service.as_ref(), &transactions).await?;
        // PRF-086 — opening balances and transfers are valued at their entry date,
        // so those dates join the valued-date set for this account's own rate map.
        let mut asset_rate_dates: BTreeSet<Date> = valued_dates.iter().copied().collect();
        asset_rate_dates.extend(market_valued_flow_dates(&transactions));
        let asset_rate_dates: Vec<Date> = asset_rate_dates.into_iter().collect();
        let rate_map =
            load_rate_map_for_dates(rates, &account, &priced_assets, &asset_rate_dates).await?;

        let mut reference_rate_by_date: HashMap<Date, i64> = HashMap::new();
        if account.currency != reference {
            let mut dates: BTreeSet<Date> = valued_dates.iter().copied().collect();
            dates.extend(reference_rate_dates(&transactions, asset_scope));
            for date in dates {
                if let Some(rate) = self
                    .currency_service
                    .resolve_rate_micros(&account.currency, reference, date)
                    .await
                    .map_err(|e| {
                        tracing::error!(target: BACKEND, currency = %account.currency, as_of = %date, err = ?e, "prepare_account: resolve_rate_micros failed");
                        AccountError::DatabaseError
                    })?
                {
                    reference_rate_by_date.insert(date, rate);
                }
            }
        }

        let mut converted_account = ConvertedAccount {
            cost_basis_method: account.cost_basis_method,
            currency: account.currency,
            reference_currency: reference.to_string(),
            transactions,
            priced_assets,
            rate_map,
            reference_rate_by_date,
            trade_flows: Vec::new(),
            windowed_trade_flows: Vec::new(),
            dividend_flows: Vec::new(),
        };

        // GPF-030 — each flow converts at the rate of its own transaction date;
        // a flow with no usable rate contributes 0 (dropped). The lifetime set
        // keeps opening balances at typed cost (PRF-035); the windowed set
        // values them at their entry-date market price (PRF-086).
        // TRF-028 — what a transfer takes out of one account reaches another: no flow of the
        // portfolio, so neither side enters its flows, whatever the two currencies.
        let portfolio_transactions: Vec<Transaction> = converted_account
            .transactions
            .iter()
            .filter(|t| {
                !matches!(
                    t.transaction_type,
                    TransactionType::TransferIn | TransactionType::TransferOut
                )
            })
            .cloned()
            .collect();
        let (raw_trades, raw_windowed_trades, raw_dividends) = match asset_scope {
            None => (
                external_cash_flows(&portfolio_transactions),
                external_cash_flows_windowed(
                    &portfolio_transactions,
                    &converted_account.priced_assets,
                    &converted_account.rate_map,
                    &converted_account.currency,
                ),
                Vec::new(),
            ),
            Some(_) => {
                let asset_transactions: Vec<&Transaction> = portfolio_transactions.iter().collect();
                let flows = position_flows(&asset_transactions);
                let windowed = position_flows_windowed(
                    &asset_transactions,
                    &converted_account.priced_assets,
                    &converted_account.rate_map,
                    &converted_account.currency,
                );
                (flows.trades, windowed.trades, flows.dividends)
            }
        };
        converted_account.trade_flows = converted_account.convert_flows(raw_trades);
        converted_account.windowed_trade_flows =
            converted_account.convert_flows(raw_windowed_trades);
        converted_account.dividend_flows = converted_account.convert_flows(raw_dividends);
        Ok(converted_account)
    }
}

/// GPF-015 — the PRF-043-shaped empty result of an aggregation with no data span.
fn empty_response(reference: &str) -> AccountPerformanceResponse {
    AccountPerformanceResponse {
        account_name: String::new(),
        currency: reference.to_string(),
        yearly: Vec::new(),
        monthly: Vec::new(),
        lifetime_unavailable: None,
    }
}

/// GPF-020 — Σ over included accounts of the converted end value at `period_end`.
fn summed_end_value(
    accounts: &[ConvertedAccount],
    asset_scope: Option<&str>,
    period_end: Date,
) -> i64 {
    let total: i128 = accounts
        .iter()
        .map(|account| account.end_value_reference(asset_scope, period_end) as i128)
        .sum();
    debug_assert!(
        total <= i64::MAX as i128 && total >= i64::MIN as i128,
        "summed_end_value i64 overflow: {total}"
    );
    total as i64
}

/// PRF-028 — the assets the portfolio's end value at `period_end` counts at their cost, an
/// asset held in several accounts once.
fn named_at_cost(
    accounts: &[ConvertedAccount],
    asset_scope: Option<&str>,
    period_end: Date,
) -> Vec<String> {
    names_in_order(
        accounts
            .iter()
            .flat_map(|account| account.held_at_cost(asset_scope, period_end))
            .collect(),
    )
}

/// GPF-040 — Σ over included accounts of the converted bridge terms.
fn summed_bridge(
    accounts: &[ConvertedAccount],
    asset_scope: Option<&str>,
    period_start: Date,
    period_end: Date,
) -> PeriodBridge {
    let mut cash_flow: i128 = 0;
    let mut asset_flow: i128 = 0;
    let mut dividends: i128 = 0;
    for account in accounts {
        let bridge = account.bridge_reference(asset_scope, period_start, period_end);
        cash_flow += bridge.cash_flow as i128;
        asset_flow += bridge.asset_flow as i128;
        dividends += bridge.dividends as i128;
    }
    debug_assert!(
        [cash_flow, asset_flow, dividends]
            .iter()
            .all(|v| *v <= i64::MAX as i128 && *v >= i64::MIN as i128),
        "summed_bridge i64 overflow: cash_flow={cash_flow} asset_flow={asset_flow} dividends={dividends}"
    );
    PeriodBridge {
        cash_flow: cash_flow as i64,
        asset_flow: asset_flow as i64,
        dividends: dividends as i64,
    }
}

/// Builds the aggregated yearly series, most-recent first (PRF-012/040/041
/// applied to the global span, GPF-013).
fn build_yearly_aggregated(
    accounts: &[ConvertedAccount],
    flows: &AggregatedFlows,
    position: Option<&ScopedPosition>,
    asset_scope: Option<&str>,
    earliest_date: Date,
    today: Date,
) -> Vec<PerformancePeriod> {
    let periods = year_periods(earliest_date, today);
    let first_year = year_of(earliest_date);
    let mut rows = Vec::with_capacity(periods.len());
    let mut previous_end_value: i64 = 0;
    for YearPeriod {
        year,
        period_start,
        period_end,
    } in periods
    {
        let end_value = summed_end_value(accounts, asset_scope, period_end);

        let period_over_period = if year == first_year {
            None
        } else {
            windowed_aggregated_metric(
                &flows.windowed_trades,
                &flows.dividends,
                position,
                previous_end_value,
                end_value,
                period_start,
                period_end,
            )
        };
        // PRF-085 — a scoped position closed across every included account
        // freezes its cumulative metrics at the aggregation-wide close date.
        let cumulative_end =
            position.map_or(period_end, |position| position.cumulative_end(period_end));
        let since_inception = Some(aggregated_metric(
            &flows.trades,
            &flows.dividends,
            position,
            0,
            end_value,
            earliest_date,
            cumulative_end,
        ));
        let annualized_yield = since_inception
            .as_ref()
            .and_then(|metric| annualized_yield_metric(metric, earliest_date, cumulative_end));
        let bridge = summed_bridge(accounts, asset_scope, period_start, period_end);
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
            // PRF-088 — said once every row is known.
            since_inception_explained: false,
            at_cost: named_at_cost(accounts, asset_scope, period_end),
            annualized_yield,
        });
        previous_end_value = end_value;
    }
    rows.reverse();
    rows
}

/// Builds the aggregated monthly series over the full span, most-recent first
/// (PRF-040/041 applied to the global span, GPF-013/014).
fn build_monthly_aggregated(
    accounts: &[ConvertedAccount],
    flows: &AggregatedFlows,
    position: Option<&ScopedPosition>,
    asset_scope: Option<&str>,
    earliest_date: Date,
    today: Date,
) -> Vec<PerformancePeriod> {
    let periods = month_periods(earliest_date, today);
    let (first_year, first_month) = (year_of(earliest_date), month_of(earliest_date));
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
        let end_value = summed_end_value(accounts, asset_scope, period_end);

        let is_first_period = year == first_year && month == first_month;
        let period_over_period = if is_first_period {
            None
        } else {
            windowed_aggregated_metric(
                &flows.windowed_trades,
                &flows.dividends,
                position,
                previous_end_value,
                end_value,
                period_start,
                period_end,
            )
        };

        // PRF-085 — a scoped position closed across every included account
        // freezes its cumulative metrics at the aggregation-wide close date.
        let cumulative_end =
            position.map_or(period_end, |position| position.cumulative_end(period_end));
        // PRF-034 — year-to-date baseline is the prior 31 December end value.
        let year_start_baseline_value =
            summed_end_value(accounts, asset_scope, year_start_baseline);
        let year_to_date = windowed_aggregated_metric(
            &flows.windowed_trades,
            &flows.dividends,
            position,
            year_start_baseline_value,
            end_value,
            year_start,
            cumulative_end,
        );

        let since_inception = Some(aggregated_metric(
            &flows.trades,
            &flows.dividends,
            position,
            0,
            end_value,
            earliest_date,
            cumulative_end,
        ));
        let bridge = summed_bridge(accounts, asset_scope, period_start, period_end);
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
            // PRF-088 — said once every row is known.
            since_inception_explained: false,
            at_cost: named_at_cost(accounts, asset_scope, period_end),
            // Annualized yield is a year-row concept only.
            annualized_yield: None,
        });
        previous_end_value = end_value;
    }
    rows.reverse();
    rows
}

#[cfg(test)]
#[path = "global_performance_bridge_reference_tests.rs"]
mod bridge_reference_tests;
