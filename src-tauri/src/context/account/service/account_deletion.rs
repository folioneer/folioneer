//! What keeps an account from being deleted (ACC-019B).

use std::collections::HashMap;

use super::account_archiving::end_of;
use super::AccountService;
use crate::context::account::domain::{Account, TransferToDelete};
use crate::context::account::error::AccountError;
use crate::core::logger::BACKEND;

impl AccountService {
    /// ACC-019B — refuses the deletion of an account that has transfers with another one.
    pub(crate) async fn ensure_no_transfer(&self, account_id: &str) -> Result<(), AccountError> {
        let transfers = self.transfers_to_delete(account_id).await?;
        if transfers.is_empty() {
            return Ok(());
        }
        Err(AccountError::AccountHasTransfers { transfers })
    }

    /// ACC-019B — the account's transfers with another one, the oldest first. A part left alone
    /// (TRF-041, TRF-075A) has no other account: it is not one of them.
    pub(crate) async fn transfers_to_delete(
        &self,
        account_id: &str,
    ) -> Result<Vec<TransferToDelete>, AccountError> {
        if !self.reaches(account_id).await? {
            return Ok(Vec::new());
        }
        let linked = self
            .transaction_repo
            .transfer_other_accounts(account_id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, account_id = %account_id, err = ?e, "transfers_to_delete: repository failure");
                AccountError::DatabaseError
            })?;
        if linked.is_empty() {
            return Ok(Vec::new());
        }
        let account = self.loaded(account_id).await?;
        let others: HashMap<String, Account> = self
            .get_all()
            .await?
            .into_iter()
            .map(|other| (other.id.clone(), other))
            .collect();
        let mut transfers: Vec<(String, TransferToDelete)> = linked
            .into_iter()
            .filter_map(|(transfer_id, other_id)| {
                let other = others.get(&other_id)?;
                let part = account.transfer_parts(&transfer_id).into_iter().next()?;
                let transfer = TransferToDelete {
                    date: part.date,
                    asset_id: part.asset_id.clone(),
                    end: end_of(&account, &transfer_id),
                    account_archived: account.archived,
                    other_account_id: other_id,
                    other_account_name: other.name.clone(),
                    other_account_archived: other.archived,
                    transfer_id,
                };
                Some((part.created_at.clone(), transfer))
            })
            .collect();
        transfers.sort_by(|(entered, a), (later, b)| (a.date, entered).cmp(&(b.date, later)));
        Ok(transfers
            .into_iter()
            .map(|(_, transfer)| transfer)
            .collect())
    }
}
