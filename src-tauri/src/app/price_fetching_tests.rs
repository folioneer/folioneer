use super::*;
use crate::context::asset::MockPriceProvider;
use crate::shared::infrastructure::container::AppContainer;
use crate::use_cases::market_data::capabilities::Capabilities;
use crate::use_cases::market_data::shared::chosen_price_provider::{
    OfferedPriceProvider, PriceProviders,
};
use crate::use_cases::market_data::shared::price_fetch_failures::SqlitePriceFetchFailureRepository;
use crate::use_cases::market_data::shared::price_fetch_log::SqlitePriceFetchLogRepository;

async fn parts() -> PriceFetchingParts {
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .expect("pool");
    sqlx::migrate!("./migrations")
        .run(&pool)
        .await
        .expect("migrations");
    let AppContainer {
        account_service,
        asset_service,
        currency_service,
        ..
    } = AppContainer::build(pool.clone(), None, None, None);
    PriceFetchingParts {
        price_fetch_log: Arc::new(SqlitePriceFetchLogRepository::new(pool.clone())),
        price_fetch_failures: Arc::new(SqlitePriceFetchFailureRepository::new(pool.clone())),
        pool,
        account_service,
        asset_service,
        currency_service,
        event_bus: Arc::new(SideEffectEventBus::new()),
    }
}

fn offering_one(default: Option<&'static str>) -> Arc<ChosenPriceProvider> {
    // A mock with no expectation panics if a fetch reaches it.
    Arc::new(ChosenPriceProvider::of(
        PriceProviders {
            offered: vec![OfferedPriceProvider {
                id: "first",
                provider: Arc::new(MockPriceProvider::new()),
            }],
            default,
        },
        None,
    ))
}

async fn managed(chosen: Arc<ChosenPriceProvider>) -> tauri::App<tauri::test::MockRuntime> {
    let app = tauri::test::mock_app();
    let file = tempfile::tempdir().expect("folder").keep().join("choice");
    manage_price_fetching(app.handle(), chosen, file, parts().await);
    app
}

fn code_of(error: impl serde::Serialize) -> String {
    serde_json::to_value(error).expect("serialized")["code"]
        .as_str()
        .expect("code")
        .to_string()
}

// MKT-210, SPF-073 — with no provider chosen, every path that fetches is refused before
// any work: the mock would panic, and the account named does not even exist.
#[tokio::test]
async fn with_no_provider_chosen_every_fetching_command_is_refused() {
    let app = managed(offering_one(None)).await;
    const REFUSED: &str = "NoExternalProvider";

    let error = crate::use_cases::market_data::asset_price_fetch::fetch_all_asset_prices(
        app.state(),
        app.state(),
        crate::use_cases::market_data::asset_price_fetch::FetchTrigger::Manual,
    )
    .await
    .expect_err("refused");
    assert_eq!(code_of(error), REFUSED);
    let error = crate::use_cases::market_data::asset_price_fetch::fetch_account_asset_prices(
        app.state(),
        app.state(),
        "nobody".to_string(),
    )
    .await
    .expect_err("refused");
    assert_eq!(code_of(error), REFUSED);
    let error =
        crate::use_cases::market_data::price_history_backfill::backfill_holding_price_history(
            app.state(),
            app.state(),
            "nobody".to_string(),
            "nothing".to_string(),
        )
        .await
        .expect_err("refused");
    assert_eq!(code_of(error), REFUSED);
    let error = crate::use_cases::market_data::scheduled_fetch::configure_scheduled_fetch(
        app.state(),
        app.state(),
        true,
        "08:00".to_string(),
    )
    .await
    .expect_err("refused");
    assert_eq!(code_of(error), REFUSED);
    let error = crate::use_cases::market_data::scheduled_fetch::get_scheduled_fetch_status(
        app.state(),
        app.state(),
    )
    .await
    .expect_err("refused");
    assert_eq!(code_of(error), REFUSED);
}

// MKT-211 — the answer the interface reads follows the choice, without a restart.
#[tokio::test]
async fn the_capabilities_follow_the_choice() {
    let chosen = offering_one(None);
    let app = managed(Arc::clone(&chosen)).await;
    app.manage(Capabilities::of(false, None));

    let answer =
        crate::use_cases::market_data::capabilities::get_capabilities(app.state(), app.state());
    assert!(!answer.external_provider);
    chosen.choose(Some("first"));
    let answer =
        crate::use_cases::market_data::capabilities::get_capabilities(app.state(), app.state());
    assert!(answer.external_provider);
}

// MKT-214 — the three fetching paths and the choice exist on or off, so choosing a
// provider needs no restart.
#[tokio::test]
async fn the_fetching_use_cases_exist_on_or_off() {
    for default in [None, Some("first")] {
        let app = managed(offering_one(default)).await;

        assert!(app.try_state::<Arc<AssetPriceFetchUseCase>>().is_some());
        assert!(app.try_state::<Arc<ScheduledFetchOrchestrator>>().is_some());
        assert!(app
            .try_state::<Arc<PriceHistoryBackfillUseCase>>()
            .is_some());
        assert!(app.try_state::<Arc<PriceProviderChoiceUseCase>>().is_some());
        assert!(app.try_state::<Arc<ChosenPriceProvider>>().is_some());
    }
}
