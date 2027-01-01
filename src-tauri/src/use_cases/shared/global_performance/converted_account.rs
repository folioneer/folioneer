//! One included account as the aggregation reads it: its figures converted to the reference
//! currency (GPF-020 to GPF-040).

use super::*;
use std::collections::BTreeMap;

/// One included account with its preloaded valuation inputs and its dated flows
/// pre-converted to the reference currency (GPF-020/030).
pub(super) struct ConvertedAccount {
    pub(super) currency: String,
    /// The account's cost basis method: what values a holding with no recorded price
    /// (PRF-022A).
    pub(super) cost_basis_method: CostBasisMethod,
    /// The currency the portfolio is reported in (GPF-011).
    pub(super) reference_currency: String,
    pub(super) transactions: Vec<Transaction>,
    pub(super) priced_assets: HashMap<String, PricedAsset>,
    pub(super) rate_map: RateMap,
    pub(super) reference_rate_by_date: HashMap<Date, i64>,
    /// Lifetime Simple Dietz flows in reference-currency micros: the
    /// account-level external flows (PRF-030), or the position trade flows in
    /// asset scope (PRF-083), converted per GPF-030. Opening balances carry
    /// their typed cost (PRF-035).
    pub(super) trade_flows: Vec<DatedFlow>,
    /// The windowed variant of `trade_flows` (PRF-086): opening balances at
    /// their entry-date market value.
    pub(super) windowed_trade_flows: Vec<DatedFlow>,
    /// The scoped asset's dividend income in reference-currency micros (asset
    /// scope only; empty otherwise).
    pub(super) dividend_flows: Vec<DatedFlow>,
}

impl ConvertedAccount {
    /// The account-currency → reference-currency rate as of `date`: identity
    /// for reference-currency accounts, the carry-forward resolution otherwise;
    /// `None` when no usable rate exists (FXR-034).
    fn reference_rate(&self, date: Date) -> Option<i64> {
        if self.currency == self.reference_currency {
            Some(IDENTITY_RATE_MICROS)
        } else {
            self.reference_rate_by_date.get(&date).copied()
        }
    }

    /// GPF-020 — the account's own-currency end value at `period_end` (Global
    /// Value, or the scoped position value) converted at the period-end rate;
    /// 0 when no usable rate exists.
    pub(super) fn end_value_reference(&self, asset_scope: Option<&str>, period_end: Date) -> i64 {
        let own_currency_value = match asset_scope {
            None => end_value_as_of(
                &self.transactions,
                &self.priced_assets,
                &self.rate_map,
                &self.currency,
                self.cost_basis_method,
                period_end,
            ),
            Some(asset_id) => holding_end_value_as_of(
                &self.transactions,
                asset_id,
                &self.priced_assets,
                &self.rate_map,
                &self.currency,
                self.cost_basis_method,
                period_end,
            ),
        };
        match self.reference_rate(period_end) {
            Some(rate) => convert_at_rate(own_currency_value, rate),
            None => 0,
        }
    }

    /// PRF-028 — the assets that value counts at their cost; none when the account counts for 0.
    pub(super) fn held_at_cost(
        &self,
        asset_scope: Option<&str>,
        period_end: Date,
    ) -> BTreeMap<String, String> {
        if self.reference_rate(period_end).is_none() {
            return BTreeMap::new();
        }
        held_at_cost(
            &self.transactions,
            &self.priced_assets,
            asset_scope,
            period_end,
        )
    }

