use crate::context::account::{
    AccountError, AccountService, AgentRecording, FractionEntry, FractionView, Transaction,
};
use crate::context::asset::AssetServiceContract;
use crate::use_cases::transaction::shared::{ensure_account, ensure_cash_for, ensure_sellable};
use std::sync::Arc;

/// Records and previews a Fraction alone (FRA-010), lists the operations it may name, and
/// removes an operation group (FRA-041).
///
/// `asset_service` answers what is checked of the asset and seeds the system Cash Asset before
/// the Fraction's cash (CSH-010).
pub struct FractionUseCase {
    account_service: Arc<AccountService>,
    asset_service: Arc<dyn AssetServiceContract>,
}

impl FractionUseCase {
    /// Creates a new FractionUseCase.
    pub fn new(
        account_service: Arc<AccountService>,
        asset_service: Arc<dyn AssetServiceContract>,
    ) -> Self {
        Self {
            account_service,
            asset_service,
        }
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

    /// AGT-065D — a Fraction on its own as an AI agent's, checked as `record_fraction` is
    /// (SEL-037), its mark written with it (AGT-045, AGT-049).
    pub(super) async fn record_fraction_by_agent(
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
        ensure_account(&self.account_service, account_id).await?;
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
    async fn ensure_cash_for(&self, account_id: &str, op: &str) -> Result<(), AccountError> {
        ensure_cash_for(&self.account_service, &*self.asset_service, account_id, op).await
    }
}
