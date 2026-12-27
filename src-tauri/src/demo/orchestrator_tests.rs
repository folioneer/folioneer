use super::*;
use crate::context::currency::{
    MockCurrencyPairRepository, MockCurrencyRateRepository, MockPortfolioSettingRepository,
};

fn use_case(country: &'static str) -> (DemoPortfolio, Arc<PortfolioSwitch>, tempfile::TempDir) {
    let folder = tempfile::tempdir().unwrap();
    let switch = Arc::new(PortfolioSwitch::default());
    let uc = DemoPortfolio::new(
        Arc::clone(&switch),
        folder.path().to_path_buf(),
        chosen(Some(country)),
    );
    (uc, switch, folder)
}

/// The settings of a portfolio whose country reads as `read` does.
fn settings(
    read: impl Fn() -> anyhow::Result<Option<String>> + Send + Sync + 'static,
) -> Arc<CurrencyService> {
    let mut stored = MockPortfolioSettingRepository::new();
    stored.expect_get().returning(move |_| read());
    let service = CurrencyService::new(
        Box::new(MockCurrencyPairRepository::new()),
        Box::new(MockCurrencyRateRepository::new()),
    );
    Arc::new(service.with_setting_repo(Box::new(stored)))
}

/// The settings of a portfolio whose country is `country`, or none chosen.
fn chosen(country: Option<&'static str>) -> Arc<CurrencyService> {
    settings(move || Ok(country.map(str::to_string)))
}

// DEM-011-E1, DEM-018 — a French portfolio opens the French demo; the interface is told.
#[tokio::test(flavor = "multi_thread")]
async fn dem_011_e1_a_french_portfolio_opens_the_french_demo() {
    let (uc, switch, _folder) = use_case("FR");
    assert!(uc.state("en-US").await.available);
    uc.open(None).await.unwrap();
    assert!(uc.state("en-US").await.open);
    let demo = switch.demo().unwrap();
    let accounts = demo
        .services
        .app_state
        .account_service
        .get_all()
        .await
        .unwrap();
    let names: Vec<_> = accounts.iter().map(|a| a.name.as_str()).collect();
    assert_eq!(names.len(), 3, "{names:?}");
    assert!(names.contains(&"PEA"));
    assert!(names.contains(&"Compte-titres"));
    assert!(names.contains(&"Assurance vie"));
}

/// The accounts of the demo open: each name with its currency.
async fn accounts(switch: &PortfolioSwitch) -> Vec<(String, String)> {
    let demo = switch.demo().unwrap();
    let service = &demo.services.app_state.account_service;
    let accounts = service.get_all().await.unwrap();
    let mut accounts: Vec<_> = accounts.into_iter().map(|a| (a.name, a.currency)).collect();
    accounts.sort();
    accounts
}

/// The country and the reference currency `service` keeps.
async fn settings_of(service: &CurrencyService) -> (Option<String>, String) {
    let country = service.chosen_portfolio_country().await.unwrap();
    (country, service.reference_currency().await.unwrap())
}

fn in_currency(currency: &str, names: &[&str]) -> Vec<(String, String)> {
    let named = |name: &&str| (name.to_string(), currency.to_string());
    names.iter().map(named).collect()
}

// DEM-010 — the demo holds the shares its dataset names: 120 Atlas in the PEA.
#[tokio::test(flavor = "multi_thread")]
async fn dem_010_the_demo_holds_whole_shares() {
    let (uc, switch, _folder) = use_case("FR");
    uc.open(None).await.unwrap();
    let demo = switch.demo().unwrap();
    let first_purchase = sqlx::query_scalar::<_, i64>(
        "SELECT quantity FROM transactions WHERE transaction_type = 'Purchase' ORDER BY date LIMIT 1",
    );
    let bought = first_purchase
        .fetch_one(&demo.services.app_state.db.pool)
        .await
        .unwrap();
    assert_eq!(
        bought as i128,
        120 * crate::shared::domain::quantity::QUANTITY_UNIT
    );
}