    /// GPF-040 — this account's bridge terms within `[period_start, period_end]`
    /// in reference-currency micros, mirroring the PRF-070–072 account bridge or
    /// the PRF-084 position bridge: every flow term converts at the rate of its
    /// own date — cash and dividend flows at their transaction date, an opening
    /// balance at its entry-date market value (PRF-086). Free shares and interest
    /// are earned, no flow (PRF-076). A term with no usable rate contributes 0.
    #[expect(clippy::too_many_lines, reason = "not cut yet")]
    pub(super) fn bridge_reference(
        &self,
        asset_scope: Option<&str>,
        period_start: Date,
        period_end: Date,
    ) -> PeriodBridge {
        let mut cash_flow: i128 = 0;
        let mut asset_flow: i128 = 0;
        let mut dividends: i128 = 0;

        for transaction in &self.transactions {
            let date = transaction.date;
            if date < period_start || date > period_end {
                continue;
            }
            let transaction_date_rate = self.reference_rate(date);
            match asset_scope {
                None => match transaction.transaction_type {
                    TransactionType::Deposit => {
                        cash_flow +=
                            convert_or_zero(transaction.total_amount, transaction_date_rate);
                    }
                    TransactionType::Withdrawal => {
                        cash_flow -=
                            convert_or_zero(transaction.total_amount, transaction_date_rate);
                    }
                    // PRF-086 — entry-date market value (fallback typed cost),
                    // converted at the entry-date rate.
                    TransactionType::OpeningBalance => {
                        asset_flow += convert_or_zero(
                            opening_balance_flow_value(
                                transaction,
                                &self.priced_assets,
                                &self.rate_map,
                                &self.currency,
                            ),
                            transaction_date_rate,
                        );
                    }
                    TransactionType::Dividend => {
                        dividends +=
                            convert_or_zero(transaction.total_amount, transaction_date_rate);
                    }
                    // PRF-076 — free shares and interest are earned, no flow.
                    // SPL-050 — a split is not a flow.
                    TransactionType::Purchase
                    | TransactionType::Sell | TransactionType::Fraction
                    | TransactionType::FreeShares
                    | TransactionType::Interest
                    | TransactionType::ManagementFee
                    | TransactionType::AccountFee
                    | TransactionType::Split
                    | TransactionType::WriteOff
                    // TRF-028 — what leaves one account reaches the other.
                    | TransactionType::TransferIn
                    | TransactionType::TransferOut
                    // SHX-028 — an exchange is no flow of the portfolio.
                    | TransactionType::ShareExchangeGiven
                    | TransactionType::ShareExchangeReceived
                    | TransactionType::ShareExchangeCash
                    // GPF-030 — a return of capital moves value from the holding to the cash.
                    | TransactionType::ReturnOfCapital => {}
                },
                Some(_) => match transaction.transaction_type {
                    TransactionType::Purchase => {
                        cash_flow +=
                            convert_or_zero(transaction.total_amount, transaction_date_rate);
                    }
                    // PRF-086 — no cash leg: an in-kind contribution at its
                    // entry-date market value, converted at the entry-date rate.
                    TransactionType::OpeningBalance => {
                        asset_flow += convert_or_zero(
                            opening_balance_flow_value(
                                transaction,
                                &self.priced_assets,
                                &self.rate_map,
                                &self.currency,
                            ),
                            transaction_date_rate,
                        );
                    }
                    // GPF-040 — a return of capital is cash out of the position.
                    TransactionType::Sell
                    | TransactionType::Fraction
                    | TransactionType::ReturnOfCapital => {
                        cash_flow -=
                            convert_or_zero(transaction.total_amount, transaction_date_rate);
                    }
                    TransactionType::Dividend => {
                        dividends +=
                            convert_or_zero(transaction.total_amount, transaction_date_rate);
                    }
                    // GPF-040, SHX-027 — a share exchange's sides are flows of the positions, at
                    // the value of the shares received (the given side valued by
                    // `position_transactions`), its cash part a sale's proceeds.
                    TransactionType::ShareExchangeReceived => {
                        asset_flow += convert_or_zero(
                            share_exchange_flow_value(transaction),
                            transaction_date_rate,
                        );
                    }
                    TransactionType::ShareExchangeGiven => {
                        asset_flow -=
                            convert_or_zero(transaction.total_amount, transaction_date_rate);
                    }
                    TransactionType::ShareExchangeCash => {
                        cash_flow -=
                            convert_or_zero(transaction.total_amount, transaction_date_rate);
                    }
                    // PRF-084 — free shares and interest are earned, no flow.
                    // SPL-050 — a split is not a flow.
                    TransactionType::Deposit
                    | TransactionType::Withdrawal
                    | TransactionType::FreeShares
                    | TransactionType::Interest
                    | TransactionType::ManagementFee
                    | TransactionType::AccountFee
                    | TransactionType::Split
                    | TransactionType::WriteOff
                    // TRF-028 — what leaves one account reaches the other.
                    | TransactionType::TransferIn
                    | TransactionType::TransferOut => {}
                },
            }
        }

        debug_assert!(
            [cash_flow, asset_flow, dividends]
                .iter()
                .all(|v| *v <= i64::MAX as i128 && *v >= i64::MIN as i128),
            "bridge_reference i64 overflow: cash_flow={cash_flow} asset_flow={asset_flow} dividends={dividends}"
        );
        PeriodBridge {
            cash_flow: cash_flow as i64,
            asset_flow: asset_flow as i64,
            dividends: dividends as i64,
        }
    }

    /// Converts a batch of own-currency flows at their per-date rates (GPF-030);
    /// flows with no usable rate are dropped (contribute 0).
    pub(super) fn convert_flows(&self, flows: Vec<DatedFlow>) -> Vec<DatedFlow> {
        flows
            .into_iter()
            .filter_map(|flow| {
                self.reference_rate(flow.date).map(|rate| DatedFlow {
                    date: flow.date,
                    amount: convert_at_rate(flow.amount, rate),
                })
            })
            .collect()
    }
}

/// Applies a per-date conversion when a rate exists; contributes 0 otherwise
/// (GPF-030/040 missing-rate degradation).
fn convert_or_zero(amount: i64, rate_micros: Option<i64>) -> i128 {
    match rate_micros {
        Some(rate) => at_rate(amount as i128, rate),
        None => 0,
    }
}
