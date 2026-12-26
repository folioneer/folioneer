//! A dividend in an account: applied, held on its date or before it, the currency its amount
//! is in, and its correction (DIV), a return of capital's with it (ROC-010, ROC-030).

use super::*;
use crate::context::account::domain::{AmountPaid, PaidIn, PaymentTerms};

impl Account {
    /// Aggregate-root method: applies a pre-built Dividend transaction to this
    /// account (DIV-023). The transaction must have been built via
    /// `Transaction::dividend`. Pushes to history, queues the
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

    /// DIV-029 / ROC-010 — the currency and the rate an amount paid by an asset in
    /// `asset_currency` is recorded with. Between two currencies: refused with no currency
    /// said, with one that is neither of the two, with a rate for one in the account's, and
    /// without one for one in the asset's (TRX-014). Within one, none needs to be said, and
    /// another is refused.
    pub(crate) fn paid_in(
        &self,
        asset_currency: &str,
        paid: &AmountPaid,
    ) -> StdResult<PaidIn, AccountError> {
        let both = || (asset_currency.to_string(), self.currency.clone());
        let said = paid.currency.as_deref();
        let currency = match said {
            None if asset_currency == self.currency => asset_currency,
            None => {
                let (asset_currency, account_currency) = both();
                return Err(AccountError::PaymentCurrencyMissing {
                    asset_currency,
                    account_currency,
                });
            }
            Some(said) if said == asset_currency || said == self.currency => said,
            Some(_) => {
                let (asset_currency, account_currency) = both();
                return Err(AccountError::PaymentCurrencyNeither {
                    asset_currency,
                    account_currency,
                });
            }
        };
        let exchange_rate = if currency == asset_currency {
            self.exchange_rate_for(asset_currency, paid.exchange_rate)?
        } else if paid.exchange_rate.is_some() {
            return Err(AccountError::PaymentTakesNoRate);
        } else {
            super::super::share_exchange::RATE_OF_ONE
        };
        Ok(PaidIn::new(currency, exchange_rate))
    }

    /// DIV-040 / ROC-030 — corrects the date, the amount, its currency, its rate and the note
    /// of a dividend or of a return of capital, checked again as a recording is. Any other
    /// transaction is refused as not found. A refusal leaves it as it was.
    pub(crate) fn correct_payment(
        &mut self,
        tx_id: &str,
        terms: PaymentTerms,
    ) -> Result<Transaction> {
        let corrected = self
            .transactions
            .iter()
            .find(|t| t.id == tx_id)
            .ok_or(AccountError::TransactionNotFound)?
            .payment_corrected(terms)?;
        self.splice_correction(tx_id, corrected).cloned()
    }

    /// TRX-062 / DIV-040 — the total a dividend of `terms` would credit, checked as recording it
    /// checks them; nothing is written.
    pub fn preview_dividend(terms: PaymentTerms) -> StdResult<i64, AccountError> {
        Transaction::dividend(String::new(), String::new(), terms)
            .map(|previewed| previewed.total_amount)
    }
}
