//! Reads the first steps (FST-010 to FST-022): never stored, read again each time (FST-020).

use std::sync::Arc;

use async_trait::async_trait;
use serde::Serialize;
use specta::Type;

use crate::context::account::AccountServiceContract;
use crate::context::asset::AssetServiceContract;
use crate::core::logger::BACKEND;
use crate::core::PortfolioStore;

/// FST-010 — the steps a new portfolio goes through, each done or not.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct FirstSteps {
    /// FST-011 — the profile in use holds an account.
    pub account: bool,
    /// FST-012 — one of the profile in use's accounts holds a transaction.
    pub holdings: bool,
    /// FST-013 — an External provider is chosen on this computer, or an asset has a recorded
    /// price.
    pub prices: bool,
    /// FST-014 — the portfolio was saved to a backup file, or restored from one.
    pub backup: bool,
}

/// Whether an External provider is chosen on this computer (MKT-214).
pub type ProviderChosen = Arc<dyn Fn() -> bool + Send + Sync>;

/// FST-014 — what the portfolio keeps of its backups.
#[cfg_attr(test, mockall::automock)]
#[async_trait]
pub trait BackupsKept: Send + Sync {
    /// Whether the portfolio was saved to a backup, or restored from one.
    async fn was_backed_up(&self) -> anyhow::Result<bool>;
}

#[async_trait]
impl BackupsKept for PortfolioStore {
    async fn was_backed_up(&self) -> anyhow::Result<bool> {
        PortfolioStore::was_backed_up(self).await
    }
}

/// Cross-context read over the user's accounts, the assets' prices and the provider choice.
pub struct FirstStepsUseCase {
    account_service: Arc<dyn AccountServiceContract>,
    asset_service: Arc<dyn AssetServiceContract>,
    provider_chosen: ProviderChosen,
    backups: Arc<dyn BackupsKept>,
}

impl FirstStepsUseCase {
    /// Creates the use case over the user's portfolio, never the demo's (FST-021).
    pub fn new(
        account_service: Arc<dyn AccountServiceContract>,
        asset_service: Arc<dyn AssetServiceContract>,
        provider_chosen: ProviderChosen,
        backups: Arc<dyn BackupsKept>,
    ) -> Self {
        Self {
            account_service,
            asset_service,
            provider_chosen,
            backups,
        }
    }

    /// FST-010 — every step as the portfolio stands; a part that cannot be read is not met,
    /// and the others are reported as they are (FST-022).
    pub async fn read(&self) -> FirstSteps {
        let accounts = match self.account_service.accounts_in_use().await {
            Ok(accounts) => accounts,
            Err(e) => {
                tracing::error!(target: BACKEND, err = ?e, "first_steps: listing the accounts failed");
                Vec::new()
            }
        };
        let mut holdings = false;
        for account in &accounts {
            match self
                .account_service
                .get_all_transactions_for_account(&account.id)
                .await
            {
                Ok(transactions) if !transactions.is_empty() => {
                    holdings = true;
                    break;
                }
                Ok(_) => {}
                Err(e) => {
                    tracing::error!(target: BACKEND, account_id = %account.id, err = ?e, "first_steps: reading an account's transactions failed");
                }
            }
        }
        FirstSteps {
            account: !accounts.is_empty(),
            holdings,
            prices: (self.provider_chosen)() || self.a_price_is_recorded().await,
            backup: self.a_backup_was_saved().await,
        }
    }

    /// FST-014 — whether the portfolio was saved to a backup, or restored from one.
    async fn a_backup_was_saved(&self) -> bool {
        self.backups.was_backed_up().await.unwrap_or_else(|e| {
            tracing::error!(target: BACKEND, err = ?e, "first_steps: whether a backup was saved could not be read");
            false
        })
    }

