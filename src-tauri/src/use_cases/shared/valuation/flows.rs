//! The dated flows performance is read from: an account's with the outside world, and one
//! position's (PRF-030, PRF-083, PRF-086).

use super::*;
use crate::shared::domain::iso_date::iso_text;

/// One signed dated flow feeding a Simple Dietz computation, in the metric's
/// reporting-currency micros. Inflows are positive, outflows negative.
#[derive(Clone, Copy)]
pub(crate) struct DatedFlow {
    pub(crate) date: NaiveDate,
    pub(crate) amount: i64,
}

/// PRF-030 — the account-level external flows of a transaction set as signed
/// dated amounts: `Deposit` (+), `Withdrawal` (−), `OpeningBalance` cost (+).
/// Dividends, interest, free shares, management fees and account fees are internal events;
/// purchases and sells are cash↔asset conversions — none is an external flow
/// (DIV-023, FSD-070, FEE-071, INT-024, AFE-050). Transactions with malformed dates are
/// skipped. This is the **lifetime** flow set (PRF-035): opening balances carry
/// their typed cost; windowed metrics use `external_cash_flows_windowed`.
pub(crate) fn external_cash_flows(transactions: &[Transaction]) -> Vec<DatedFlow> {
    let mut flows = Vec::new();
    for transaction in transactions {
        let Some(date) = parse_date(&iso_text(transaction.date)) else {
            continue;
        };
        let amount = match transaction.transaction_type {
            // TRF-026 — a transfer enters and leaves at its cost moved in lifetime metrics.
            TransactionType::Deposit
            | TransactionType::OpeningBalance
            | TransactionType::TransferIn => transaction.total_amount,
            TransactionType::Withdrawal | TransactionType::TransferOut => -transaction.total_amount,
            // SPL-050 — a split is not a flow; AFE-050 — an account fee is a cost, no flow.
            TransactionType::Purchase
            | TransactionType::AccountFee
            | TransactionType::Sell | TransactionType::Fraction
            | TransactionType::Dividend
            // ROC-024 — a return of capital moves value from the holding to the cash.
            | TransactionType::ReturnOfCapital
            | TransactionType::FreeShares
            | TransactionType::ManagementFee
            | TransactionType::Interest
            | TransactionType::Split
            | TransactionType::WriteOff
            // SHX-026 — an exchange moves value between two holdings of the account.
            | TransactionType::ShareExchangeGiven
            | TransactionType::ShareExchangeReceived
            | TransactionType::ShareExchangeCash => continue,
        };
        flows.push(DatedFlow { date, amount });
    }
    flows
}

/// PRF-086 — the **windowed** variant of `external_cash_flows`: identical except
/// that an `OpeningBalance` flow carries its entry-date market value
/// (`opening_balance_flow_value`, fallback typed cost) so the transfer is
/// pnl-neutral inside the window containing it.
pub(crate) fn external_cash_flows_windowed(
    transactions: &[Transaction],
    priced_assets: &HashMap<String, PricedAsset>,
    rate_map: &RateMap,
    account_currency: &str,
) -> Vec<DatedFlow> {
    let mut flows = Vec::new();
    for transaction in transactions {
        let Some(date) = parse_date(&iso_text(transaction.date)) else {
            continue;
        };
        let amount = match transaction.transaction_type {
            TransactionType::Deposit => transaction.total_amount,
            // TRF-026 — a transfer is valued as an opening balance, in and out.
            TransactionType::OpeningBalance | TransactionType::TransferIn => {
                opening_balance_flow_value(transaction, priced_assets, rate_map, account_currency)
            }
            TransactionType::TransferOut => {
                -opening_balance_flow_value(transaction, priced_assets, rate_map, account_currency)
            }
            TransactionType::Withdrawal => -transaction.total_amount,
            // SPL-050 — a split is not a flow; AFE-050 — an account fee is a cost, no flow.
            TransactionType::Purchase
            | TransactionType::AccountFee
            | TransactionType::Sell | TransactionType::Fraction
            | TransactionType::Dividend
            // ROC-024 — a return of capital moves value from the holding to the cash.
            | TransactionType::ReturnOfCapital
            | TransactionType::FreeShares
            | TransactionType::ManagementFee
            | TransactionType::Interest
            | TransactionType::Split
            | TransactionType::WriteOff
            // SHX-026 — an exchange moves value between two holdings of the account.
            | TransactionType::ShareExchangeGiven
            | TransactionType::ShareExchangeReceived
            | TransactionType::ShareExchangeCash => continue,
        };
        flows.push(DatedFlow { date, amount });
    }
    flows
}

