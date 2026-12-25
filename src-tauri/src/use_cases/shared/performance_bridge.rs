//! The bridge from one period's value to the next: the flows of the account, or of one
//! position, and the P&L left over (PRF-070 to PRF-074, PRF-084).

use std::collections::HashMap;

use chrono::NaiveDate;

use crate::context::account::{Transaction, TransactionType};
use crate::core::cash::is_cash_asset;
use crate::shared::domain::iso_date::to_chrono;
use crate::use_cases::shared::valuation::{
    opening_balance_flow_value, share_exchange_flow_value, PricedAsset, RateMap,
};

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
        let date = to_chrono(transaction.date);
        if date < period_start || date > period_end {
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
            // AFE-050 — an account fee is a cost, no flow: it lowers the residual pnl.
            // PRF-073 — a return of capital moves value from the holding to the cash.
            TransactionType::Purchase
            | TransactionType::AccountFee
            | TransactionType::Sell
            | TransactionType::Fraction
            | TransactionType::FreeShares
            | TransactionType::Interest
            | TransactionType::ManagementFee
            | TransactionType::Split
            | TransactionType::WriteOff
            | TransactionType::ShareExchangeGiven
            | TransactionType::ShareExchangeReceived
            | TransactionType::ShareExchangeCash
            | TransactionType::ReturnOfCapital => {}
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

/// PRF-070–072 (account scope) / PRF-084 (asset scope) — the bridge flow terms
/// for the scope the series describes.
#[allow(clippy::too_many_arguments)]
pub(super) fn bridge_for_scope(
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
        let date = to_chrono(transaction.date);
        if date < period_start || date > period_end {
            continue;
        }
        match transaction.transaction_type {
            // TRF-076A — a cash transfer is no flow of a position, as a deposit is not.
            TransactionType::TransferIn | TransactionType::TransferOut
                if is_cash_asset(&transaction.asset_id) => {}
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
            // PRF-084 — a return of capital is cash out of the position, as a sale's proceeds.
            TransactionType::Sell
            | TransactionType::Fraction
            | TransactionType::ReturnOfCapital => cash_flow -= transaction.total_amount as i128,
            // SHX-027 — a share exchange's parts are flows of their positions at the value of
            // the shares received (the given side valued by `position_transactions`), and the
            // cash part at the cash credited, as a sale's proceeds.
            TransactionType::ShareExchangeReceived => {
                asset_flow += share_exchange_flow_value(transaction) as i128
            }
            TransactionType::ShareExchangeGiven => asset_flow -= transaction.total_amount as i128,
            TransactionType::ShareExchangeCash => cash_flow -= transaction.total_amount as i128,
            TransactionType::Dividend => dividends += transaction.total_amount as i128,
            // Deposit, Withdrawal and AccountFee move the account's cash, never a position
            // (AFE-051);
            // PRF-084 — free shares and interest are earned, no flow of the
            // position; FEE-071 — a management fee's drag surfaces via the reduced
            // position value at period end, not as a flow. SPL-050 — a split
            // is not a flow.
            TransactionType::Deposit
            | TransactionType::Withdrawal
            | TransactionType::AccountFee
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

#[cfg(test)]
#[path = "performance_bridge_tests.rs"]
mod tests;