    /// FST-013 — whether an asset of the portfolio has a recorded price, whatever recorded it.
    async fn a_price_is_recorded(&self) -> bool {
        let assets = match self.asset_service.get_non_cash_assets().await {
            Ok(assets) => assets,
            Err(e) => {
                tracing::error!(target: BACKEND, err = ?e, "first_steps: listing the assets failed");
                return false;
            }
        };
        for asset in &assets {
            match self.asset_service.get_latest_price(&asset.id).await {
                Ok(Some(_)) => return true,
                Ok(None) => {}
                Err(e) => {
                    tracing::error!(target: BACKEND, asset_id = %asset.id, err = ?e, "first_steps: reading an asset's price failed");
                }
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::account::{
        Account, AccountError, MockAccountServiceContract, Transaction, TransactionType,
    };
    use crate::context::asset::{
        Asset, AssetCategory, AssetClass, AssetError, AssetKind, AssetPrice, AssetPriceSource,
        MockAssetServiceContract, SYSTEM_CATEGORY_ID,
    };
    use crate::shared::domain::iso_date::day;
    use crate::shared::domain::quantity::from_surface;

    fn account(id: &str) -> Account {
        Account::restore(
            id.to_string(),
            id.to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
    }

    fn deposit(account_id: &str) -> Transaction {
        Transaction::restore(
            format!("tx-{account_id}"),
            account_id.to_string(),
            "cash-eur".to_string(),
            TransactionType::Deposit,
            day("2026-12-01"),
            from_surface(500_000_000),
            1_000_000,
            500_000_000,
            0,
            500_000_000,
            None,
            None,
            "2026-12-01T10:00:00".to_string(),
        )
    }

    fn asset(id: &str) -> Asset {
        Asset::restore(
            id.to_string(),
            AssetKind::Custom,
            id.to_string(),
            AssetClass::Stocks,
            AssetCategory::from_storage(
                SYSTEM_CATEGORY_ID.to_string(),
                "generic.uncategorized".to_string(),
            ),
            "EUR".to_string(),
            4,
            id.to_string(),
            None,
            false,
            None,
            false,
            false,
        )
    }

    /// The accounts of the profile in use, each with its transactions (`None`: unreadable).
    fn accounts(held: Vec<(&'static str, Option<usize>)>) -> MockAccountServiceContract {
        let mut service = MockAccountServiceContract::new();
        let listed: Vec<Account> = held.iter().map(|(id, _)| account(id)).collect();
        service
            .expect_accounts_in_use()
            .returning(move || Ok(listed.clone()));
        service
            .expect_get_all_transactions_for_account()
            .returning(
                move |id| match held.iter().find(|(held_id, _)| *held_id == id) {
                    Some((_, Some(count))) => Ok((0..*count).map(|_| deposit(id)).collect()),
                    _ => Err(AccountError::DatabaseError),
                },
            );
        service
    }

    /// The portfolio's assets, each with a recorded price or not (`None`: unreadable).
    fn assets(priced: Vec<(&'static str, Option<bool>)>) -> MockAssetServiceContract {
        let mut service = MockAssetServiceContract::new();
        let listed: Vec<Asset> = priced.iter().map(|(id, _)| asset(id)).collect();
        service
            .expect_get_non_cash_assets()
            .returning(move || Ok(listed.clone()));
        service.expect_get_latest_price().returning(move |id| {
            match priced.iter().find(|(priced_id, _)| *priced_id == id) {
                Some((_, Some(true))) => Ok(Some(AssetPrice::restore(
                    id.to_string(),
                    "2026-12-01".to_string(),
                    42_000_000,
                    AssetPriceSource::Manual,
                ))),
                Some((_, Some(false))) => Ok(None),
                _ => Err(anyhow::anyhow!("unreadable")),
            }
        });
        service
    }

    fn read_with(
        accounts: MockAccountServiceContract,
        assets: MockAssetServiceContract,
        chosen: bool,
    ) -> FirstStepsUseCase {
        with_backup(accounts, assets, chosen, Some(false))
    }

    /// `saved`: whether a backup was (`None`: unreadable).
    fn with_backup(
        accounts: MockAccountServiceContract,
        assets: MockAssetServiceContract,
        chosen: bool,
        saved: Option<bool>,
    ) -> FirstStepsUseCase {
        let mut backups = MockBackupsKept::new();
        backups
            .expect_was_backed_up()
            .returning(move || saved.ok_or_else(|| anyhow::anyhow!("unreadable")));
        FirstStepsUseCase::new(
            Arc::new(accounts),
            Arc::new(assets),
            Arc::new(move || chosen),
            Arc::new(backups),
        )
    }

    // FST-014, FST-022 — done once the portfolio says a backup was saved; not done when that
    // cannot be read.
    #[tokio::test]
    async fn fst_014_a_saved_backup_is_done() {
        for (saved, done) in [(Some(true), true), (Some(false), false), (None, false)] {
            let steps = with_backup(accounts(vec![]), assets(vec![]), false, saved)
                .read()
                .await;
            assert_eq!(steps.backup, done, "{saved:?}");
        }
    }

    // FST-011-E1 — a new portfolio: nothing done.
    #[tokio::test]
    async fn fst_011_e1_a_new_portfolio_has_no_step_done() {
        let steps = read_with(accounts(vec![]), assets(vec![]), false)
            .read()
            .await;
        assert_eq!(
            steps,
            FirstSteps {
                account: false,
                holdings: false,
                prices: false,
                backup: false,
            }
        );
    }

    // FST-011, FST-012-E2 — an account, then a deposit in it: both steps done.
    #[tokio::test]
    async fn fst_012_e2_a_deposit_brings_the_holdings_in() {
        let empty = read_with(accounts(vec![("pea", Some(0))]), assets(vec![]), false)
            .read()
            .await;
        assert!(empty.account);
        assert!(!empty.holdings);

        let funded = read_with(
            accounts(vec![("pea", Some(0)), ("cto", Some(1))]),
            assets(vec![]),
            false,
        )
        .read()
        .await;
        assert!(funded.account);
        assert!(funded.holdings);
    }

    // FST-013-E1 — a price source chosen, no price yet: done.
    #[tokio::test]
    async fn fst_013_e1_a_chosen_price_source_gets_prices() {
        let steps = read_with(accounts(vec![]), assets(vec![("etf", Some(false))]), true)
            .read()
            .await;
        assert!(steps.prices);
    }

    // FST-013-E2 — the source off, a price recorded: done; none recorded: not done.
    #[tokio::test]
    async fn fst_013_e2_a_recorded_price_gets_prices() {
        let priced = read_with(
            accounts(vec![]),
            assets(vec![("etf", Some(false)), ("bond", Some(true))]),
            false,
        )
        .read()
        .await;
        assert!(priced.prices);
        let unpriced = read_with(accounts(vec![]), assets(vec![("etf", Some(false))]), false)
            .read()
            .await;
        assert!(!unpriced.prices);
    }

    // FST-022, FST-022-E1 — what cannot be read is not met; what can is reported as it is.
    #[tokio::test]
    async fn fst_022_a_part_that_cannot_be_read_is_not_met() {
        let steps = read_with(
            accounts(vec![("broken", None), ("pea", Some(1))]),
            assets(vec![("broken", None), ("etf", Some(true))]),
            false,
        )
        .read()
        .await;
        assert!(steps.account);
        assert!(steps.holdings);
        assert!(steps.prices);

        let mut unlisted_accounts = MockAccountServiceContract::new();
        unlisted_accounts
            .expect_accounts_in_use()
            .returning(|| Err(AccountError::DatabaseError));
        let mut unlisted_assets = MockAssetServiceContract::new();
        unlisted_assets
            .expect_get_non_cash_assets()
            .returning(|| Err(AssetError::DatabaseError));
        let unread = read_with(unlisted_accounts, unlisted_assets, false)
            .read()
            .await;
        assert_eq!(
            unread,
            FirstSteps {
                account: false,
                holdings: false,
                prices: false,
                backup: false,
            }
        );
    }
}
