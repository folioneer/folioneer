//! The accounts for the AI agent and the command line (AGT-040, AGT-110, AGT-111, CLI-018): what
//! `api.rs` is to the window.

use jiff::civil::Date;

use super::{Account, AccountError, AccountService};

/// AGT-040, CLI-018 — the accounts by name, archived or not.
pub async fn accounts_by_name(accounts: &AccountService) -> Result<Vec<Account>, AccountError> {
    accounts.get_all_by_name().await
}

/// The account of this id, or none.
pub async fn account_by_id(
    accounts: &AccountService,
    account_id: &str,
) -> Result<Option<Account>, AccountError> {
    accounts.get_by_id(account_id).await
}

/// ACC-041 — the country of an account that has none of its own.
pub async fn country_of_the_portfolio(accounts: &AccountService) -> Result<String, AccountError> {
    accounts.portfolio_country().await
}

/// AGT-100 — the profile in use.
pub async fn profile_worked_in(accounts: &AccountService) -> Result<String, AccountError> {
    accounts.profile_in_use().await
}

/// AGT-110 — refused when the account still holds something, as its archiving is (ACC-060).
pub async fn ensure_account_archivable(
    accounts: &AccountService,
    account_id: &str,
) -> Result<(), AccountError> {
    accounts.ensure_archivable(account_id).await
}

/// AGT-111 — the date of the account's latest transaction, or none.
pub async fn latest_transaction_date(
    accounts: &AccountService,
    account_id: &str,
) -> Result<Option<Date>, AccountError> {
    let transactions = accounts
        .get_all_transactions_for_account(account_id)
        .await?;
    Ok(transactions.iter().map(|recorded| recorded.date).max())
}

/// AGT-111 — archives the account, or unarchives it when `archive` is false.
pub async fn archive_or_unarchive(
    accounts: &AccountService,
    account_id: &str,
    archive: bool,
) -> Result<Account, AccountError> {
    if archive {
        accounts.archive(account_id).await
    } else {
        accounts.unarchive(account_id).await
    }
}
