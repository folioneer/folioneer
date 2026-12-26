//! A Fraction sold, alone or with the operation it comes from (FRA).

use super::{follow_and_check, save_account, save_accounts_marked, AccountService};
use crate::context::account::domain::EntryDate;
use crate::context::account::domain::{
    Account, AgentRecording, FractionEntry, FractionPart, FractionView, RecordingOp, Transaction,
};
use crate::context::account::error::{to_holding_tx_error, AccountError};
use crate::core::logger::BACKEND;
use tracing::info;
use uuid::Uuid;

/// FRA-024 — an operation recorded with its Fraction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FractionOperation {
    /// A split of `asset_id` by `factor` (SPL-010): its factor gives the whole entitlement.
    Split {
        /// The split asset.
        asset_id: String,
        /// The date.
        date: EntryDate,
        /// The factor (micro-units).
        factor: i64,
        /// The note.
        note: Option<String>,
    },
    /// Free shares of `asset_id`, as delivered (FSD-021, FRA-024A).
    FreeShares {
        /// The distributing asset.
        asset_id: String,
        /// The date.
        date: EntryDate,
        /// The shares delivered, the fraction left out.
        delivered: i64,
        /// The note.
        note: Option<String>,
    },
}

impl AccountService {
    /// FRA-010 to FRA-023 — records a Fraction alone: the fraction sold for its cash credited,
    /// as a sale's quantity leaves, optionally in an operation group or naming its operation
    /// (FRA-013A), which takes a group with it (FRA-013B); announced once.
    pub async fn record_fraction(
        &self,
        account_id: &str,
        entry: FractionEntry,
    ) -> Result<Transaction, AccountError> {
        info!(target: BACKEND, account_id = %account_id, asset_id = %entry.asset_id, "record_fraction");
        let mut account = self.loaded_to_write(account_id).await?;
        let tx = self.place_fraction(&mut account, entry).await?;
        save_account(&*self.account_repo, &mut account).await?;
        self.emit_transaction_updated();
        Ok(tx)
    }

    /// AGT-065D / AGT-045 — records a Fraction on its own as an agent's, its mark written with
    /// it: when the mark cannot be written, nothing is (AGT-049).
    pub async fn record_fraction_by_agent(
        &self,
        account_id: &str,
        entry: FractionEntry,
        mark: &AgentRecording,
    ) -> Result<Transaction, AccountError> {
        info!(target: BACKEND, account_id = %account_id, "record_fraction_by_agent");
        let mut account = self.loaded_to_write(account_id).await?;
        let sold = self.place_fraction(&mut account, entry).await?;
        let ids = [sold.id.clone()];
        save_accounts_marked(&*self.account_repo, &mut [&mut account], Some((&ids, mark))).await?;
        self.emit_transaction_updated();
        Ok(sold)
    }

    /// AGT-072 / FRA-025A — the Fraction `entry` would record, nothing written: the operation
    /// it names is given no group.
    pub async fn preview_fraction(
        &self,
        account_id: &str,
        entry: FractionEntry,
    ) -> Result<FractionView, AccountError> {
        let mut account = self.loaded_to_write(account_id).await?;
        let sold = self.place_fraction(&mut account, entry).await?;
        follow_and_check(&*self.account_repo, &mut [&mut account]).await?;
        Ok(account.fraction_view(&sold))
    }

    /// FRA-013A — the operations a Fraction of `asset_id` recorded alone may name in the
    /// account, newest first.
    pub async fn fraction_operations(
        &self,
        account_id: &str,
        asset_id: &str,
    ) -> Result<Vec<Transaction>, AccountError> {
        let account = self.loaded(account_id).await?;
        Ok(account
            .fraction_operations(asset_id)
            .into_iter()
            .cloned()
            .collect())
    }

    /// FRA-010 / FRA-013 / FRA-013A — `entry` placed on `account`, in memory; an operation
    /// the account does not hold is told from one no account holds.
    async fn place_fraction(
        &self,
        account: &mut Account,
        entry: FractionEntry,
    ) -> Result<Transaction, AccountError> {
        let named = entry.operation_id.clone();
        let placed = account
            .record_fraction_alone(entry)
            .map_err(to_holding_tx_error)
            .cloned();
        match (placed, named) {
            (Err(AccountError::FractionOperationNotFound), Some(operation_id)) => {
                let elsewhere = self.get_transaction_by_id(&operation_id).await?;
                Err(match elsewhere {
                    Some(_) => AccountError::FractionOperationOfAnotherAccount,
                    None => AccountError::FractionOperationNotFound,
                })
            }
            (placed, _) => placed,
        }
    }