// DEM-S1, DEM-010A — a German portfolio opens the German demo: a Depot bought into every
// month and a cash account that earned interest, in euros, up to the demo's date.
#[tokio::test(flavor = "multi_thread")]
async fn dem_s1_a_german_portfolio_opens_the_german_demo() {
    let (uc, switch, _folder) = use_case("DE");
    uc.open(None).await.unwrap();
    assert_eq!(
        accounts(&switch).await,
        in_currency("EUR", &["Depot", "Tagesgeld"])
    );
    let demo = switch.demo().unwrap();
    let kept = settings_of(&demo.services.currency).await;
    assert_eq!(kept, (Some("DE".to_string()), "EUR".to_string()));

    let recorded = |kind: &'static str| {
        let pool = demo.services.app_state.db.pool.clone();
        async move {
            sqlx::query_as::<_, (i64, String)>(
                "SELECT COUNT(*), MAX(date) FROM transactions WHERE transaction_type = ?",
            )
            .bind(kind)
            .fetch_one(&pool)
            .await
            .unwrap()
        }
    };
    // Two stocks, then two ETFs in each of the forty months from March 2023.
    assert_eq!(recorded("Purchase").await, (82, "2026-06-01".to_string()));
    assert_eq!(recorded("Interest").await, (14, "2026-06-28".to_string()));
    // Paid on the 120 shares left since sixty of them were sold in October 2025.
    let last_dividend: i64 = sqlx::query_scalar(
        "SELECT total_amount FROM transactions
         WHERE transaction_type = 'Dividend' AND date = '2026-06-06'",
    )
    .fetch_one(&demo.services.app_state.db.pool)
    .await
    .unwrap();
    assert_eq!(last_dividend, 54_000_000);
}

// DEM-S2, DEM-010A, DEM-012 — a British portfolio opens the British demo, in pounds sterling
// whatever the user's own reference currency.
#[tokio::test(flavor = "multi_thread")]
async fn dem_s2_a_british_portfolio_opens_the_british_demo() {
    let (uc, switch, _folder) = use_case("GB");
    uc.open(None).await.unwrap();
    let names = ["General Investment Account", "SIPP", "Stocks & Shares ISA"];
    assert_eq!(accounts(&switch).await, in_currency("GBP", &names));
    let demo = switch.demo().unwrap();
    let held = demo
        .services
        .app_state
        .account_service
        .get_all()
        .await
        .unwrap();
    let mut wrappers: Vec<_> = held.into_iter().filter_map(|a| a.wrapper).collect();
    wrappers.sort();
    assert_eq!(wrappers, ["brokerage", "brokerage", "pension"]);
    let kept = settings_of(&demo.services.currency).await;
    assert_eq!(kept, (Some("GB".to_string()), "GBP".to_string()));
}

// DEM-S3, DEM-011 — another country has no demo, whatever the computer's language: opening is
// refused.
#[tokio::test(flavor = "multi_thread")]
async fn dem_s3_a_belgian_portfolio_has_no_demo() {
    let (uc, switch, _folder) = use_case("BE");
    let state = uc.state("fr-BE").await;
    assert!(!state.available);
    assert!(!state.welcome_available);
    for language in [None, Some("fr-BE")] {
        assert_eq!(uc.open(language).await, Err(DemoError::NotAvailable));
    }
    assert!(!switch.is_open());
}

/// The demo of a portfolio with no country chosen.
fn before_a_country() -> (DemoPortfolio, Arc<PortfolioSwitch>, tempfile::TempDir) {
    let folder = tempfile::tempdir().unwrap();
    let switch = Arc::new(PortfolioSwitch::default());
    let source = chosen(None);
    let uc = DemoPortfolio::new(Arc::clone(&switch), folder.path().to_path_buf(), source);
    (uc, switch, folder)
}

