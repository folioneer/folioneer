use super::change::CorrectionFields;
use crate::context::account::EntryDate;
use crate::context::account::{
    AccountError, AccountService, AmountPaid, PaymentTerms, RecordingPreview, Transaction,
    WriteOffReason,
};
use crate::context::asset::AssetServiceContract;
use crate::shared::domain::quantity::stored_non_cash_quantity;
use crate::use_cases::transaction::shared::{
    corrected_exchange_rate, corrected_paid_in, ensure_cash_for, seed_cash_for,
};
use std::sync::Arc;

/// The longest id a transaction carries: a generated deduction's (`fee-` and 32 digits) and
/// a uuid are both shorter.
pub(super) const TRANSACTION_ID_LENGTH: usize = 64;

/// Corrects and removes a recorded transaction, whoever asks: the window, an AI agent on what
/// an agent recorded, the owner answering an AI agent.
///
/// `asset_service` answers what each operation checks of its asset and seeds the system Cash
/// Asset before a cash-affecting operation (CSH-010).
pub struct CorrectionUseCase {
    pub(super) account_service: Arc<AccountService>,
    pub(super) asset_service: Arc<dyn AssetServiceContract>,
}

impl CorrectionUseCase {
    /// Creates a new CorrectionUseCase.
    pub fn new(
        account_service: Arc<AccountService>,
        asset_service: Arc<dyn AssetServiceContract>,
    ) -> Self {
        Self {
            account_service,
            asset_service,
        }
    }

    /// TRX-024B — a quantity a surface sent as decimal text to correct `transaction_id`, as
    /// stored; a transaction that does not exist is refused by the correction, as it was.
    pub async fn stored_correction_quantity(
        &self,
        transaction_id: &str,
        text: &str,
    ) -> Result<i64, AccountError> {
        match self
            .account_service
            .get_transaction_by_id(transaction_id)
            .await?
        {
            Some(stored) => Ok(stored.stored_correction_quantity(text)?),
            None => Ok(stored_non_cash_quantity(text)?),
        }
    }

    /// Corrects an existing transaction and recalculates the affected holding (TRX-031).
    /// Seeds the system Cash Asset; the aggregate replay re-evaluates the cash holding for
    /// any cash-affecting tx (CSH-042 / CSH-051) and may raise InsufficientCash.
    /// `currency` is that of what an asset pays (DIV-040), and ignored on any other type.
    #[allow(clippy::too_many_arguments)]
    pub async fn correct_transaction(
        &self,
        account_id: &str,
        transaction_id: &str,
        date: EntryDate,
        quantity: i64,
        unit_price: i64,
        currency: Option<String>,
        exchange_rate: Option<i64>,
        fees: i64,
        total_amount: Option<i64>,
        note: Option<String>,
    ) -> Result<Transaction, AccountError> {
        self.account_service.ensure_not_archived(account_id).await?;
        // TRX-061 / DIV-040 / ROC-030 — what an asset pays is recomputed by its own correction,
        // its quantity the amount.
        let paid = AmountPaid::new(quantity, currency, exchange_rate);
        if let Some(terms) = self
            .payment_terms(transaction_id, date, paid, &note)
            .await?
        {
            self.ensure_cash_for(account_id, "correct_payment").await?;
            return self
                .account_service
                .correct_payment(account_id, transaction_id, terms)
                .await;
        }
        let exchange_rate = corrected_exchange_rate(
            &self.account_service,
            &*self.asset_service,
            transaction_id,
            (quantity, total_amount, exchange_rate),
        )
        .await?;
        self.ensure_cash_for(account_id, "correct_transaction")
            .await?;
        self.account_service
            .correct_transaction(
                account_id,
                transaction_id,
                date,
                quantity,
                unit_price,
                exchange_rate,
                fees,
                total_amount,
                note,
            )
            .await
    }