    /// FRA-024 — records `operation` and `fraction` in one write, in one new operation group,
    /// publishing `TransactionUpdated` once (FRA-023); returns the operation's line, then the
    /// Fraction.
    pub async fn record_with_fraction(
        &self,
        account_id: &str,
        operation: FractionOperation,
        fraction: FractionPart,
    ) -> Result<Vec<Transaction>, AccountError> {
        info!(target: BACKEND, account_id = %account_id, "record_with_fraction");
        let (mut account, (mut lines, sold)) = self
            .stage_with_fraction(account_id, operation, fraction)
            .await?;
        save_account(&*self.account_repo, &mut account).await?;
        self.emit_transaction_updated();
        lines.push(sold);
        Ok(lines)
    }

    /// AGT-063A / AGT-045 — records `operation` and `fraction` as an agent's, every line marked
    /// in the same write: when a mark cannot be written, nothing is (AGT-049).
    pub async fn record_with_fraction_by_agent(
        &self,
        account_id: &str,
        operation: FractionOperation,
        fraction: FractionPart,
        mark: &AgentRecording,
    ) -> Result<Vec<Transaction>, AccountError> {
        info!(target: BACKEND, account_id = %account_id, "record_with_fraction_by_agent");
        let (mut account, (mut lines, sold)) = self
            .stage_with_fraction(account_id, operation, fraction)
            .await?;
        lines.push(sold);
        let ids: Vec<String> = lines.iter().map(|line| line.id.clone()).collect();
        save_accounts_marked(&*self.account_repo, &mut [&mut account], Some((&ids, mark))).await?;
        self.emit_transaction_updated();
        Ok(lines)
    }

    /// FRA-025 — the Fraction recording `operation` with `fraction` would make, nothing written.
    pub async fn preview_with_fraction(
        &self,
        account_id: &str,
        operation: FractionOperation,
        fraction: FractionPart,
    ) -> Result<FractionView, AccountError> {
        let (mut account, (_, sold)) = self
            .stage_with_fraction(account_id, operation, fraction)
            .await?;
        follow_and_check(&*self.account_repo, &mut [&mut account]).await?;
        Ok(account.fraction_view(&sold))
    }

    /// FRA-024 / FRA-024A — the account with `operation` and its Fraction placed, and their
    /// lines; nothing written.
    async fn stage_with_fraction(
        &self,
        account_id: &str,
        operation: FractionOperation,
        fraction: FractionPart,
    ) -> Result<(Account, (Vec<Transaction>, Transaction)), AccountError> {
        let mut account = self.loaded_to_write(account_id).await?;
        let (op, asset_id, date) = match operation {
            FractionOperation::Split {
                asset_id,
                date,
                factor,
                note,
            } => (
                RecordingOp::Split {
                    asset_id: asset_id.clone(),
                    date,
                    factor,
                    note,
                },
                asset_id,
                date,
            ),
            FractionOperation::FreeShares {
                asset_id,
                date,
                delivered,
                note,
            } => (
                RecordingOp::FreeShares {
                    asset_id: asset_id.clone(),
                    date,
                    // FRA-024A — the whole entitlement: what was delivered and the fraction.
                    quantity: fraction.entitlement(delivered)?,
                    note,
                },
                asset_id,
                date,
            ),
        };
        let line = op.apply_to(&mut account)?;
        let lines = join_with_fraction(&mut account, vec![line.id], asset_id, date, fraction)?;
        Ok((account, lines))
    }

    /// FRA-041 — removes every line of the account in the operation group, in one write.
    pub async fn remove_operation_group(
        &self,
        account_id: &str,
        operation_group_id: &str,
    ) -> Result<(), AccountError> {
        info!(target: BACKEND, account_id = %account_id, operation_group_id = %operation_group_id, "remove_operation_group");
        let mut account = self.loaded_to_write(account_id).await?;
        account
            .remove_operation_group(operation_group_id)
            .map_err(to_holding_tx_error)?;
        save_account(&*self.account_repo, &mut account).await?;
        self.emit_transaction_updated();
        Ok(())
    }
}

/// FRA-024 / FRA-024B — records `fraction` of `asset_id` after the operation's lines `ids`,
/// on its own date or the operation's `date`, and puts them all in one new operation group;
/// returns the operation's lines and the Fraction, as held.
pub(super) fn join_with_fraction(
    account: &mut Account,
    ids: Vec<String>,
    asset_id: String,
    date: EntryDate,
    fraction: FractionPart,
) -> Result<(Vec<Transaction>, Transaction), AccountError> {
    let operation_group_id = Uuid::new_v4().to_string();
    let sold = account
        .record_fraction_of_operation(asset_id, date, fraction, &operation_group_id)
        .map_err(to_holding_tx_error)?
        .clone();
    account.join_group(&ids, &operation_group_id);
    let lines = ids
        .iter()
        .filter_map(|id| account.transactions.iter().find(|t| &t.id == id).cloned())
        .collect();
    Ok((lines, sold))
}