// DEM-S4, DEM-011A-E1 — before a country is chosen, the welcome opens the demo of the
// computer's language, and still offers it once left.
#[tokio::test(flavor = "multi_thread")]
async fn dem_s4_the_welcome_opens_the_demo_of_the_computers_language() {
    let (uc, switch, _folder) = before_a_country();
    for (language, first, count) in [
        ("de-DE", "Depot", 2),
        ("en-GB", "General Investment Account", 3),
    ] {
        assert!(uc.state(language).await.welcome_available);
        uc.open(Some(language)).await.unwrap();
        let shown = accounts(&switch).await;
        assert_eq!((shown[0].0.as_str(), shown.len()), (first, count));
        uc.leave().unwrap();
        assert!(uc.state(language).await.welcome_available);
    }
}

// DEM-S5 — a computer in American English: the welcome offers none, and opens none.
#[tokio::test(flavor = "multi_thread")]
async fn dem_s5_the_welcome_offers_none_in_american_english() {
    let (uc, switch, _folder) = before_a_country();
    assert!(!uc.state("en-US").await.welcome_available);
    assert_eq!(uc.open(Some("en-US")).await, Err(DemoError::NotAvailable));
    assert!(!switch.is_open());
}

// DEM-S6, ACC-041H — France chosen on a German computer: the welcome opens France's.
#[tokio::test(flavor = "multi_thread")]
async fn dem_s6_a_country_chosen_wins_over_the_computers_language() {
    let (uc, switch, _folder) = use_case("FR");
    uc.open(Some("de-DE")).await.unwrap();
    let names = ["Assurance vie", "Compte-titres", "PEA"];
    assert_eq!(accounts(&switch).await, in_currency("EUR", &names));
}

// DEM-011 — a country that cannot be read has no demo, from the welcome either.
#[tokio::test(flavor = "multi_thread")]
async fn dem_011_a_country_that_cannot_be_read_has_no_demo() {
    let unreadable = settings(|| Err(anyhow::anyhow!("unreadable")));
    let folder = tempfile::tempdir().unwrap();
    let switch = Arc::new(PortfolioSwitch::default());
    let uc = DemoPortfolio::new(switch, folder.path().to_path_buf(), unreadable);
    let state = uc.state("fr").await;
    assert!(!state.available && !state.welcome_available);
    assert_eq!(uc.open(Some("fr")).await, Err(DemoError::NotAvailable));
}

// DEM-019 — opening twice and leaving twice are refused, and change nothing.
#[tokio::test(flavor = "multi_thread")]
async fn dem_019_opening_twice_and_leaving_twice_are_refused() {
    let (uc, switch, _folder) = use_case("FR");
    assert_eq!(uc.leave(), Err(DemoError::NotOpen));
    uc.open(None).await.unwrap();
    assert_eq!(uc.open(None).await, Err(DemoError::AlreadyOpen));
    assert!(switch.is_open());
    uc.leave().unwrap();
    assert_eq!(uc.leave(), Err(DemoError::NotOpen));
    assert!(!switch.is_open());
}

// DEM-020 — the demo's database is read-only: nothing can be written in it.
#[tokio::test(flavor = "multi_thread")]
async fn dem_020_the_demo_database_takes_no_write() {
    let (uc, switch, _folder) = use_case("FR");
    uc.open(None).await.unwrap();
    let demo = switch.demo().unwrap();
    let written = sqlx::query("DELETE FROM accounts")
        .execute(&demo.services.app_state.db.pool)
        .await;
    assert!(written.is_err());
}