    /// Corrects a write-off's date, quantity, reason and note (WOF-030); seeds the system
    /// Cash Asset, as `correct_transaction` does, since the replay re-evaluates the cash
    /// holding; the account BC checks the corrected history again.
    pub async fn correct_write_off(
        &self,
        account_id: &str,
        transaction_id: &str,
        date: EntryDate,
        quantity: i64,
        reason: WriteOffReason,
        note: Option<String>,
    ) -> Result<Transaction, AccountError> {
        self.ensure_cash_for(account_id, "correct_write_off")
            .await?;
        self.account_service
            .correct_write_off(account_id, transaction_id, date, quantity, reason, note)
            .await
    }

    /// Cancels a transaction and recalculates (or removes) the associated holding (TRX-034).
    /// The aggregate replay catches any chronologically-later violation (CSH-024 / CSH-051).
    pub async fn cancel_transaction(
        &self,
        account_id: &str,
        transaction_id: &str,
    ) -> Result<(), AccountError> {
        // ACC-061A — the account service refuses an archived account, which may be at either
        // end of the transfer removed.
        self.seed_cash_for(account_id, "cancel_transaction").await?;
        self.account_service
            .cancel_transaction(account_id, transaction_id)
            .await
    }

    /// AGT-073 / AGT-087 — what the correction `fields` make of `transaction_id` would do,
    /// nothing written, refused as `correct_transaction` refuses it.
    pub(super) async fn preview_corrected(
        &self,
        account_id: &str,
        transaction_id: &str,
        fields: CorrectionFields,
    ) -> Result<RecordingPreview, AccountError> {
        let paid = AmountPaid::new(fields.quantity, fields.currency, fields.exchange_rate);
        if let Some(terms) = self
            .payment_terms(transaction_id, fields.date, paid, &fields.note)
            .await?
        {
            return self
                .account_service
                .preview_payment_correction(account_id, transaction_id, terms)
                .await;
        }
        let exchange_rate = corrected_exchange_rate(
            &self.account_service,
            &*self.asset_service,
            transaction_id,
            (fields.quantity, fields.total, fields.exchange_rate),
        )
        .await?;
        self.account_service
            .preview_correction(
                account_id,
                transaction_id,
                fields.date,
                fields.quantity,
                fields.unit_price,
                exchange_rate,
                fields.fees,
                fields.total,
                fields.note,
            )
            .await
    }

    /// DIV-040 / ROC-030 — what a dividend or a return of capital is corrected with, `paid`
    /// checked; `None` for any other transaction, or one that is not there.
    async fn payment_terms(
        &self,
        transaction_id: &str,
        date: EntryDate,
        paid: AmountPaid,
        note: &Option<String>,
    ) -> Result<Option<PaymentTerms>, AccountError> {
        let stored = self
            .account_service
            .get_transaction_by_id(transaction_id)
            .await?
            .filter(|stored| stored.transaction_type.is_paid_by_an_asset());
        let Some(stored) = stored else {
            return Ok(None);
        };
        let amount = paid.amount;
        let checked =
            corrected_paid_in(&self.account_service, &*self.asset_service, &stored, paid).await?;
        let terms = PaymentTerms::new(date, amount, checked, note.clone());
        Ok(Some(terms))
    }

    /// The account is there and its cash line seeded (`shared::ensure_cash_for`).
    pub(super) async fn ensure_cash_for(
        &self,
        account_id: &str,
        op: &str,
    ) -> Result<(), AccountError> {
        ensure_cash_for(&self.account_service, &*self.asset_service, account_id, op).await
    }

    /// `ensure_cash_for`, an archived account included (`shared::seed_cash_for`).
    async fn seed_cash_for(&self, account_id: &str, op: &str) -> Result<(), AccountError> {
        seed_cash_for(&self.account_service, &*self.asset_service, account_id, op).await
    }
}

#[cfg(test)]
#[path = "orchestrator_tests.rs"]
mod tests;
