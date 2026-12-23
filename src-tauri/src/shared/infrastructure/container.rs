//! Composition root for the service layer: boxes the SQLite repositories into
//! their owning application services so every process entry point (Tauri app,
//! headless scheduled fetch) shares one wiring path.

use crate::shared::infrastructure::uow::{SqliteTransactionManager, TransactionManager};
use std::sync::Arc;

use sqlx::{Pool, Sqlite};

use crate::context::account::{
    AccountService, HoldingNoteService, PortfolioCountrySource, ProfileSource, SplitMarkService,
    SqliteAccountRepository, SqliteHoldingNoteRepository, SqliteHoldingRepository,
    SqliteSplitMarkRepository, SqliteTransactionRepository,
};
use crate::context::asset::{
    AssetService, SqliteAssetCategoryRepository, SqliteAssetPriceRepository, SqliteAssetRepository,
};
use crate::context::currency::{
    CurrencyService, RateHistoryProvider, RateProvider, SqliteCurrencyPairRepository,
    SqliteCurrencyRateRepository, SqlitePortfolioSettingRepository,
};
use crate::context::fee_schedule::{
    FeeScheduleService, SqliteFeeCatchUpRepository, SqliteFeeScheduleRepository,
};
use crate::context::profile::{ProfileError, ProfileService, SqliteProfileRepository};
use crate::core::SideEffectEventBus;

/// Fully wired service layer shared by every process entry point.
///
/// Owns construction only. Each entry point supplies its own pool, external
/// providers, and (optionally) the event bus, because those inputs differ per
/// entry point: the Tauri app attaches the bus and the rate-provider chain;
/// the headless scheduled fetch runs without a bus and attaches only the
/// rate-history provider. Use-case construction stays at the call sites,
/// consuming these fields.
pub struct AppContainer {
    /// Account management service (accounts, holdings, transactions).
    pub account_service: Arc<AccountService>,
    /// The notes on the accounts' holdings (HNO).
    pub holding_notes: Arc<HoldingNoteService>,
    /// The profiles and the one in use (PFL).
    pub profile_service: Arc<ProfileService>,
    /// Unified asset management service (assets, categories, prices).
    pub asset_service: Arc<AssetService>,
    /// Currency pair and rate service.
    pub currency_service: Arc<CurrencyService>,
    /// Opens the units of work of cross-context writes (ADR-006).
    pub transactions: Arc<dyn TransactionManager>,
    /// The split marks of the accounts' reported splits (MKT-235).
    pub split_marks: Arc<SplitMarkService>,
    /// The recurring fee schedules of the holdings (FEE-030).
    pub fee_schedules: Arc<FeeScheduleService>,
}

impl AppContainer {
    /// Boxes the SQLite repositories into their application services.
    ///
    /// `event_bus` is attached to every service when present; headless
    /// entry points pass `None` so no side-effect events are ever published.
    /// `rate_provider` and `rate_history_provider` are attached when present —
    /// the caller decides which external currency tiers its flow needs.
    pub fn build(
        pool: Pool<Sqlite>,
        rate_provider: Option<Arc<dyn RateProvider>>,
        rate_history_provider: Option<Arc<dyn RateHistoryProvider>>,
        event_bus: Option<Arc<SideEffectEventBus>>,
    ) -> Self {
        let transactions: Arc<dyn TransactionManager> =
            Arc::new(SqliteTransactionManager::new(pool.clone()));
        let split_marks = Arc::new(SplitMarkService::new(Box::new(
            SqliteSplitMarkRepository::new(pool.clone()),
        )));
        let mut asset_service = AssetService::new(
            Box::new(SqliteAssetRepository::new(pool.clone())),
            Box::new(SqliteAssetCategoryRepository::new(pool.clone())),
            Box::new(SqliteAssetPriceRepository::new(pool.clone())),
        );

        let mut fee_schedules = FeeScheduleService::new(
            Box::new(SqliteFeeScheduleRepository::new(pool.clone())),
            Box::new(SqliteFeeCatchUpRepository::new(pool.clone())),
        );

        let mut account_service = AccountService::new(
            Box::new(SqliteAccountRepository::new(pool.clone())),
            Box::new(SqliteHoldingRepository::new(pool.clone())),
            Box::new(SqliteTransactionRepository::new(pool.clone())),
        );

        let mut currency_service = CurrencyService::new(
            Box::new(SqliteCurrencyPairRepository::new(pool.clone())),
            Box::new(SqliteCurrencyRateRepository::new(pool.clone())),
        )
        .with_setting_repo(Box::new(SqlitePortfolioSettingRepository::new(
            pool.clone(),
        )));

        let mut profile_service =
            ProfileService::new(Box::new(SqliteProfileRepository::new(pool.clone())));

        if let Some(event_bus) = &event_bus {
            profile_service = profile_service.with_event_bus(Arc::clone(event_bus));
            asset_service = asset_service.with_event_bus(Arc::clone(event_bus));
            account_service = account_service.with_event_bus(Arc::clone(event_bus));
            fee_schedules = fee_schedules.with_event_bus(Arc::clone(event_bus));
            currency_service = currency_service.with_event_bus(Arc::clone(event_bus));
        }
        if let Some(rate_provider) = rate_provider {
            currency_service = currency_service.with_rate_provider(rate_provider);
        }
        if let Some(rate_history_provider) = rate_history_provider {
            currency_service = currency_service.with_rate_history_provider(rate_history_provider);
        }

        let currency_service = Arc::new(currency_service);
        // ACC-041A — the account context reads the portfolio's country from the settings the
        // currency context keeps (the currency contract, § Portfolio Country).
        let profile_service = Arc::new(profile_service);
        let account_service = account_service
            .with_portfolio_country(Arc::new(PortfolioCountryFromSettings(Arc::clone(
                &currency_service,
            ))))
            .with_profiles(Arc::new(ProfilesFromService(Arc::clone(&profile_service))));
        let account_service = Arc::new(account_service);
        let mut holding_notes = HoldingNoteService::new(
            Box::new(SqliteHoldingNoteRepository::new(pool)),
            Arc::clone(&account_service),
        );
        if let Some(event_bus) = &event_bus {
            holding_notes = holding_notes.with_event_bus(Arc::clone(event_bus));
        }

        Self {
            account_service,
            holding_notes: Arc::new(holding_notes),
            profile_service,
            asset_service: Arc::new(asset_service),
            currency_service,
            transactions,
            split_marks,
            fee_schedules: Arc::new(fee_schedules),
        }
    }

