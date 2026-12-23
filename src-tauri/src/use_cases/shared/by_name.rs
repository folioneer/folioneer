//! What a text surface — the AI agent, the command line — asks by name, turned into what a use
//! case takes: the account's name into the account, no date into today (CLI-011). It holds no
//! business rule and calls no use case.

use std::sync::Arc;

use async_trait::async_trait;
use jiff::civil::Date;

use super::name_lookup::{find_account_by_name, NameLookupError};
use crate::context::account::{Account, AccountError, AccountServiceContract};

/// Why what was asked by name was not done. The words are the surface's.
#[derive(Debug, Clone, thiserror::Error)]
pub enum Refusal {
    /// A name found nothing, or more than one thing.
    #[error(transparent)]
    Name(#[from] NameLookupError),
    /// The rules of the account refused it.
    #[error(transparent)]
    Rule(#[from] AccountError),
}

/// The lookup by name the adapter reads through, and nothing else of the portfolio.
#[async_trait]
pub trait NameLookup: Send + Sync {
    /// CLI-011 — the one account `typed` names.
    async fn account_named(&self, typed: &str) -> Result<Account, NameLookupError>;
}

/// The lookup over the accounts of the portfolio.
pub struct PortfolioNames(pub Arc<dyn AccountServiceContract>);

#[async_trait]
impl NameLookup for PortfolioNames {
    async fn account_named(&self, typed: &str) -> Result<Account, NameLookupError> {
        find_account_by_name(&*self.0, typed).await
    }
}

/// An account asked by its name, on a date.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountAsked {
    /// The account's id.
    pub id: String,
    /// The account's name as stored.
    pub name: String,
    /// The account's currency.
    pub currency: String,
    /// The date typed, or today.
    pub date: Date,
}

/// The adapter every text surface enters a use case through.
pub struct ByName {
    names: Arc<dyn NameLookup>,
}

impl ByName {
    /// The adapter over `names`.
    pub fn new(names: Arc<dyn NameLookup>) -> Self {
        Self { names }
    }

    /// The account `typed` names, on `date` or else `today`.
    pub async fn account(
        &self,
        typed: &str,
        date: Option<Date>,
        today: Date,
    ) -> Result<AccountAsked, Refusal> {
        let account = self.names.account_named(typed).await?;
        Ok(AccountAsked {
            id: account.id,
            name: account.name,
            currency: account.currency,
            date: date.unwrap_or(today),
        })
    }
}

#[cfg(test)]
#[path = "by_name_tests.rs"]
mod tests;
