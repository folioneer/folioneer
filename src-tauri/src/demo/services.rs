//! The demo's own services (DEM-016): the reads the window makes, built over the demo's
//! database, read-only. Nothing here reaches the user's portfolio.

use std::sync::Arc;

use crate::context::currency::CurrencyService;
use crate::context::profile::ProfileService;
use crate::core::{Database, SideEffectEventBus};
use crate::shared::infrastructure::container::AppContainer;
use crate::use_cases::market_data::price_fetch_failures::orchestrator::PriceFetchFailuresUseCase;
use crate::use_cases::market_data::price_freshness::PriceFreshnessUseCase;
use crate::use_cases::market_data::shared::price_fetch_failures::SqlitePriceFetchFailureRepository;
use crate::use_cases::market_data::shared::price_fetch_log::SqlitePriceFetchLogRepository;
use crate::use_cases::performance::account_performance::AccountPerformanceUseCase;
use crate::use_cases::performance::global_performance::GlobalPerformanceUseCase;
use crate::use_cases::portfolio::account_creation::AccountCreationUseCase;
use crate::use_cases::portfolio::account_details::AccountDetailsUseCase;
use crate::use_cases::portfolio::account_summary::AccountSummaryUseCase;
use crate::use_cases::portfolio::profile_overview::ProfileOverviewUseCase;
use crate::use_cases::transaction::cash::CashUseCase;
use crate::use_cases::transaction::fee_schedule::FeeScheduleUseCase;
use crate::use_cases::transaction::holding_transaction::HoldingTransactionUseCase;
use crate::use_cases::transaction::income::IncomeUseCase;
use crate::use_cases::transaction::share_exchange::ShareExchangeUseCase;
use crate::use_cases::transaction::trade::TradeUseCase;
use crate::use_cases::transaction::transfer::TransferUseCase;
use crate::AppState;

use super::dataset::{Demo, Recorders};

/// The demo's reads, each the same type as the user's, so a command reads either.
pub struct DemoServices {
    pub app_state: AppState,
    pub profiles: Arc<ProfileService>,
    pub currency: Arc<CurrencyService>,
    pub account_details: AccountDetailsUseCase,
    pub account_performance: AccountPerformanceUseCase,
    pub account_summary: AccountSummaryUseCase,
    pub fee_schedule: FeeScheduleUseCase,
    pub global_performance: GlobalPerformanceUseCase,
    pub price_freshness: Arc<PriceFreshnessUseCase>,
    pub price_fetch_failures: Arc<PriceFetchFailuresUseCase>,
    pub profile_overview: Arc<ProfileOverviewUseCase>,
    pub holding_transaction: HoldingTransactionUseCase,
    pub share_exchange: ShareExchangeUseCase,
    pub transfer: TransferUseCase,
}

fn container(db: &Database) -> AppContainer {
    AppContainer::build(db.pool.clone(), None, None, None)
}

/// DEM-010 — records `demo` into the empty database `db`.
pub async fn record(demo: Demo, db: &Database) -> anyhow::Result<()> {
    let AppContainer {
        account_service,
        asset_service,
        currency_service,
        transactions,
        ..
    } = container(db);
    let creation =
        AccountCreationUseCase::new(account_service.clone(), asset_service.clone(), transactions);
    let trade = TradeUseCase::new(account_service.clone(), asset_service.clone());
    let income = IncomeUseCase::new(account_service.clone(), asset_service.clone());
    let cash = CashUseCase::new(account_service.clone(), asset_service.clone());
    demo.record(Recorders {
        creation: &creation,
        trade: &trade,
        income: &income,
        cash: &cash,
        asset_service: &asset_service,
        currency: &currency_service,
    })
    .await
}

impl DemoServices {
    /// DEM-016 — the reads over the demo's read-only database.
    pub fn over(db: Arc<Database>) -> Self {
        let AppContainer {
            account_service,
            holding_notes,
            profile_service: profiles,
            asset_service,
            currency_service,
            fee_schedules,
            ..
        } = container(&db);
        let fetch_log = Arc::new(SqlitePriceFetchLogRepository::new(db.pool.clone()));
        let failures = Arc::new(SqlitePriceFetchFailureRepository::new(db.pool.clone()));
        Self {
            profile_overview: Arc::new(ProfileOverviewUseCase::new(
                Arc::clone(&profiles),
                account_service.clone(),
                asset_service.clone(),
                Arc::clone(&currency_service),
            )),
            account_details: AccountDetailsUseCase::new(
                account_service.clone(),
                asset_service.clone(),
                Arc::clone(&currency_service),
            )
            .with_holding_notes(Arc::clone(&holding_notes))
            .with_fee_schedules(Arc::clone(&fee_schedules)),
            account_performance: AccountPerformanceUseCase::new(
                account_service.clone(),
                asset_service.clone(),
                Arc::clone(&currency_service),
            ),
            account_summary: AccountSummaryUseCase::new(
                account_service.clone(),
                asset_service.clone(),
                Arc::clone(&currency_service),
            ),
            fee_schedule: FeeScheduleUseCase::new(account_service.clone(), fee_schedules),
            global_performance: GlobalPerformanceUseCase::new(
                account_service.clone(),
                asset_service.clone(),
                Arc::clone(&currency_service),
            ),
            price_freshness: Arc::new(PriceFreshnessUseCase::new(
                account_service.clone(),
                asset_service.clone(),
                fetch_log,
            )),
            price_fetch_failures: Arc::new(PriceFetchFailuresUseCase::new(
                asset_service.clone(),
                failures,
            )),
            holding_transaction: HoldingTransactionUseCase::new(
                account_service.clone(),
                asset_service.clone(),
            ),
            share_exchange: ShareExchangeUseCase::new(
                account_service.clone(),
                asset_service.clone(),
                Arc::clone(&currency_service),
            ),
            transfer: TransferUseCase::new(
                account_service.clone(),
                asset_service.clone(),
                Arc::clone(&currency_service),
            ),
            currency: currency_service,
            profiles,
            app_state: AppState {
                db,
                event_bus: Arc::new(SideEffectEventBus::new()),
                asset_service,
                account_service,
                holding_notes,
            },
        }
    }
}
