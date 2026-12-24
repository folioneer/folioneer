use crate::context::account::{
    Account, AccountError, AccountService, AgentRecording, FractionEntry, FractionView, Transaction,
};
use crate::context::asset::{Asset, AssetServiceContract};
use crate::shared::domain::quantity::stored_non_cash_quantity;
use crate::use_cases::shared::name_lookup::{self, find_by_name, NameLookupError, NamedTarget};
use crate::use_cases::transaction::shared::{
    corrected_exchange_rate, ensure_cash_for, ensure_sellable, seed_cash_for,
};
use jiff::civil::Date;
use std::sync::Arc;

/// The orchestrator of the operations that mutate a `Holding` through a `Transaction` and have
/// no use case of their own: correct, cancel, fraction.
///
/// Injects `Arc<AccountService>` + `Arc<AssetService>` and shares them across its methods.
///
/// `asset_service` answers what each operation checks of its asset and seeds the system Cash
/// Asset before a cash-affecting operation (CSH-010).
pub struct HoldingTransactionUseCase {
    pub(super) account_service: Arc<AccountService>,
    pub(super) asset_service: Arc<dyn AssetServiceContract>,
}

impl HoldingTransactionUseCase {
    /// Creates a new HoldingTransactionUseCase.
    pub fn new(
        account_service: Arc<AccountService>,
        asset_service: Arc<dyn AssetServiceContract>,
    ) -> Self {
        Self {
            account_service,
            asset_service,
        }
    }

    /// CLI-011 — the one account and the one asset named (`name_lookup::find_by_name`).
    pub async fn find_by_name(
        &self,
        account: &str,
        asset: &str,
    ) -> Result<NamedTarget, NameLookupError> {
        find_by_name(&self.account_service, &*self.asset_service, account, asset).await
    }

    /// CLI-011 — the one asset `typed` names (`name_lookup::find_asset_by_name`).
    pub async fn find_asset_by_name(&self, typed: &str) -> Result<Asset, NameLookupError> {
        name_lookup::find_asset_by_name(&*self.asset_service, typed).await
    }

    /// CLI-011 — the one account with this name (`name_lookup::find_account_by_name`).
    pub async fn find_account_by_name(&self, typed: &str) -> Result<Account, NameLookupError> {
        name_lookup::find_account_by_name(&self.account_service, typed).await
    }

    /// FRA-010 to FRA-023 — records a Fraction alone, in a group or naming its operation
    /// (FRA-013A); an archived asset is refused as a sale's is (SEL-037).
    pub async fn record_fraction(
        &self,
        account_id: &str,
        entry: FractionEntry,
    ) -> Result<Transaction, AccountError> {
        self.ensure_sellable(account_id, &entry.asset_id).await?;
        self.ensure_cash_for(account_id, "record_fraction").await?;
        self.account_service
            .record_fraction(account_id, entry)
            .await
    }

    /// FRA-013A — the operations a Fraction of `asset_id` recorded alone may name in the
    /// account, newest first.
    pub async fn fraction_operations(
        &self,
        account_id: &str,
        asset_id: &str,
    ) -> Result<Vec<Transaction>, AccountError> {
        self.account_service
            .fraction_operations(account_id, asset_id)
            .await
    }

    /// FRA-041 — removes every line of an account's operation group, in one write.
    pub async fn remove_operation_group(
        &self,
        account_id: &str,
        operation_group_id: &str,
    ) -> Result<(), AccountError> {
        self.account_service
            .remove_operation_group(account_id, operation_group_id)
            .await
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
    #[allow(clippy::too_many_arguments)]
    pub async fn correct_transaction(
        &self,
        account_id: &str,
        transaction_id: &str,
        date: Date,
        quantity: i64,
        unit_price: i64,
        exchange_rate: Option<i64>,
        fees: i64,
        total_amount: Option<i64>,
        note: Option<String>,
    ) -> Result<Transaction, AccountError> {
        self.account_service.ensure_not_archived(account_id).await?;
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

    /// AGT-065D — a Fraction on its own as an AI agent's, checked as `record_fraction` is
    /// (SEL-037), its mark written with it (AGT-045, AGT-049).
    pub async fn record_fraction_by_agent(
        &self,
        account_id: &str,
        entry: FractionEntry,
        mark: &AgentRecording,
    ) -> Result<Transaction, AccountError> {
        self.ensure_sellable(account_id, &entry.asset_id).await?;
        self.ensure_cash_for(account_id, "record_fraction_by_agent")
            .await?;
        self.account_service
            .record_fraction_by_agent(account_id, entry, mark)
            .await
    }

    /// FRA-025A / AGT-072 — the Fraction recording `entry` alone would make, nothing written.
    pub async fn preview_fraction(
        &self,
        account_id: &str,
        entry: FractionEntry,
    ) -> Result<FractionView, AccountError> {
        self.ensure_sellable(account_id, &entry.asset_id).await?;
        self.ensure_cash_for(account_id, "preview_fraction").await?;
        self.account_service
            .preview_fraction(account_id, entry)
            .await
    }

    /// Neither the account nor the asset is archived (`shared::ensure_sellable`).
    async fn ensure_sellable(&self, account_id: &str, asset_id: &str) -> Result<(), AccountError> {
        ensure_sellable(
            &self.account_service,
            &*self.asset_service,
            account_id,
            asset_id,
        )
        .await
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
