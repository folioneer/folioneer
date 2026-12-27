//! The assembly of the window: the composition root that wires services, use cases
//! and dispatchers into the window, the command registry and the updater.

use crate::agent_connection::gate::AgentGate;
use crate::agent_connection::restore::ServedAgents;
use crate::agent_connection::sessions::AgentConnections;
use crate::agent_connection::tools::AgentTools;
use crate::app_folders::create_app_dirs;
use crate::context::account_import::{
    built_in_presets, AccountImportService, FsImportMapperStore, SqliteMapperChoiceRepository,
};
use crate::core::event_bus::Event;
#[cfg(debug_assertions)]
use crate::core::export_bindings;
use crate::core::{create_specta_builder, Database, PortfolioStore, SideEffectEventBus, BACKEND};
use crate::demo::{DemoPortfolio, DemoRefusal, PortfolioSwitch};
use crate::refused_start;
use crate::shared::infrastructure::container::AppContainer;
use crate::shared::infrastructure::picked_path::PickedPaths;
use crate::shared::infrastructure::window_lock::WindowLock;
use crate::use_cases::files::backup::BackupUseCase;
use crate::use_cases::files::csv_import::CsvImportUseCase;
use crate::use_cases::files::data_export::DataExportUseCase;
use crate::use_cases::market_data::asset_web_lookup::AssetWebLookupUseCase;
use crate::use_cases::market_data::capabilities::Capabilities;
use crate::use_cases::market_data::price_fetch_failures::PriceFetchFailuresUseCase;
use crate::use_cases::market_data::price_freshness::PriceFreshnessUseCase;
use crate::use_cases::market_data::rate_history_backfill::RateHistoryBackfillUseCase;
use crate::use_cases::market_data::rate_refresh::RateRefreshUseCase;
use crate::use_cases::market_data::shared::chosen_price_provider::{
    choice_file, ChosenPriceProvider,
};
use crate::use_cases::market_data::shared::price_fetch_failures::{
    PriceFetchFailureRepository, SqlitePriceFetchFailureRepository,
};
use crate::use_cases::market_data::shared::price_fetch_log::{
    PriceFetchLogRepository, SqlitePriceFetchLogRepository,
};
use crate::use_cases::performance::account_performance::AccountPerformanceUseCase;
use crate::use_cases::performance::global_performance::GlobalPerformanceUseCase;
use crate::use_cases::portfolio::account_creation::AccountCreationUseCase;
use crate::use_cases::portfolio::account_deletion::AccountDeletionUseCase;
use crate::use_cases::portfolio::account_details::AccountDetailsUseCase;
use crate::use_cases::portfolio::account_summary::AccountSummaryUseCase;
use crate::use_cases::portfolio::archive_asset::ArchiveAssetUseCase;
use crate::use_cases::portfolio::delete_asset::DeleteAssetUseCase;
use crate::use_cases::portfolio::first_steps::FirstStepsUseCase;
use crate::use_cases::portfolio::profile_in_use::ProfileInUseUseCase;
use crate::use_cases::portfolio::update_asset::UpdateAssetUseCase;
use crate::use_cases::support::problem_report;
use crate::use_cases::support::update_checker;
use crate::use_cases::transaction::account_fee::AccountFeeUseCase;
use crate::use_cases::transaction::cash::CashUseCase;
use crate::use_cases::transaction::correction::CorrectionUseCase;
use crate::use_cases::transaction::fee_generation::FeeGenerationOrchestrator;
use crate::use_cases::transaction::fee_schedule::FeeScheduleUseCase;
use crate::use_cases::transaction::fraction::FractionUseCase;
use crate::use_cases::transaction::income::IncomeUseCase;
use crate::use_cases::transaction::management_fee::ManagementFeeUseCase;
use crate::use_cases::transaction::return_of_capital::ReturnOfCapitalUseCase;
use crate::use_cases::transaction::share_exchange::ShareExchangeUseCase;
use crate::use_cases::transaction::split::SplitUseCase;
use crate::use_cases::transaction::trade::TradeUseCase;
use crate::use_cases::transaction::transfer::TransferUseCase;
use crate::use_cases::transaction::write_off::WriteOffUseCase;
use crate::{extensions, AppState};
use std::sync::Arc;
use tauri::Manager;
use tauri_specta::Event as _;

use super::demo_guard::refused_in_the_demo;
use super::price_fetching::{manage_price_fetching, PriceFetchingParts};

