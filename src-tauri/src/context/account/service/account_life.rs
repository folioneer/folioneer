//! An account created, changed, moved to another profile and deleted (ACC, CBM-030, PFL-031).

use super::{save_accounts, AccountService, UNSET_PORTFOLIO_COUNTRY};
use crate::context::account::domain::{
    implied_cost_basis, Account, AccountRepository, AgentRecording, CostBasisMethod,
    ImpliedCostBasis,
};
use crate::context::account::error::{to_holding_tx_error, AccountError};
use crate::core::logger::BACKEND;
use crate::shared::domain::name::same_name;
use crate::shared::domain::profile_id::default_profile_id;
use crate::shared::infrastructure::uow::UnitOfWork;
use tracing::info;

impl AccountService {
    /// Creates a new account. Only tests call this and `create_classified`, to set up the
    /// account they need; the application creates one with its cash line (`create_in`).
    pub async fn create(
        &self,
        name: String,
        bank_name: String,
        currency: String,
        management_fees_enabled: bool,
    ) -> Result<Account, AccountError> {
        let portfolio_country = self.portfolio_country().await?;
        let account = Account::new(name, bank_name, currency, management_fees_enabled)?
            .with_implied_cost_basis(&portfolio_country);
        self.create_account(account).await
    }

    /// ACC-041 — creates a new account with its country and wrapper, both optional.
    // The account's own fields, one argument each as `create`/`update` take them, plus
    // its country and wrapper (ACC-041).
    #[allow(clippy::too_many_arguments)]
    pub async fn create_classified(
        &self,
        name: String,
        bank_name: String,
        currency: String,
        management_fees_enabled: bool,
        country: Option<String>,
        wrapper: Option<String>,
    ) -> Result<Account, AccountError> {
        let portfolio_country = self.portfolio_country().await?;
        let account = Account::new(name, bank_name, currency, management_fees_enabled)?
            .classified(country, wrapper, None)?
            .with_implied_cost_basis(&portfolio_country);
        self.create_account(account).await
    }