// DEM-016, DEM-017-E1 — through the switch, a read answers from the demo, at its date.
#[tokio::test(flavor = "multi_thread")]
async fn dem_016_dem_017_a_read_answers_from_the_demo_at_its_date() {
    let (uc, switch, _folder) = use_case("FR");
    uc.open(None).await.unwrap();
    let mine = tempfile::tempdir().unwrap();
    let user = DemoServices::over(Arc::new(
        Database::new(mine.path().to_path_buf()).await.unwrap(),
    ));
    let user = &user.account_summary;
    let read = crate::in_portfolio!(switch, user, account_summary, |summaries| {
        summaries.get_account_summaries().await
    });
    let read = read.unwrap();
    assert_eq!(read.summaries.len(), 3);
    // DEM-017-E1 — the demo's read takes its date as today, so its year to date stops
    // there; the user's read takes this computer's.
    let read_at = crate::in_portfolio!(switch, user, account_summary, |_summaries| {
        crate::core::today()
    });
    assert_eq!(read_at, demo_date());
    // DEM-013 — once the demo is left, the same read answers from the user's portfolio.
    uc.leave().unwrap();
    let mine = crate::in_portfolio!(switch, user, account_summary, |summaries| {
        summaries.get_account_summaries().await
    });
    let mine = mine.unwrap();
    assert!(mine.summaries.is_empty());
    let read_at = crate::in_portfolio!(switch, user, account_summary, |_summaries| {
        crate::core::today()
    });
    assert_eq!(read_at, chrono::Local::now().date_naive());
}

// DEM-018 — opening publishes `DemoOpened`, leaving `DemoLeft`; a refused one publishes
// nothing.
#[tokio::test(flavor = "multi_thread")]
async fn dem_018_opening_and_leaving_are_published() {
    let (demo, _switch, _folder) = use_case("FR");
    let bus = Arc::new(SideEffectEventBus::new());
    let mut events = bus.subscribe();
    let demo = demo.with_event_bus(Arc::clone(&bus));
    demo.open(None).await.unwrap();
    let _ = demo.open(None).await;
    demo.leave().unwrap();
    let _ = demo.leave();
    assert_eq!(events.drain(), vec![Event::DemoOpened, Event::DemoLeft]);
}

// DEM-019A — a demo that cannot be made is refused, and the user's portfolio stays open.
#[tokio::test(flavor = "multi_thread")]
async fn dem_019a_a_demo_that_cannot_be_made_is_refused() {
    let place = tempfile::tempdir().unwrap();
    // A file where the demos' folder should be: nothing can be made under it.
    let not_a_folder = place.path().join("taken");
    std::fs::write(&not_a_folder, b"").unwrap();
    let switch = Arc::new(PortfolioSwitch::default());
    let demo = DemoPortfolio::new(Arc::clone(&switch), not_a_folder, chosen(Some("FR")));
    assert_eq!(demo.open(None).await, Err(DemoError::Unreadable));
    assert!(!switch.is_open());
}

// DEM-015 — a demo a previous run left behind is removed at launch; nothing else is.
#[tokio::test(flavor = "multi_thread")]
async fn dem_015_a_demo_left_behind_is_removed_at_launch() {
    let (demo, _switch, folder) = use_case("FR");
    let leftover = folder.path().join("folioneer-demo-left-behind");
    std::fs::create_dir_all(leftover.join("inner")).unwrap();
    let other = folder.path().join("someone-else");
    std::fs::create_dir_all(&other).unwrap();
    demo.sweep_leftovers();
    assert!(!leftover.exists());
    assert!(other.exists());
}

// DEM-012 — leaving the demo removes it, and its folder with it.
#[tokio::test(flavor = "multi_thread")]
async fn dem_012_leaving_removes_the_demo() {
    let (uc, switch, folder) = use_case("FR");
    uc.open(None).await.unwrap();
    uc.leave().unwrap();
    assert!(switch.demo().is_none());
    let left = std::fs::read_dir(folder.path()).unwrap().count();
    assert_eq!(left, 0);
}

/// The user's own services, over a database in `folder`.
async fn users(folder: &tempfile::TempDir) -> DemoServices {
    let db = Database::new(folder.path().to_path_buf()).await.unwrap();
    DemoServices::over(Arc::new(db))
}

