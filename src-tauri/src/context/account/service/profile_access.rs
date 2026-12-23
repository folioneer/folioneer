//! What the account service reaches: the accounts of the profile in use, and nothing of
//! another profile, unless the work serves every profile (PFL-051B, PFL-051C). Every account
//! and every transaction named by its id is read here.

use std::result::Result as StdResult;
use std::sync::Arc;

use super::load_account;
use crate::context::account::domain::{Account, ProfileSource, Transaction, TransferEnd};
use crate::context::account::{AccountError, AccountService};
use crate::core::logger::BACKEND;
use crate::shared::domain::profile_id::{default_profile_id, DEFAULT_PROFILE_ID};

fn unread(error: anyhow::Error) -> AccountError {
    tracing::error!(target: BACKEND, err = ?error, "the profiles could not be read");
    AccountError::DatabaseError
}

impl AccountService {
    /// PFL — attaches where the profiles are read; the application always does. Without it,
    /// the default profile is the only one.
    pub fn with_profiles(mut self, source: Arc<dyn ProfileSource>) -> Self {
        self.profiles = Some(source);
        self
    }

    /// PFL-012 / PFL-014 / AGT-100 — the identifier of the profile in use, or the one the
    /// current work is scoped to.
    pub async fn profile_in_use(&self) -> StdResult<String, AccountError> {
        match &self.profiles {
            Some(profiles) => profiles.profile_in_use().await.map_err(unread),
            None => Ok(default_profile_id()),
        }
    }

    /// PFL-021 — the profile a new account goes into: `given`, or the profile in use; one
    /// that does not exist is rejected.
    pub async fn profile_for_new_account(
        &self,
        given: Option<String>,
    ) -> StdResult<String, AccountError> {
        let profile_id = match given {
            Some(profile_id) => profile_id,
            None => self.profile_in_use().await?,
        };
        let exists = match &self.profiles {
            Some(profiles) => profiles.profile_exists(&profile_id).await.map_err(unread)?,
            None => profile_id == DEFAULT_PROFILE_ID,
        };
        if exists {
            Ok(profile_id)
        } else {
            Err(AccountError::ProfileNotFound { profile_id })
        }
    }

    /// Every account within reach: those of the profile in use, or of every profile
    /// (PFL-051C).
    pub async fn get_all(&self) -> StdResult<Vec<Account>, AccountError> {
        if self.reaches_every_profile() {
            return self.stored_accounts().await;
        }
        self.accounts_in_use().await
    }

    /// PFL-050 / PFL-051 — the accounts of the profile in use; an account whose profile is
    /// gone reads as the default profile's, as does the profile in use when it is gone
    /// (PFL-014).
    pub async fn accounts_in_use(&self) -> StdResult<Vec<Account>, AccountError> {
        let in_use = self.profile_in_use().await?;
        self.accounts_in_profile(&in_use).await
    }

    /// PFL-050 / PFL-055 — the accounts of one profile; an account whose profile is gone
    /// reads as the default profile's.
    pub async fn accounts_in_profile(
        &self,
        profile_id: &str,
    ) -> StdResult<Vec<Account>, AccountError> {
        let mut accounts = self.stored_accounts().await?;
        accounts.retain(|account| account.profile_id == profile_id);
        Ok(accounts)
    }

    /// The account with this id; none when it is unknown or another profile's (PFL-051B).
    pub async fn get_by_id(&self, id: &str) -> StdResult<Option<Account>, AccountError> {
        match self.stored_account(id).await? {
            Some(account) if self.within_reach(&account).await? => Ok(Some(account)),
            _ => Ok(None),
        }
    }

    /// The transaction with this id; none when it is unknown or of another profile's account
    /// (PFL-051B).
    pub async fn get_transaction_by_id(
        &self,
        id: &str,
    ) -> StdResult<Option<Transaction>, AccountError> {
        let stored = self.transaction_repo.get_by_id(id).await.map_err(|e| {
            tracing::error!(target: BACKEND, transaction_id = %id, err = ?e, "get_transaction_by_id: repository failure");
            AccountError::DatabaseError
        })?;
        match stored {
            Some(transaction) if self.reaches(&transaction.account_id).await? => {
                Ok(Some(transaction))
            }
            _ => Ok(None),
        }
    }

    /// PFL-051B — whether an account has this id within reach. What is read of an account by
    /// its id alone asks it first, and answers as it does for an account that does not exist.
    pub(super) async fn reaches(&self, account_id: &str) -> StdResult<bool, AccountError> {
        Ok(self.get_by_id(account_id).await?.is_some())
    }

    /// The account with this id, its holdings and transactions; not found when it is unknown
    /// or another profile's (PFL-051B).
    pub(super) async fn loaded(&self, account_id: &str) -> StdResult<Account, AccountError> {
        let account = load_account(&*self.account_repo, account_id).await?;
        if self.within_reach(&account).await? {
            Ok(account)
        } else {
            Err(AccountError::AccountNotFound {
                account_id: account_id.to_string(),
            })
        }
    }

    /// ACC-061 — `loaded`, to write in it: an archived account is refused.
    pub(super) async fn loaded_to_write(
        &self,
        account_id: &str,
    ) -> StdResult<Account, AccountError> {
        let account = self.loaded(account_id).await?;
        account.ensure_not_archived()?;
        Ok(account)
    }

    /// ACC-061A — both accounts of a transfer, loaded to write in them: the sending one is
    /// named when both are archived.
    pub(super) async fn loaded_transfer_ends(
        &self,
        from_account_id: &str,
        to_account_id: &str,
    ) -> StdResult<(Account, Account), AccountError> {
        let sending = self.loaded(from_account_id).await?;
        sending.ensure_not_archived_at(TransferEnd::Sending)?;
        let receiving = self.loaded(to_account_id).await?;
        receiving.ensure_not_archived_at(TransferEnd::Receiving)?;
        Ok((sending, receiving))
    }

    /// The account with this id, whatever its profile. Besides `get_by_id`, only the check of a
    /// move reads it.
    pub(super) async fn stored_account(
        &self,
        id: &str,
    ) -> StdResult<Option<Account>, AccountError> {
        self.account_repo.get_by_id(id).await.map_err(|e| {
            tracing::error!(target: BACKEND, account_id = %id, err = ?e, "get_by_id: repository failure");
            AccountError::DatabaseError
        })
    }

    async fn stored_accounts(&self) -> StdResult<Vec<Account>, AccountError> {
        self.account_repo.get_all().await.map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "get_all: repository failure");
            AccountError::DatabaseError
        })
    }

    fn reaches_every_profile(&self) -> bool {
        self.profiles
            .as_ref()
            .is_some_and(|profiles| profiles.reaches_every_profile())
    }

    async fn within_reach(&self, account: &Account) -> StdResult<bool, AccountError> {
        Ok(self.reaches_every_profile() || account.profile_id == self.profile_in_use().await?)
    }
}

#[cfg(test)]
#[path = "profile_access_tests.rs"]
mod tests;
