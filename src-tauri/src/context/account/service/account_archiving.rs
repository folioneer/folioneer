//! An emptied account archived and unarchived (ACC-060 to ACC-063B), and the refusal of every
//! write in an archived one (ACC-061), where the account is loaded to be written.

use super::{save_error, AccountService};
use crate::context::account::domain::{Account, TransactionType, TransferEnd};
use crate::context::account::error::AccountError;
use crate::core::logger::BACKEND;
use tracing::info;

impl AccountService {
    /// ACC-060 / ACC-063A — archives an account holding no asset and no cash; one already
    /// archived changes nothing and signals nothing.
    pub async fn archive(&self, account_id: &str) -> Result<Account, AccountError> {
        let account = self.loaded(account_id).await?;
        if account.archived {
            return Ok(account);
        }
        account.ensure_empty()?;
        info!(target: BACKEND, account_id = %account_id, "archiving account");
        if !self
            .account_repo
            .archive_if_empty(account_id)
            .await
            .map_err(|e| save_error("archive", e))?
        {
            return Err(AccountError::AccountNotEmpty);
        }
        self.emit_account_updated();
        Ok(account.with_archived(true))
    }

    /// ACC-060 — whether `archive` would take the account as it is now: refused as it refuses,
    /// and nothing is written.
    pub async fn ensure_archivable(&self, account_id: &str) -> Result<(), AccountError> {
        self.loaded(account_id).await?.ensure_empty()
    }

    /// ACC-063 / ACC-063A — unarchives an account; one not archived changes nothing and
    /// signals nothing.
    pub async fn unarchive(&self, account_id: &str) -> Result<Account, AccountError> {
        let account = self.loaded(account_id).await?;
        if !account.archived {
            return Ok(account);
        }
        info!(target: BACKEND, account_id = %account_id, "unarchiving account");
        self.account_repo
            .unarchive(account_id)
            .await
            .map_err(|e| save_error("unarchive", e))?;
        self.emit_account_updated();
        Ok(account.with_archived(false))
    }

    /// ACC-061 — refuses a write in an archived account before any other rule is read; an
    /// unknown account is the write's own refusal.
    pub async fn ensure_not_archived(&self, account_id: &str) -> Result<(), AccountError> {
        match self.get_by_id(account_id).await? {
            Some(account) => account.ensure_not_archived(),
            None => Ok(()),
        }
    }

    /// ACC-061A — refuses a transfer with an archived account at either end, the sending one
    /// named first; an unknown account is the transfer's own refusal.
    pub async fn ensure_transfer_ends_not_archived(
        &self,
        from_account_id: &str,
        to_account_id: &str,
    ) -> Result<(), AccountError> {
        for (account_id, end) in [
            (from_account_id, TransferEnd::Sending),
            (to_account_id, TransferEnd::Receiving),
        ] {
            if let Some(account) = self.get_by_id(account_id).await? {
                account.ensure_not_archived_at(end)?;
            }
        }
        Ok(())
    }
}

/// ACC-061A — the end of the transfer `transfer_id` the account is at.
pub(super) fn end_of(account: &Account, transfer_id: &str) -> TransferEnd {
    let receives = account
        .transfer_parts(transfer_id)
        .iter()
        .any(|part| part.transaction_type == TransactionType::TransferIn);
    if receives {
        TransferEnd::Receiving
    } else {
        TransferEnd::Sending
    }
}
