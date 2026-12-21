//! The price-fetching paths of the composition root: the three that fetch prices, all
//! through the provider this computer chose (MKT-210, SPF-070).

use crate::context::account::AccountService;
use crate::context::asset::{
    AssetPriceRepository, AssetService, PriceProvider, SqliteAssetPriceRepository,
};
use crate::context::currency::CurrencyService;
use crate::core::SideEffectEventBus;
use crate::shared::infrastructure::scheduler::platform_scheduler;
use crate::use_cases::market_data::asset_price_fetch::dispatcher::Dispatcher as PriceFetchDispatcher;
use crate::use_cases::market_data::asset_price_fetch::{AssetPriceFetchUseCase, FetchGuard};
use crate::use_cases::market_data::price_history_backfill::PriceHistoryBackfillUseCase;
use crate::use_cases::market_data::price_provider_choice::{
    FetchScheduleFollower, PriceProviderChoiceUseCase,
};
use crate::use_cases::market_data::scheduled_fetch::{
    ScheduledFetchOrchestrator, SqliteScheduledFetchRepository,
};
use crate::use_cases::market_data::shared::chosen_price_provider::ChosenPriceProvider;
use crate::use_cases::market_data::shared::price_fetch_failures::PriceFetchFailureRepository;
use crate::use_cases::market_data::shared::price_fetch_log::PriceFetchLogRepository;
use std::{path::PathBuf, sync::Arc};
use tauri::Manager;

/// What the price-fetching paths of the composition root are built from.
pub(super) struct PriceFetchingParts {
    pub(super) pool: sqlx::SqlitePool,
    pub(super) account_service: Arc<AccountService>,
    pub(super) asset_service: Arc<AssetService>,
    pub(super) currency_service: Arc<CurrencyService>,
    pub(super) event_bus: Arc<SideEffectEventBus>,
    pub(super) price_fetch_log: Arc<dyn PriceFetchLogRepository>,
    pub(super) price_fetch_failures: Arc<dyn PriceFetchFailureRepository>,
}

/// MKT-210, SPF-070 — the three paths that fetch prices, all through the provider this
/// computer chose. With none chosen their commands refuse, and a scheduled fetch left with
/// the operating system is taken away; choosing one brings it back (MKT-214).
pub(super) fn manage_price_fetching<R: tauri::Runtime>(
    app_handle: &tauri::AppHandle<R>,
    chosen: Arc<ChosenPriceProvider>,
    choice_file: PathBuf,
    parts: PriceFetchingParts,
) {
    let price_provider: Arc<dyn PriceProvider> = Arc::clone(&chosen) as Arc<dyn PriceProvider>;
    let PriceFetchingParts {
        pool,
        account_service,
        asset_service,
        currency_service,
        event_bus,
        price_fetch_log,
        price_fetch_failures,
    } = parts;

    let fetch_guard = Arc::new(FetchGuard::new());
    let price_repo_for_fetch: Arc<dyn AssetPriceRepository> =
        Arc::new(SqliteAssetPriceRepository::new(pool.clone()));
    let dispatcher = Arc::new(
        PriceFetchDispatcher::new(
            Arc::clone(&price_provider),
            price_repo_for_fetch,
            Arc::clone(&event_bus),
            Arc::new(|| chrono::Local::now().date_naive()),
        )
        .with_fetch_log(
            Arc::clone(&price_fetch_log),
            Arc::new(|| chrono::Local::now().naive_local()),
        )
        .with_fetch_failures(
            Arc::clone(&price_fetch_failures),
            Arc::new(|| chrono::Local::now().naive_local()),
        ),
    );
    app_handle.manage(Arc::new(AssetPriceFetchUseCase::new(
        account_service.clone(),
        asset_service.clone(),
        Arc::clone(&fetch_guard),
        Arc::clone(&dispatcher),
        Arc::clone(&currency_service),
    )));

    // ----- scheduled daily price download (SPF) -----
    let scheduled_fetch_orchestrator = Arc::new(
        ScheduledFetchOrchestrator::new(
            account_service.clone(),
            asset_service.clone(),
            Arc::clone(&price_provider),
            Arc::clone(&currency_service),
            Arc::new(SqliteScheduledFetchRepository::new(pool)),
            platform_scheduler(),
            Arc::new(|| chrono::Local::now().naive_local()),
        )
        .with_fetch_log(price_fetch_log)
        .with_fetch_failures(price_fetch_failures),
    );
    // SPF-015, SPF-070 — verify/repair the OS schedule against the stored configuration on
    // every app start, or take it away with no provider chosen; failures are logged, never
    // surfaced.
    let start_follower = Arc::clone(&scheduled_fetch_orchestrator);
    let on = chosen.is_on();
    tauri::async_runtime::spawn(async move {
        start_follower.follow_provider(on).await;
    });
    app_handle.manage(Arc::new(PriceProviderChoiceUseCase::new(
        Arc::clone(&chosen),
        choice_file,
        Arc::new(ScheduleFollowsChoice(Arc::clone(
            &scheduled_fetch_orchestrator,
        ))),
    )));
    app_handle.manage(chosen);
    app_handle.manage(scheduled_fetch_orchestrator);

    // MKT-190 — price history backfill of one holding.
    app_handle.manage(Arc::new(PriceHistoryBackfillUseCase::new(
        account_service,
        asset_service,
        price_provider,
        Arc::new(|| chrono::Local::now().date_naive()),
    )));
}

/// SPF-070 — the schedule follows the choice of External provider, composed here so neither
/// use case imports the other (B18).
struct ScheduleFollowsChoice(Arc<ScheduledFetchOrchestrator>);

#[async_trait::async_trait]
impl FetchScheduleFollower for ScheduleFollowsChoice {
    async fn follow(&self, on: bool) {
        self.0.follow_provider(on).await;
    }
}

#[cfg(test)]
#[path = "price_fetching_tests.rs"]
mod tests;