// DEM-012-E1, DEM-S2 — opening and leaving change neither the user's accounts nor the
// portfolio's settings, still those of a portfolio that never chose.
#[tokio::test(flavor = "multi_thread")]
async fn dem_012_e1_the_users_portfolio_and_settings_stay_as_they_were() {
    let mine = tempfile::tempdir().unwrap();
    let user = users(&mine).await;
    let folder = tempfile::tempdir().unwrap();
    let switch = Arc::new(PortfolioSwitch::default());
    let uc = DemoPortfolio::new(
        Arc::clone(&switch),
        folder.path().to_path_buf(),
        Arc::clone(&user.currency),
    );
    uc.open(Some("en-GB")).await.unwrap();
    uc.leave().unwrap();
    assert_eq!(settings_of(&user.currency).await, (None, "EUR".to_string()));
    let own = user.app_state.account_service.get_all().await.unwrap();
    assert!(own.is_empty());
}

// DEM-019B — an action under way when the demo opens ends on the user's portfolio.
#[tokio::test(flavor = "multi_thread")]
async fn dem_019b_an_action_under_way_ends_on_the_users_portfolio() {
    let mine = tempfile::tempdir().unwrap();
    let user = users(&mine).await;
    let (uc, switch, _folder) = use_case("FR");
    let state = &user.app_state;
    let recorded = crate::in_portfolio!(switch, state, app_state, |state| {
        uc.open(None).await.unwrap();
        let service = &state.account_service;
        service
            .create("Mine".into(), String::new(), "EUR".into(), false)
            .await
    });
    recorded.unwrap();
    assert_eq!(accounts(&switch).await.len(), 3);
    uc.leave().unwrap();
    let own = user.app_state.account_service.get_all().await.unwrap();
    assert_eq!(own.len(), 1);
}

// DEM-031 — while the demo is open, a launch's fetch prices what the user's portfolio holds,
// and the demo's prices stay those of its date.
#[tokio::test(flavor = "multi_thread")]
async fn dem_031_a_launch_fetch_goes_on_for_the_users_portfolio() {
    use crate::context::asset::{MockPriceProvider, Quote, SqliteAssetPriceRepository};
    use crate::use_cases::market_data::asset_price_fetch::dispatcher::Dispatcher;
    use crate::use_cases::market_data::asset_price_fetch::{
        AssetPriceFetchUseCase, FetchGuard, FetchTrigger,
    };
    let mine = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::new(mine.path().to_path_buf()).await.unwrap());
    // The user's portfolio is given the French demo's own holdings.
    record(Demo::France, &db).await.unwrap();
    let user = DemoServices::over(Arc::clone(&db));
    let mut provider = MockPriceProvider::new();
    provider.expect_fetch_price().returning(|_| {
        let date = Some(crate::shared::domain::iso_date::day("2026-12-23"));
        Ok(Some(Quote {
            price: 1_000_000,
            date,
        }))
    });
    let bus = Arc::new(SideEffectEventBus::new());
    let fetch = AssetPriceFetchUseCase::new(
        Arc::clone(&user.app_state.account_service),
        Arc::clone(&user.app_state.asset_service) as _,
        Arc::new(FetchGuard::new()),
        Arc::new(Dispatcher::new(
            Arc::new(provider),
            Arc::new(SqliteAssetPriceRepository::new(db.pool.clone())),
            Arc::clone(&bus),
            Arc::new(|| "2026-12-23".parse().unwrap()),
        )),
        Arc::clone(&user.currency),
    );
    let (uc, switch, _folder) = use_case("FR");
    uc.open(None).await.unwrap();

    let mut events = bus.subscribe();
    fetch.fetch_all(FetchTrigger::Launch).await.unwrap();
    let completed = async {
        while let Some(event) = events.next().await {
            if matches!(event, Event::AssetPriceFetchCompleted { .. }) {
                return;
            }
        }
    };
    tokio::time::timeout(std::time::Duration::from_secs(20), completed)
        .await
        .unwrap();

    let latest = |pool: sqlx::SqlitePool| async move {
        let read = sqlx::query_scalar::<_, String>("SELECT MAX(date) FROM asset_prices");
        read.fetch_one(&pool).await.unwrap()
    };
    let demo = switch.demo().unwrap();
    assert_eq!(latest(db.pool.clone()).await, "2026-12-23");
    assert_eq!(
        latest(demo.services.app_state.db.pool.clone()).await,
        "2026-06-30"
    );
}