    /// The services of a headless entry (CLI-018, CLI-031): no event bus, no currency
    /// provider.
    pub fn for_headless(pool: Pool<Sqlite>) -> Self {
        Self::build(pool, None, None, None)
    }
}

/// ACC-041A — the account context's port on the portfolio's country, answered by the portfolio
/// settings the currency context keeps (the currency contract, § Portfolio Country).
pub struct PortfolioCountryFromSettings(pub Arc<CurrencyService>);

#[async_trait::async_trait]
impl PortfolioCountrySource for PortfolioCountryFromSettings {
    async fn portfolio_country(&self) -> anyhow::Result<String> {
        self.0.portfolio_country().await.map_err(|error| {
            anyhow::Error::new(error).context("reading the portfolio's country setting")
        })
    }
}

/// PFL — the account context's port on the profiles, answered by the profile context.
pub struct ProfilesFromService(pub Arc<ProfileService>);

#[async_trait::async_trait]
impl ProfileSource for ProfilesFromService {
    async fn profile_in_use(&self) -> anyhow::Result<String> {
        self.0
            .in_use()
            .await
            .map_err(|error| anyhow::Error::new(error).context("reading the profile in use"))
    }

    fn reaches_every_profile(&self) -> bool {
        crate::context::profile::reaches_every_profile()
    }

    async fn profile_exists(&self, profile_id: &str) -> anyhow::Result<bool> {
        match self.0.existing(profile_id).await {
            Ok(_) => Ok(true),
            Err(ProfileError::ProfileNotFound { .. }) => Ok(false),
            Err(error) => Err(anyhow::Error::new(error).context("reading a profile")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::currency::domain::rate_provider::{
        MockRateHistoryProvider, MockRateProvider,
    };
    use sqlx::sqlite::SqlitePoolOptions;

    async fn make_pool() -> Pool<Sqlite> {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .expect("test pool");
        sqlx::migrate!("./migrations")
            .run(&pool)
            .await
            .expect("migrations");
        pool
    }

    // Headless shape: no event bus, no rate provider — the wired services must
    // still reach the database.
    #[tokio::test]
    async fn build_without_optional_dependencies_wires_functional_services() {
        let pool = make_pool().await;
        let container = AppContainer::build(pool, None, None, None);

        let accounts = container
            .account_service
            .get_all()
            .await
            .expect("account service reaches the database");
        assert!(accounts.is_empty());
    }

    // App shape: the event bus must be cloned into each of the six services.
    #[tokio::test]
    async fn build_attaches_event_bus_to_every_service() {
        let pool = make_pool().await;
        let event_bus = Arc::new(SideEffectEventBus::new());

        let _container = AppContainer::build(
            pool,
            Some(Arc::new(MockRateProvider::new()) as Arc<dyn RateProvider>),
            Some(Arc::new(MockRateHistoryProvider::new()) as Arc<dyn RateHistoryProvider>),
            Some(Arc::clone(&event_bus)),
        );

        // One clone per service (asset, account, holding note, currency, profile, fee schedule) plus this
        // handle.
        assert_eq!(Arc::strong_count(&event_bus), 7);
    }
}