    /// ACC-003 — stores a valid new account whose name no other account has.
    async fn create_account(&self, account: Account) -> Result<Account, AccountError> {
        if let Some(clashing) =
            find_account_by_name(&*self.account_repo, &account.name, &account.profile_id).await?
        {
            return Err(clashing.name_taken());
        }
        info!(target: BACKEND, account_id = %account.id, name = %account.name, "creating account");
        let created = self.account_repo.create(account).await.map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "create: repository failure");
            AccountError::DatabaseError
        })?;
        self.emit_account_updated();
        Ok(created)
    }

    /// ACC-025 — stores the valid new `account` with its 0-balance Cash Holding (CSH-012) and,
    /// when an agent created it, its mark (AGT-069), inside `unit` (ADR-006): the account
    /// exists with its cash line or not at all. Its name is checked first (ACC-003). Nothing
    /// is published — the caller commits, then calls `notify_account_updated`.
    pub async fn create_in(
        &self,
        unit: &mut UnitOfWork,
        mut account: Account,
        mark: Option<AgentRecording>,
    ) -> Result<Account, AccountError> {
        let clashing = self
            .account_repo
            .find_by_name_in(unit, &account.name, &account.profile_id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, name = %account.name, err = ?e, "find_by_name: repository failure");
                AccountError::DatabaseError
            })?;
        if let Some(clashing) = clashing {
            return Err(clashing.name_taken());
        }
        info!(target: BACKEND, account_id = %account.id, name = %account.name, by_agent = mark.is_some(), "creating account");
        account.seed_cash_holding();
        self.account_repo
            .create_in(unit, &mut account, mark)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "create_in: repository failure");
                AccountError::DatabaseError
            })?;
        Ok(account)
    }

    /// Publishes `AccountUpdated` for writes a unit of work committed (ADR-006).
    pub fn notify_account_updated(&self) {
        self.emit_account_updated();
    }

    /// Updates an existing account; its country and wrapper (ACC-041) and its cost basis
    /// method (CBM-030) stay as they are.
    pub async fn update(
        &self,
        id: String,
        name: String,
        bank_name: String,
        currency: String,
        management_fees_enabled: bool,
    ) -> Result<Account, AccountError> {
        let account = Account::with_id(id, name, bank_name, currency, management_fees_enabled)?;
        let account = match self.get_by_id(&account.id).await? {
            Some(current) => account
                .with_stored_classification(current.country, current.wrapper)
                .with_cost_basis_method(current.cost_basis_method)
                .with_profile(current.profile_id)
                .with_holder(current.holder),
            None => account,
        };
        self.update_account(account).await
    }

    /// CBM-014 — the method an account of `country` in `wrapper` would start with, and the
    /// country it comes from; reading it changes nothing and cannot fail: a portfolio's country
    /// that cannot be read (logged) is the one never set, France (ACC-041A).
    pub async fn implied_cost_basis(
        &self,
        country: Option<&str>,
        wrapper: Option<&str>,
    ) -> ImpliedCostBasis {
        let portfolio_country = self
            .portfolio_country()
            .await
            .unwrap_or_else(|_| UNSET_PORTFOLIO_COUNTRY.to_string());
        implied_cost_basis(country, wrapper, &portfolio_country)
    }

    /// PFL-031 / PFL-033 — moves the account into `profile_id` with its whole history: the
    /// destination must not hold an account of its name (PFL-022), nor may a transfer link it
    /// to an account left in another profile. The profile's existence is the caller's check.
    pub async fn move_to_profile(
        &self,
        account_id: &str,
        profile_id: &str,
    ) -> Result<Account, AccountError> {
        let account = self.loaded_to_write(account_id).await?;
        if account.profile_id == profile_id {
            return Ok(account);
        }
        if let Some(clashing) =
            find_account_by_name(&*self.account_repo, &account.name, profile_id).await?
        {
            return Err(clashing.name_taken());
        }
        let transfers: std::collections::BTreeSet<&str> = account
            .transactions
            .iter()
            .filter_map(|t| t.transfer_id.as_deref())
            .collect();
        for transfer_id in transfers {
            let holders = self
                .account_repo
                .transfer_accounts(transfer_id)
                .await
                .map_err(|e| {
                    tracing::error!(target: BACKEND, transfer_id = %transfer_id, err = ?e, "move_to_profile: repository failure");
                    AccountError::DatabaseError
                })?;
            for holder in holders.iter().filter(|holder| **holder != account.id) {
                // Read where it is stored: it holds the move back even once another profile is
                // chosen.
                let other = self.stored_account(holder).await?;
                if other.is_some_and(|other| other.profile_id != profile_id) {
                    return Err(AccountError::TransferAcrossProfiles);
                }
            }
        }
        let moved = Account::with_id(
            account.id,
            account.name,
            account.bank_name,
            account.currency,
            account.management_fees_enabled,
        )?
        .with_stored_classification(account.country, account.wrapper)
        .with_cost_basis_method(account.cost_basis_method)
        .with_profile(profile_id.to_string())
        .with_holder(account.holder);
        let updated = self.account_repo.update(moved).await.map_err(|e| {
            tracing::error!(target: BACKEND, account_id = %account_id, err = ?e, "move_to_profile: repository failure");
            AccountError::DatabaseError
        })?;
        self.emit_account_updated();
        Ok(updated)
    }

    /// CBM-030 / CBM-031 — puts the account on `method`: its holdings replayed, its sales'
    /// and write-offs re-realized and the transfers in its transfers out feed re-costed
    /// (TRF-025), saved together. An unknown account is rejected.
    pub async fn change_cost_basis_method(
        &self,
        account_id: &str,
        method: CostBasisMethod,
    ) -> Result<Account, AccountError> {
        let mut account = self.loaded_to_write(account_id).await?;
        if account.cost_basis_method == method {
            return Ok(account);
        }
        account
            .change_cost_basis_method(method)
            .map_err(to_holding_tx_error)?;
        save_accounts(&*self.account_repo, &mut [&mut account]).await?;
        self.emit_account_updated();
        self.emit_transaction_updated();
        Ok(account)
    }

    /// ACC-041 — updates an existing account, its country and wrapper included.
    // The account's own fields, one argument each as `create`/`update` take them, plus
    // its country and wrapper (ACC-041).
    #[allow(clippy::too_many_arguments)]
    pub async fn update_classified(
        &self,
        id: String,
        name: String,
        bank_name: String,
        currency: String,
        management_fees_enabled: bool,
        country: Option<String>,
        wrapper: Option<String>,
    ) -> Result<Account, AccountError> {
        // ACC-043 — read apart from the write: the worst case of another process writing in
        // between keeps the wrapper it set, which ACC-040 allows anyway.
        let stored = self.get_by_id(&id).await?;
        // ACC-061 — said before what is wrong with the new values.
        if let Some(stored) = &stored {
            stored.ensure_not_archived()?;
        }
        let stored_wrapper = stored.as_ref().and_then(|stored| stored.wrapper.clone());
        // CBM-030 / PFL-031 / ACC-050 — the method, the profile and the holder change only
        // through their own actions.
        let (method, profile_id, holder) = stored
            .map(|stored| (stored.cost_basis_method, stored.profile_id, stored.holder))
            .unwrap_or_else(|| (CostBasisMethod::default(), default_profile_id(), None));
        let account = Account::with_id(id, name, bank_name, currency, management_fees_enabled)?
            .classified(country, wrapper, stored_wrapper.as_deref())?
            .with_cost_basis_method(method)
            .with_profile(profile_id)
            .with_holder(holder);
        self.update_account(account).await
    }

    /// ACC-003 — stores a valid account under its id, refusing a rename into another
    /// account's name and a change of its currency (ACC-002A).
    async fn update_account(&self, account: Account) -> Result<Account, AccountError> {
        let current = self.get_by_id(&account.id).await?.ok_or_else(|| {
            let account_id = account.id.clone();
            AccountError::AccountNotFound { account_id }
        })?;
        current.ensure_not_archived()?;
        account.keeps_currency_of(&current)?;
        // ACC-003 — a rename into another account's name is rejected. A stored name that
        // already clashes is accepted unchanged, so its account stays editable: two names an
        // accented capital alone told apart could be stored before the comparison folded it.
        let name_changes = !same_name(&current.name, &account.name);
        if name_changes {
            if let Some(existing) =
                find_account_by_name(&*self.account_repo, &account.name, &account.profile_id)
                    .await?
            {
                if existing.id != account.id {
                    return Err(existing.name_taken());
                }
            }
        }
        info!(target: BACKEND, account_id = %account.id, name = %account.name, "updating account");
        let updated = self.account_repo.update(account).await.map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "update: repository failure");
            AccountError::DatabaseError
        })?;
        self.emit_account_updated();
        Ok(updated)
    }

    /// ACC-050 — puts the account in `holder`'s name, trimmed; an empty one clears it. The same
    /// holder changes nothing; no figure moves (ACC-052).
    pub async fn set_holder(
        &self,
        account_id: &str,
        holder: Option<String>,
    ) -> Result<Account, AccountError> {
        let account =
            self.get_by_id(account_id)
                .await?
                .ok_or_else(|| AccountError::AccountNotFound {
                    account_id: account_id.to_string(),
                })?;
        account.ensure_not_archived()?;
        let current = account.holder.clone();
        let account = account.with_holder(holder);
        if account.holder == current {
            return Ok(account);
        }
        let updated = self.account_repo.update(account).await.map_err(|e| {
            tracing::error!(target: BACKEND, account_id = %account_id, err = ?e, "set_holder: repository failure");
            AccountError::DatabaseError
        })?;
        self.emit_account_updated();
        Ok(updated)
    }

    /// Permanently deletes an account with its holdings and transactions (ACC-005, ACC-006).
    ///
    /// ACC-006A — the transactions are removed through their own repository first. All of it
    /// is written inside `unit` (ADR-006): the caller, which deletes what other services keep
    /// of the account in it, commits, then notifies.
    pub async fn delete_in(&self, unit: &mut UnitOfWork, id: &str) -> Result<(), AccountError> {
        info!(target: BACKEND, account_id = %id, "deleting account");
        self.transaction_repo.delete_all_of_account_in(unit, id).await.map_err(|e| {
            tracing::error!(target: BACKEND, account_id = %id, err = ?e, "delete: transactions' removal failure");
            AccountError::DatabaseError
        })?;
        self.account_repo.delete_in(unit, id).await.map_err(|e| {
            tracing::error!(target: BACKEND, account_id = %id, err = ?e, "delete: repository failure");
            AccountError::DatabaseError
        })
    }
}

/// CRUD-family parallel to the load/save helpers above. Wraps the
/// `find_by_name` uniqueness pre-check used by `create` and `update`,
/// translating any repository failure into
/// `AccountError::DatabaseError`.
///
/// Unlike `load_account`, `Ok(None)` is the **success** path here (the name
/// is available); the caller decides what to do with `Some(existing)`.
async fn find_account_by_name(
    repo: &dyn AccountRepository,
    name: &str,
    profile_id: &str,
) -> Result<Option<Account>, AccountError> {
    repo.find_by_name(name, profile_id).await.map_err(|e| {
        tracing::error!(target: BACKEND, name = %name, err = ?e, "find_by_name: repository failure");
        AccountError::DatabaseError
    })
}

#[cfg(test)]
#[path = "account_life_tests.rs"]
mod tests;