/// The dated flows of ONE asset's position (PRF-083): its trade flows —
/// `Purchase` (+), `OpeningBalance` (+), `Sell` (−) at `total_amount` — and its
/// dividend income, kept separate because a dividend is added to the position
/// gain rather than netted as a flow.
pub(crate) struct PositionFlows {
    pub(crate) trades: Vec<DatedFlow>,
    pub(crate) dividends: Vec<DatedFlow>,
}

/// SHX-027 — the value a share exchange's sides take in a position's performance: the value
/// of the shares received on the date in the account's currency (SHX-021's `value`), read
/// from the received side, or that side's cost when the exchange carries no value.
pub(crate) fn share_exchange_flow_value(received: &Transaction) -> i64 {
    received
        .value_received
        .map_or(received.total_amount, |per_share| {
            crate::context::account::value_of_shares_received(
                per_share,
                received.quantity,
                received.exchange_rate,
            )
        })
}

/// SHX-027 — `asset_id`'s transactions as its position's performance reads them, from all
/// of an account's `transactions`: a share exchange's given side carries as its total the
/// exchange's flow value, read from its received side. Only the position flows read a given
/// side's total: the replay takes its cost from the holding (SHX-020).
pub(crate) fn position_transactions(
    transactions: &[Transaction],
    asset_id: &str,
) -> Vec<Transaction> {
    let flow_values: HashMap<&str, i64> = transactions
        .iter()
        .filter(|t| t.transaction_type == TransactionType::ShareExchangeReceived)
        .filter_map(|t| {
            t.share_exchange_id
                .as_deref()
                .map(|id| (id, share_exchange_flow_value(t)))
        })
        .collect();
    transactions
        .iter()
        .filter(|t| t.asset_id == asset_id)
        .map(|t| {
            let mut t = t.clone();
            if t.transaction_type == TransactionType::ShareExchangeGiven {
                if let Some(value) = t
                    .share_exchange_id
                    .as_deref()
                    .and_then(|id| flow_values.get(id))
                {
                    t.total_amount = *value;
                }
            }
            t
        })
        .collect()
}

