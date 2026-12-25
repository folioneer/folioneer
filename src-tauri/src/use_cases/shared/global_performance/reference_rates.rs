//! The dates an account's rate to the reference currency is read on (GPF-030, GPF-040).

use std::collections::BTreeSet;

use chrono::NaiveDate;

use crate::context::account::{Transaction, TransactionType};
use crate::shared::domain::iso_date::to_chrono;

/// GPF-030/040 — the transaction dates whose reference-currency rate the
/// conversion actually reads, per scope. Unscoped: Deposit/Withdrawal (flows +
/// bridge cash) — Purchase/Sell convert nothing. Scoped: Purchase/Sell trade
/// flows — Deposit/Withdrawal never touch a position. OpeningBalance, Dividend,
/// FreeShares and Interest convert at their own date in both scopes;
/// ManagementFee is never a flow (FEE-071). Resolving only these avoids the
/// wasted `resolve_rate_micros` round-trips of a resolve-every-date sweep.
pub(crate) fn reference_rate_dates(
    transactions: &[Transaction],
    asset_scope: Option<&str>,
) -> BTreeSet<NaiveDate> {
    transactions
        .iter()
        .filter(|transaction| match transaction.transaction_type {
            TransactionType::Deposit | TransactionType::Withdrawal => asset_scope.is_none(),
            // GPF-040 — a return of capital is a flow of its position only.
            TransactionType::Purchase
            | TransactionType::Sell
            | TransactionType::Fraction
            | TransactionType::ReturnOfCapital => asset_scope.is_some(),
            TransactionType::OpeningBalance | TransactionType::Dividend => true,
            // PRF-076 — free shares and interest are earned, no flow.
            // SPL-050 — a split is not a flow and needs no rate.
            // TRF-028 — a transfer is no flow of the portfolio.
            // AFE-050 — an account fee is a cost, no flow.
            TransactionType::FreeShares
            | TransactionType::AccountFee
            | TransactionType::Interest
            | TransactionType::ManagementFee
            | TransactionType::Split
            | TransactionType::WriteOff
            | TransactionType::TransferIn
            | TransactionType::TransferOut => false,
            // SHX-028 — an exchange is no flow of the portfolio; SHX-027 — in the asset-scoped
            // read its sides are flows of the positions, converted at the date's rate.
            TransactionType::ShareExchangeGiven
            | TransactionType::ShareExchangeReceived
            | TransactionType::ShareExchangeCash => asset_scope.is_some(),
        })
        .map(|transaction| to_chrono(transaction.date))
        .collect()
}
