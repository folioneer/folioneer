//! Composition root for the service layer: boxes the SQLite repositories into
//! their owning application services so every process entry point (Tauri app,
//! headless scheduled fetch) shares one wiring path.

use crate::shared::infrastructure::uow::{SqliteTransactionManager, TransactionManager};
use std::sync::Arc;

use sqlx::{Pool, Sqlite};

use crate::context::account::{
    AccountService, PortfolioCountrySource, SqliteAccountRepository, SqliteFeeCatchUpRepository,
    SqliteFeeScheduleRepository, SqliteHoldingNoteRepository, SqliteHoldingRepository,
    SqliteTransactionRepository,
};
use crate::context::asset::{
    AssetService, SqliteAssetCategoryRepository, SqliteAssetPriceRepository, SqliteAssetRepository,
};
use crate::context::currency::{
    CurrencyService, RateHistoryProvider, RateProvider, SqliteCurrencyPairRepository,
    SqliteCurrencyRateRepository, SqlitePortfolioSettingRepository,
};
use crate::context::sync::SqliteChangeRecorder;
use crate::core::SideEffectEventBus;
use crate::shared::infrastructure::change_recorder::{ChangeRecorder, NoopChangeRecorder};

/// Fully wired service layer shared by every process entry point.
///
/// Owns construction only. Each entry point supplies its own pool, external
/// providers, and (optionally) the event bus, because those inputs differ per
/// entry point: the Tauri app attaches the bus and the rate-provider chain;
/// the headless scheduled fetch runs without a bus and attaches only the
/// rate-history provider. Use-case construction stays at the call sites,
/// consuming these fields.
pub struct AppContainer {
    /// Account management service (accounts, holdings, transactions, fee
    /// schedules, holding notes).
    pub account_service: Arc<AccountService>,
    /// Unified asset management service (assets, categories, prices).
    pub asset_service: Arc<AssetService>,
    /// Currency pair and rate service.
    pub currency_service: Arc<CurrencyService>,
    /// Opens the units of work of cross-context writes (ADR-006).
    pub transactions: Arc<dyn TransactionManager>,
}