/// Entry point for the Tauri application.
#[cfg_attr(mobile, tauri::mobile_entry_point)]
#[expect(
    clippy::too_many_lines,
    reason = "one builder chain: the window's setup"
)]
pub fn run() {
    let builder = create_specta_builder();

    #[cfg(debug_assertions)]
    #[expect(clippy::expect_used, reason = "a debug build without its bindings")]
    export_bindings(&builder, "../src/bindings.ts").expect("Failed to export typescript bindings");

    let invoke_handler = builder.invoke_handler();

    #[expect(clippy::expect_used, reason = "the window cannot start")]
    tauri::Builder::default()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(
            tauri_plugin_window_state::Builder::default()
                .with_state_flags(
                    tauri_plugin_window_state::StateFlags::SIZE
                        | tauri_plugin_window_state::StateFlags::MAXIMIZED
                        | tauri_plugin_window_state::StateFlags::VISIBLE
                        | tauri_plugin_window_state::StateFlags::DECORATIONS
                        | tauri_plugin_window_state::StateFlags::FULLSCREEN,
                )
                .build(),
        )
        .plugin(tauri_plugin_dialog::init())
        .setup(move |app| {
            let app_handle = app.handle().clone();

            builder.mount_events(&app_handle);

            let dirs = create_app_dirs(&app_handle)?;
            crate::initialize_tracing(&dirs.log_dir)?;
            tracing::info!(target: BACKEND, "Initializing application backend");
            tracing::trace!(target: BACKEND, data_dir = ?dirs.local_data_dir, log_dir = ?dirs.log_dir, "Application directories");
            // BAK-029 — a start refused picks a backup file too.
            app_handle.manage(PickedPaths::default());
            // REP — before the portfolio is opened: the report needs none of it.
            app_handle.manage(Arc::new(problem_report::of_this_computer(&dirs.log_dir)));

            // CLI-030 — the window owns the portfolio while it runs: a command-line write
            // finding the lock held refuses. Held until the process ends.
            match WindowLock::acquire(&dirs.local_data_dir) {
                Ok(Some(lock)) => {
                    app_handle.manage(HeldWindowLock(lock));
                }
                Ok(None) => {
                    // A command writing right now holds it for a moment: take it once free.
                    let data_dir = dirs.local_data_dir.clone();
                    let handle = app_handle.clone();
                    std::thread::spawn(move || loop {
                        std::thread::sleep(std::time::Duration::from_millis(500));
                        match WindowLock::acquire(&data_dir) {
                            Ok(Some(lock)) => {
                                handle.manage(HeldWindowLock(lock));
                                break;
                            }
                            Ok(None) => continue,
                            Err(error) => {
                                tracing::warn!(target: BACKEND, err = %error, "window lock unavailable");
                                break;
                            }
                        }
                    });
                }
                Err(error) => {
                    tracing::warn!(target: BACKEND, err = %error, "window lock unavailable");
                }
            }

            // DEM-016 — the portfolio in use, managed before anything can be called: the
            // invoke guard below reads it.
            let portfolio_switch = Arc::new(PortfolioSwitch::default());
            app_handle.manage(Arc::clone(&portfolio_switch));

            // Before the portfolio opens: the window asks for the failure of a start, if any.
            let startup_failure = update_checker::manage_state(&app_handle, &dirs.local_data_dir);

            // The update channel and the external data sources come from `extensions.rs`
            // (ADR-020). The HTTP clients are built here, outside the keep-running async
            // block, so a TLS-init failure surfaces as a graceful setup error rather than
            // a panic.
            app_handle.manage(extensions::update_channel());
            let providers = extensions::providers()?;

            tauri::async_runtime::block_on(async move {
                // UPD-018 — tell the window, which stays open to show the error screen
                let agent_data_dir = dirs.local_data_dir.clone();
                // MKT-214 — read before the database opens; a failed open still has it.
                let price_choice_file = choice_file(&dirs.local_data_dir);
                let chosen_price_provider = Arc::new(ChosenPriceProvider::of(
                    providers.price,
                    Some(&dirs.local_data_dir),
                ));
                let mappers_folder = dirs.local_data_dir.join("import-mappers");
                let db = match Database::new(dirs.local_data_dir).await {
                    Ok(db) => Arc::new(db),
                    Err(e) => {
                        refused_start::tell(&app_handle, &e, agent_data_dir, &startup_failure);
                        return;
                    }
                };
                tracing::info!(target: BACKEND, "Database initialized successfully");

                let event_bus = Arc::new(SideEffectEventBus::new());

                // Spawn event forwarder
                let mut rx = event_bus.subscribe();
                let forwarder_handle = app_handle.clone();
                tauri::async_runtime::spawn(async move {
                    while let Some(event) = rx.next().await {
                        let _ = Event::emit(&event, &forwarder_handle);
                    }
                });

                let AppContainer {
                    account_service,
                    holding_notes,
                    profile_service,
                    asset_service,
                    currency_service,
                    transactions,
                    split_marks,
                    fee_schedules,
                } = AppContainer::build(
                    db.pool.clone(),
                    Some(providers.rate),
                    Some(providers.rate_history),
                    Some(Arc::clone(&event_bus)),
                );

                // PFL — the profiles, and the move of an account between them (PFL-031).
                app_handle.manage(Arc::new(
                    crate::use_cases::portfolio::profile_move::ProfileMoveUseCase::new(
                        Arc::clone(&profile_service),
                        account_service.clone(),
                    ),
                ));
                app_handle.manage(Arc::clone(&profile_service));

                let account_details_uc = AccountDetailsUseCase::new(
                    account_service.clone(),
                    asset_service.clone(),
                    Arc::clone(&currency_service),
                )
                .with_holding_notes(Arc::clone(&holding_notes))
                .with_split_marks(Arc::clone(&split_marks))
                .with_fee_schedules(Arc::clone(&fee_schedules));

                let account_summary_uc = AccountSummaryUseCase::new(
                    account_service.clone(),
                    asset_service.clone(),
                    Arc::clone(&currency_service),
                );

                let account_performance_uc = AccountPerformanceUseCase::new(
                    account_service.clone(),
                    asset_service.clone(),
                    Arc::clone(&currency_service),
                );

                let global_performance_uc = GlobalPerformanceUseCase::new(
                    account_service.clone(),
                    asset_service.clone(),
                    Arc::clone(&currency_service),
                );

                let archive_asset_uc = ArchiveAssetUseCase::new(
                    account_service.clone(),
                    asset_service.clone(),
                );

                let delete_asset_uc = DeleteAssetUseCase::new(
                    account_service.clone(),
                    asset_service.clone(),
                );

                let update_asset_uc = UpdateAssetUseCase::new(
                    account_service.clone(),
                    asset_service.clone(),
                );

                let account_deletion_uc = AccountDeletionUseCase::new(
                    account_service.clone(),
                    Arc::clone(&transactions),
                    Arc::clone(&fee_schedules),
                    Arc::clone(&holding_notes),
                )
                .with_split_marks(Arc::clone(&split_marks));

                let account_creation_uc = AccountCreationUseCase::new(
                    account_service.clone(),
                    asset_service.clone(),
                    Arc::clone(&transactions),
                );

                let correction_uc = CorrectionUseCase::new(
                    account_service.clone(),
                    asset_service.clone(),
                );
                // FRA-010 — the Fraction recorded alone.
                let fraction_uc =
                    FractionUseCase::new(account_service.clone(), asset_service.clone());
                // SPL-010 / FSD-022 — the split and the free shares.
                let split_uc = SplitUseCase::new(account_service.clone(), asset_service.clone());
                // TRX-042 / TRX-027 / SEL-012 — the opening balance, the purchase and the sale.
                let trade_uc = TradeUseCase::new(account_service.clone(), asset_service.clone());
                // CSH-022 / CSH-032 — the deposit and the withdrawal.
                let cash_uc = CashUseCase::new(account_service.clone(), asset_service.clone());
                // FEE-020 — a one-off management fee.
                let management_fee_uc = ManagementFeeUseCase::new(
                    account_service.clone(),
                    asset_service.clone(),
                    Arc::clone(&fee_schedules),
                );
                // FEE-030 — the recurring schedule of a holding.
                app_handle.manage(FeeScheduleUseCase::new(
                    account_service.clone(),
                    Arc::clone(&fee_schedules),
                ));

                // IMP-020 — the mappers are files of the user data.
                let account_import_service = Arc::new(AccountImportService::new(
                    Box::new(FsImportMapperStore::new(mappers_folder)),
                    Box::new(SqliteMapperChoiceRepository::new(db.pool.clone())),
                )
                .with_built_in(built_in_presets()));

                let csv_import_uc = CsvImportUseCase::new(
                    Arc::clone(&account_import_service),
                    account_service.clone(),
                    asset_service.clone(),
                    Arc::clone(&transactions),
                );

                let transfer_uc = TransferUseCase::new(
                    account_service.clone(),
                    asset_service.clone(),
                    Arc::clone(&currency_service),
                );
                let income_uc = IncomeUseCase::new(account_service.clone(), asset_service.clone());
                let return_of_capital_uc =
                    ReturnOfCapitalUseCase::new(account_service.clone(), asset_service.clone());
                let write_off_uc =
                    WriteOffUseCase::new(account_service.clone(), asset_service.clone());
                let account_fee_uc =
                    AccountFeeUseCase::new(account_service.clone(), asset_service.clone());
                let share_exchange_uc = ShareExchangeUseCase::new(
                    account_service.clone(),
                    asset_service.clone(),
                    Arc::clone(&currency_service),
                );

                // FEE-040 — lazy catch-up generation across all active fee schedules,
                // invoked by the frontend on app startup.
                let fee_generation_uc = FeeGenerationOrchestrator::new(
                    account_service.clone(),
                    Arc::clone(&fee_schedules),
                    Arc::clone(&transactions),
                );

                app_handle.manage(account_details_uc);
                // PFL-055 — every profile's own figures.
                app_handle.manage(Arc::new(
                    crate::use_cases::portfolio::profile_overview::ProfileOverviewUseCase::new(
                        Arc::clone(&profile_service),
                        account_service.clone(),
                        asset_service.clone(),
                        Arc::clone(&currency_service),
                    ),
                ));
                app_handle.manage(account_summary_uc);
                app_handle.manage(account_performance_uc);
                app_handle.manage(global_performance_uc);
                app_handle.manage(archive_asset_uc);
                app_handle.manage(delete_asset_uc);
                app_handle.manage(update_asset_uc);
                app_handle.manage(account_deletion_uc);
                app_handle.manage(account_creation_uc);
                app_handle.manage(correction_uc);
                app_handle.manage(fraction_uc);
                app_handle.manage(split_uc);
                app_handle.manage(trade_uc);
                app_handle.manage(cash_uc);
                app_handle.manage(management_fee_uc);
                app_handle.manage(transfer_uc);
                app_handle.manage(income_uc);
                app_handle.manage(return_of_capital_uc);
                app_handle.manage(write_off_uc);
                app_handle.manage(account_fee_uc);
                app_handle.manage(share_exchange_uc);
                app_handle.manage(csv_import_uc);
                app_handle.manage(fee_generation_uc);

                app_handle.manage(AssetWebLookupUseCase::new(providers.asset_lookup));

                // ----- asset price fetch (the build's External provider, ADR-020) -----
                // MKT-201 — this installation's fetch log, written by both fetch paths.
                let price_fetch_log: Arc<dyn PriceFetchLogRepository> =
                    Arc::new(SqlitePriceFetchLogRepository::new(db.pool.clone()));
                // EXP — the data export reads every account, asset, transaction, price and rate.
                app_handle.manage(Arc::new(DataExportUseCase::new(
                    account_service.clone(),
                    asset_service.clone(),
                    Arc::clone(&currency_service),
                )));
                // MKT-200/201 — the header's price item. It reads prices already
                // recorded and this computer's fetch log, so it is built whether or not
                // anything can fetch.
                app_handle.manage(Arc::new(PriceFreshnessUseCase::new(
                    account_service.clone(),
                    asset_service.clone(),
                    Arc::clone(&price_fetch_log),
                )));
                // BAK — the user's portfolio as a whole, never the demo's (DEM-022).
                let portfolio_store = Arc::new(PortfolioStore::new(
                    db.pool.clone(),
                    agent_data_dir.clone(),
                    env!("CARGO_PKG_VERSION"),
                ));
                portfolio_store.sweep_leftovers();
                // FST-010 — the first steps, read from the user's portfolio (FST-021).
                let provider_chosen = Arc::clone(&chosen_price_provider);
                app_handle.manage(Arc::new(FirstStepsUseCase::new(
                    account_service.clone(),
                    asset_service.clone(),
                    Arc::new(move || provider_chosen.is_on()),
                    Arc::clone(&portfolio_store) as _,
                )));
                // MKT-220 — why this computer's last fetch left each asset unpriced,
                // written by both fetch paths and read whether or not anything can fetch.
                let price_fetch_failures: Arc<dyn PriceFetchFailureRepository> =
                    Arc::new(SqlitePriceFetchFailureRepository::new(db.pool.clone()));
                app_handle.manage(Arc::new(PriceFetchFailuresUseCase::new(
                    asset_service.clone(),
                    Arc::clone(&price_fetch_failures),
                )));

                // MKT-211, UPD-030 — what the interface is told about this build.
                app_handle.manage(Capabilities::of(
                    chosen_price_provider.is_on(),
                    extensions::distribution_channel(),
                ));
                // MKT-210, SPF-070 — what fetches prices.
                manage_price_fetching(
                    &app_handle,
                    chosen_price_provider,
                    price_choice_file,
                    PriceFetchingParts {
                        pool: db.pool.clone(),
                        account_service: account_service.clone(),
                        asset_service: asset_service.clone(),
                        currency_service: Arc::clone(&currency_service),
                        event_bus: Arc::clone(&event_bus),
                        price_fetch_log,
                        price_fetch_failures,
                    },
                );

                // FXR-110 — "Update rates" in the Currency Rates view.
                app_handle.manage(Arc::new(RateHistoryBackfillUseCase::new(
                    account_service.clone(),
                    asset_service.clone(),
                    Arc::clone(&currency_service),
                )));
                // FXR-075 — the launch rate refresh, in every build.
                app_handle.manage(Arc::new(RateRefreshUseCase::new(
                    account_service.clone(),
                    asset_service.clone(),
                    Arc::clone(&currency_service),
                )));


                // AGT-022 — the agent connection: its channel opens only when the owner's
                // setting allows it, and every change is told to the window (AGT-036).
                let agent_events = Arc::clone(&event_bus);
                let agent_connections = Arc::new(AgentConnections::new(move || {
                    agent_events.publish(Event::AgentConnectionChanged);
                }));
                // BAK-027 — a restore disconnects the agents first.
                let served_agents = Arc::new(ServedAgents::new(Arc::clone(&agent_connections)));
                app_handle.manage(Arc::new(BackupUseCase::new(
                    portfolio_store,
                    Arc::clone(&served_agents) as _,
                    Arc::clone(&event_bus),
                )));
                // AGT-100D — so does another profile, once chosen.
                app_handle.manage(Arc::new(ProfileInUseUseCase::new(
                    profile_service,
                    served_agents,
                )));
                let agent_gate = Arc::new(AgentGate::new(
                    agent_data_dir,
                    Arc::clone(&agent_connections),
                    Arc::new(AgentTools::new(
                        account_service.clone(),
                        asset_service.clone(),
                        Arc::clone(&currency_service),
                        Arc::clone(&transactions),
                        fee_schedules,
                        Arc::clone(&holding_notes),
                        agent_connections,
                    )
                    .with_split_marks(split_marks)
                    .with_demo_switch(Arc::clone(&portfolio_switch))),
                ));
                agent_gate.open_if_allowed();
                app_handle.manage(agent_gate);

                app_handle.manage(Arc::clone(&currency_service));
                app_handle.manage(account_import_service);

                // DEM — the demo, made in the system's temporary folder, offered for the
                // portfolio's country (DEM-011) or, none chosen, this computer's language
                // (DEM-011A).
                let demo = DemoPortfolio::new(
                    Arc::clone(&portfolio_switch),
                    std::env::temp_dir(),
                    Arc::clone(&currency_service),
                )
                .with_event_bus(Arc::clone(&event_bus));
                // DEM-015 — a demo a previous run left open is gone before the window shows.
                demo.sweep_leftovers();
                app_handle.manage(Arc::new(demo));

                app_handle.manage(AppState {
                    db,
                    event_bus,
                    asset_service,
                    account_service,
                    holding_notes,
                });

                tracing::info!(target: BACKEND, "Application backend initialized successfully");
            });

            Ok(())
        })
        .invoke_handler(move |invoke| {
            // DEM-020 to DEM-023A — while the demo is open, a command it does not allow is
            // refused before it runs.
            if refused_in_the_demo(&invoke.message) {
                invoke.resolver.reject(DemoRefusal::DemoOpen);
                return true;
            }
            invoke_handler(invoke)
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

/// The data folder lock this window holds for as long as it runs (CLI-030).
// Held only for its release when the window's process ends; never read.
struct HeldWindowLock(#[allow(dead_code)] WindowLock);
