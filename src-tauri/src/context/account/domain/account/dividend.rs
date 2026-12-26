//! A dividend in an account: applied, held on its date or before it, its total and its
//! correction's (DIV).

use super::*;
use crate::context::account::domain::EntryDate;

impl Account {
    /// Aggregate-root method: applies a pre-built Dividend transaction to this
    /// account (DIV-023). The transaction must have been built via
    /// `Transaction::new_dividend`. Pushes to history, queues the
    /// `TransactionInserted` change for the dividend, and replays the cash
    /// holding (CSH-012 — credits the account's always-present Cash Holding).
    ///
    /// The paying asset's holding (`asset_id`) is left untouched (DIV-024):
    /// only the Cash Holding is updated. Never raises `InsufficientCash` —
    /// dividends are credit-only.
    pub fn apply_dividend(&mut self, tx: Transaction) -> StdResult<Transaction, AccountError> {
        // DIV-023/024 — credit-only, identical to a Deposit: push to history,
        // queue the insert, replay the cash holding (credits it per CSH-012).
        // The paying asset's holding is intentionally not recomputed — a dividend
        // never affects its quantity or cost basis.
        self.transactions.push(tx.clone());
        self.pending_changes
            .push(AccountChange::TransactionInserted(tx.clone()));
        self.replay_cash_holding()?;
        Ok(tx)
    }

    /// DIV-011 — whether the asset was held on `date` or before it: a dividend is paid days
    /// to months after the date that gave the right to it, so a position sold in between
    /// still receives it. What first brings a quantity in is a purchase, an opening balance
    /// or a transfer in.
    pub(crate) fn held_on_or_before(
        transactions: &[Transaction],
        asset_id: &str,
        date: Date,
    ) -> bool {
        transactions
            .iter()
            .filter(|t| {
                t.asset_id == asset_id
                    && matches!(
                        t.transaction_type,
                        TransactionType::Purchase
                            | TransactionType::OpeningBalance
                            | TransactionType::TransferIn
                            | TransactionType::ShareExchangeReceived
                    )
            })
            .any(|t| t.date <= date)
    }

    /// DIV-011 — the dividends of `asset_id` dated before the account first held it.
    pub(crate) fn dividends_before_holding(
        &self,
        asset_id: &str,
    ) -> std::collections::BTreeSet<String> {
        self.transactions
            .iter()
            .filter(|t| {
                t.asset_id == asset_id
                    && t.transaction_type == TransactionType::Dividend
                    && !Self::held_on_or_before(&self.transactions, asset_id, t.date)
            })
            .map(|t| t.id.clone())
            .collect()
    }

    /// DIV-040 / ROC-031 — a change is refused when it leaves a dividend or a return of capital
    /// of `asset_id` dated before the asset was first held; a dividend `already` so before the
    /// change does not refuse it, a return of capital never stands there.
    pub(crate) fn ensure_paid_after_holding(
        &self,
        asset_id: &str,
        already: &std::collections::BTreeSet<String>,
    ) -> StdResult<(), AccountError> {
        if !self.dividends_before_holding(asset_id).is_subset(already) {
            return Err(AccountError::DividendBeforeHolding);
        }
        self.ensure_returns_of_capital_follow_holding(asset_id)
    }

    /// DIV-040 — a dividend's total in account currency: its amount at the exchange rate,
    /// rounded down.
    pub(super) fn dividend_total(amount: i64, exchange_rate: i64) -> i64 {
        // Saturated, never wrapped: a total past the limit is refused (TRX-020).
        crate::shared::domain::amount::saturate(
            (amount as i128 * exchange_rate as i128) / 1_000_000,
        )
    }

    /// TRX-062 / DIV-040 — the total a corrected dividend would record, validated as
    /// recording it would be; nothing is written. `amount` is the dividend's amount in the
    /// asset's currency, which a correction carries as its quantity.
    pub fn preview_dividend_correction(
        date: EntryDate,
        amount: i64,
        unit_price: i64,
        exchange_rate: i64,
        fees: i64,
    ) -> StdResult<i64, AccountError> {
        let total = Self::dividend_total(amount, exchange_rate);
        Transaction::validate(
            &TransactionType::Dividend,
            date,
            amount,
            unit_price,
            exchange_rate,
            fees,
            total,
        )?;
        Ok(total)
    }
}