impl AppContainer {
    /// Boxes the SQLite repositories into their application services.
    ///
    /// `event_bus` is attached to every service when present; headless
    /// entry points pass `None` so no side-effect events are ever published.
    /// `rate_provider` and `rate_history_provider` are attached when present —
    /// the caller decides which external currency tiers its flow needs.
    /// `change_recorder` is wired into every repository that writes a synced
    /// record (SYN-020, D1).
    pub fn build(
        pool: Pool<Sqlite>,
        rate_provider: Option<Arc<dyn RateProvider>>,
        rate_history_provider: Option<Arc<dyn RateHistoryProvider>>,
        event_bus: Option<Arc<SideEffectEventBus>>,
        change_recorder: Arc<dyn ChangeRecorder>,
    ) -> Self {
        let transactions: Arc<dyn TransactionManager> =
            Arc::new(SqliteTransactionManager::new(pool.clone()));
        let mut asset_service = AssetService::new(
            Box::new(
                SqliteAssetRepository::new(pool.clone())
                    .with_change_recorder(Arc::clone(&change_recorder)),
            ),
            Box::new(
                SqliteAssetCategoryRepository::new(pool.clone())
                    .with_change_recorder(Arc::clone(&change_recorder)),
            ),
            Box::new(
                SqliteAssetPriceRepository::new(pool.clone())
                    .with_change_recorder(Arc::clone(&change_recorder)),
            ),
        );

        let mut account_service = AccountService::new(
            Box::new(
                SqliteAccountRepository::new(pool.clone())
                    .with_change_recorder(Arc::clone(&change_recorder)),
            ),
            Box::new(SqliteHoldingRepository::new(pool.clone())),
            Box::new(
                SqliteTransactionRepository::new(pool.clone())
                    .with_change_recorder(Arc::clone(&change_recorder)),
            ),
        )
        .with_fee_schedule_repo(Box::new(
            SqliteFeeScheduleRepository::new(pool.clone())
                .with_change_recorder(Arc::clone(&change_recorder)),
        ))
        .with_fee_catch_up_repo(Box::new(
            SqliteFeeCatchUpRepository::new(pool.clone())
                .with_change_recorder(Arc::clone(&change_recorder)),
        ))
        .with_holding_note_repo(Box::new(
            SqliteHoldingNoteRepository::new(pool.clone())
                .with_change_recorder(Arc::clone(&change_recorder)),
        ));

        let mut currency_service = CurrencyService::new(
            Box::new(
                SqliteCurrencyPairRepository::new(pool.clone())
                    .with_change_recorder(Arc::clone(&change_recorder)),
            ),
            Box::new(
                SqliteCurrencyRateRepository::new(pool.clone())
                    .with_change_recorder(Arc::clone(&change_recorder)),
            ),
        )
        .with_setting_repo(Box::new(
            SqlitePortfolioSettingRepository::new(pool.clone())
                .with_change_recorder(Arc::clone(&change_recorder)),
        ));

        if let Some(event_bus) = &event_bus {
            asset_service = asset_service.with_event_bus(Arc::clone(event_bus));
            account_service = account_service.with_event_bus(Arc::clone(event_bus));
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
        let account_service = account_service.with_portfolio_country(Arc::new(
            PortfolioCountryFromSettings(Arc::clone(&currency_service)),
        ));

        Self {
            account_service: Arc::new(account_service),
            asset_service: Arc::new(asset_service),
            currency_service,
            transactions,
        }
    }

    /// The services of a headless entry that writes (CLI-031): no event bus, no currency
    /// provider, every write recorded for multi-device sync (SYN-020).
    pub fn for_headless_writes(pool: Pool<Sqlite>) -> Self {
        let change_recorder: Arc<dyn ChangeRecorder> =
            Arc::new(SqliteChangeRecorder::new(pool.clone()));
        Self::build(pool, None, None, None, change_recorder)
    }

    /// The services of a headless entry that only reads (CLI-018): no event bus, no
    /// currency provider, and nothing recorded for sync — there is nothing to record.
    pub fn for_headless_reads(pool: Pool<Sqlite>) -> Self {
        Self::build(pool, None, None, None, Arc::new(NoopChangeRecorder))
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
        let container = AppContainer::build(pool, None, None, None, Arc::new(NoopChangeRecorder));

        let accounts = container
            .account_service
            .get_all()
            .await
            .expect("account service reaches the database");
        assert!(accounts.is_empty());
    }

    // App shape: the event bus must be cloned into each of the three services.
    #[tokio::test]
    async fn build_attaches_event_bus_to_every_service() {
        let pool = make_pool().await;
        let event_bus = Arc::new(SideEffectEventBus::new());

        let _container = AppContainer::build(
            pool,
            Some(Arc::new(MockRateProvider::new()) as Arc<dyn RateProvider>),
            Some(Arc::new(MockRateHistoryProvider::new()) as Arc<dyn RateHistoryProvider>),
            Some(Arc::clone(&event_bus)),
            Arc::new(NoopChangeRecorder),
        );

        // One clone per service (asset, account, currency) plus this handle.
        assert_eq!(Arc::strong_count(&event_bus), 4);
    }

    // D1 — `AppContainer::build` must accept a `ChangeRecorder` and wire it into every
    // synced repository; a `NoopChangeRecorder` (SYN-010: sync never enabled) must be
    // accepted without requiring the sync bounded context to be otherwise configured.
    #[tokio::test]
    async fn build_accepts_a_noop_change_recorder() {
        use crate::shared::infrastructure::change_recorder::{ChangeRecorder, NoopChangeRecorder};

        let pool = make_pool().await;
        let _container = AppContainer::build(
            pool,
            None,
            None,
            None,
            Arc::new(NoopChangeRecorder) as Arc<dyn ChangeRecorder>,
        );
    }
}
