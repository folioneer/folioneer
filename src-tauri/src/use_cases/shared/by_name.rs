//! What the AI agent and the command line ask by name, turned into what a use
//! case takes: the names of the account and the asset into both, no date into today (CLI-011). It holds no
//! business rule and calls no use case.

use std::sync::Arc;

use crate::context::account::EntryDate;
use async_trait::async_trait;
use jiff::civil::Date;

use super::name_lookup::{find_account_by_name, find_by_name, NameLookupError, NamedTarget};
use crate::context::account::{Account, AccountError, AccountService};
use crate::context::asset::AssetServiceContract;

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

    /// CLI-011 — the one account and the one asset, never cash, that were typed.
    async fn holding_named(
        &self,
        account: &str,
        asset: &str,
    ) -> Result<NamedTarget, NameLookupError>;
}

/// The lookup over the accounts and the assets of the portfolio.
pub struct PortfolioNames {
    /// The accounts looked up.
    pub accounts: Arc<AccountService>,
    /// The assets looked up.
    pub assets: Arc<dyn AssetServiceContract>,
}

#[async_trait]
impl NameLookup for PortfolioNames {
    async fn account_named(&self, typed: &str) -> Result<Account, NameLookupError> {
        find_account_by_name(&self.accounts, typed).await
    }

    async fn holding_named(
        &self,
        account: &str,
        asset: &str,
    ) -> Result<NamedTarget, NameLookupError> {
        find_by_name(&self.accounts, &*self.assets, account, asset).await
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
    pub date: EntryDate,
}

/// An asset asked by its name in an account asked by its own, on a date.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HoldingAsked {
    /// The account, and the date.
    pub account: AccountAsked,
    /// The asset's id.
    pub asset_id: String,
    /// The asset's reference.
    pub asset_reference: String,
}

/// The adapter the agent and the command line enter a use case through.
pub struct ByName {
    names: Arc<dyn NameLookup>,
}

impl ByName {
    /// The adapter over `names`.
    pub fn new(names: Arc<dyn NameLookup>) -> Self {
        Self { names }
    }

    /// The account `typed` names.
    pub async fn account_named(&self, typed: &str) -> Result<Account, Refusal> {
        Ok(self.names.account_named(typed).await?)
    }

    /// The asset `asset` names in the account `account` names.
    pub async fn holding_named(&self, account: &str, asset: &str) -> Result<NamedTarget, Refusal> {
        Ok(self.names.holding_named(account, asset).await?)
    }

    /// The account `typed` names, on `date` or else `today`.
    pub async fn account(
        &self,
        typed: &str,
        date: Option<Date>,
        today: Date,
    ) -> Result<AccountAsked, Refusal> {
        let account = self.account_named(typed).await?;
        Ok(AccountAsked {
            id: account.id,
            name: account.name,
            currency: account.currency,
            date: EntryDate::new(date.unwrap_or(today), today),
        })
    }

    /// The asset `asset` names in the account `account` names, on `date` or else `today`.
    pub async fn holding(
        &self,
        account: &str,
        asset: &str,
        date: Option<Date>,
        today: Date,
    ) -> Result<HoldingAsked, Refusal> {
        let found = self.holding_named(account, asset).await?;
        Ok(HoldingAsked {
            account: AccountAsked {
                id: found.account_id,
                name: found.account_name,
                currency: found.currency,
                date: EntryDate::new(date.unwrap_or(today), today),
            },
            asset_id: found.asset_id,
            asset_reference: found.asset_reference,
        })
    }
}

#[cfg(test)]
#[path = "by_name_tests.rs"]
mod tests;