/// PRF-083 — extracts the position flows of a transaction set pre-filtered to
/// one asset. Deposit/Withdrawal touch the cash line, never a position;
/// FreeShares, ManagementFee and Interest are zero-cash position events
/// (FSD-070 / FEE-071 / INT-024) whose effect surfaces through the endpoint
/// values. Transactions with malformed dates are skipped. This is the
/// **lifetime** flow set (PRF-035): opening balances carry their typed cost;
/// windowed metrics use `position_flows_windowed`.
pub(crate) fn position_flows(asset_transactions: &[&Transaction]) -> PositionFlows {
    let mut trades = Vec::new();
    let mut dividends = Vec::new();
    for transaction in asset_transactions {
        let Some(date) = parse_date(&iso_text(transaction.date)) else {
            continue;
        };
        match transaction.transaction_type {
            // TRF-076A — a cash transfer is no flow of a position, as a deposit is not.
            TransactionType::TransferIn | TransactionType::TransferOut
                if is_cash_asset(&transaction.asset_id) => {}
            // TRF-027 — a transfer is an inflow or an outflow of the position at its cost.
            TransactionType::Purchase
            | TransactionType::OpeningBalance
            | TransactionType::TransferIn => trades.push(DatedFlow {
                date,
                amount: transaction.total_amount,
            }),
            // SHX-027 — a share exchange's received side is an inflow of its position, its
            // given side (valued by `position_transactions`) and its cash part outflows of
            // theirs, at the value of the shares received and the cash credited.
            TransactionType::ShareExchangeReceived => trades.push(DatedFlow {
                date,
                amount: share_exchange_flow_value(transaction),
            }),
            // PRF-083 — a return of capital is an outflow of its position at the cash credited.
            TransactionType::Sell
            | TransactionType::Fraction
            | TransactionType::TransferOut
            | TransactionType::ShareExchangeGiven
            | TransactionType::ShareExchangeCash
            | TransactionType::ReturnOfCapital => trades.push(DatedFlow {
                date,
                amount: -transaction.total_amount,
            }),
            TransactionType::Dividend => dividends.push(DatedFlow {
                date,
                amount: transaction.total_amount,
            }),
            // SPL-050 — a split is not a flow.
            TransactionType::Deposit
            | TransactionType::Withdrawal
            | TransactionType::AccountFee
            | TransactionType::FreeShares
            | TransactionType::ManagementFee
            | TransactionType::Interest
            | TransactionType::Split
            | TransactionType::WriteOff => {}
        }
    }
    PositionFlows { trades, dividends }
}

/// PRF-086 — the **windowed** variant of `position_flows`: identical except that
/// an `OpeningBalance` trade flow carries its entry-date market value
/// (`opening_balance_flow_value`, fallback typed cost).
pub(crate) fn position_flows_windowed(
    asset_transactions: &[&Transaction],
    priced_assets: &HashMap<String, PricedAsset>,
    rate_map: &RateMap,
    account_currency: &str,
) -> PositionFlows {
    let mut trades = Vec::new();
    let mut dividends = Vec::new();
    for transaction in asset_transactions {
        let Some(date) = parse_date(&iso_text(transaction.date)) else {
            continue;
        };
        match transaction.transaction_type {
            // TRF-076A — a cash transfer is no flow of a position, as a deposit is not.
            TransactionType::TransferIn | TransactionType::TransferOut
                if is_cash_asset(&transaction.asset_id) => {}
            TransactionType::Purchase => trades.push(DatedFlow {
                date,
                amount: transaction.total_amount,
            }),
            // SHX-027 — a share exchange's received side at the value of the shares received.
            TransactionType::ShareExchangeReceived => trades.push(DatedFlow {
                date,
                amount: share_exchange_flow_value(transaction),
            }),
            // TRF-027 — a transfer is valued as an opening balance, in and out.
            TransactionType::OpeningBalance | TransactionType::TransferIn => {
                trades.push(DatedFlow {
                    date,
                    amount: opening_balance_flow_value(
                        transaction,
                        priced_assets,
                        rate_map,
                        account_currency,
                    ),
                })
            }
            TransactionType::TransferOut => trades.push(DatedFlow {
                date,
                amount: -opening_balance_flow_value(
                    transaction,
                    priced_assets,
                    rate_map,
                    account_currency,
                ),
            }),
            // PRF-083 — a return of capital is an outflow of its position at the cash credited.
            TransactionType::Sell
            | TransactionType::Fraction
            | TransactionType::ShareExchangeGiven
            | TransactionType::ShareExchangeCash
            | TransactionType::ReturnOfCapital => trades.push(DatedFlow {
                date,
                amount: -transaction.total_amount,
            }),
            TransactionType::Dividend => dividends.push(DatedFlow {
                date,
                amount: transaction.total_amount,
            }),
            // SPL-050 — a split is not a flow.
            TransactionType::Deposit
            | TransactionType::Withdrawal
            | TransactionType::AccountFee
            | TransactionType::FreeShares
            | TransactionType::ManagementFee
            | TransactionType::Interest
            | TransactionType::Split
            | TransactionType::WriteOff => {}
        }
    }
    PositionFlows { trades, dividends }
}
