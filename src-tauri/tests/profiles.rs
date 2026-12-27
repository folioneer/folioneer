//! Integration tests for profiles (PFL spec): the default profile, a profile created, renamed
//! and removed, an account moved, names unique within a profile, no transfer across profiles.
//!
//! Exercises the full stack through the public `folioneer_lib` API — `ProfileService`,
//! `ProfileMoveUseCase`, `TransferUseCase` — over real in-memory SQLite. No mocks (test-rules.md
//! Tier 3). The portfolio is invented data.

#[path = "common/day.rs"]
mod day;
use day::day;
use folioneer_lib::context::account::AccountEntry;
use folioneer_lib::context::account::EntryDate;
use folioneer_lib::context::account::{
    AccountError, AccountService, SqliteAccountRepository, SqliteHoldingRepository,
    SqliteTransactionRepository,
};
use folioneer_lib::context::asset::{
    AssetClass, AssetService, CreateAssetDTO, SqliteAssetCategoryRepository,
    SqliteAssetPriceRepository, SqliteAssetRepository, SYSTEM_CATEGORY_ID,
};
use folioneer_lib::context::currency::{
    CurrencyService, SqliteCurrencyPairRepository, SqliteCurrencyRateRepository,
};
use folioneer_lib::context::profile::{
    across_profiles, within_profile, ProfileError, ProfileService, SqliteProfileRepository,
    DEFAULT_PROFILE_ID,
};
use folioneer_lib::core::SideEffectEventBus;
use folioneer_lib::shared::domain::quantity::from_surface;
use folioneer_lib::shared::infrastructure::container::ProfilesFromService;
use folioneer_lib::shared::infrastructure::uow::SqliteTransactionManager;
use folioneer_lib::use_cases::market_data::price_freshness::PriceFreshnessUseCase;
use folioneer_lib::use_cases::market_data::shared::price_fetch_log::SqlitePriceFetchLogRepository;
use folioneer_lib::use_cases::performance::global_performance::GlobalPerformanceUseCase;
use folioneer_lib::use_cases::portfolio::account_creation::AccountCreationUseCase;
use folioneer_lib::use_cases::portfolio::account_summary::AccountSummaryUseCase;
use folioneer_lib::use_cases::portfolio::profile_move::{ProfileMoveError, ProfileMoveUseCase};
use folioneer_lib::use_cases::portfolio::profile_overview::ProfileOverviewUseCase;
use folioneer_lib::use_cases::shared::name_lookup::find_account_by_name;
use folioneer_lib::use_cases::transaction::cash::CashUseCase;
use folioneer_lib::use_cases::transaction::trade::TradeUseCase;
use folioneer_lib::use_cases::transaction::transfer::{
    CashTransferEntry, TransferError, TransferFigures, TransferUseCase,
};
use std::sync::Arc;

fn micro(v: i64) -> i64 {
    v * 1_000_000
}

struct Ctx {
    bus: Arc<SideEffectEventBus>,
    pool: sqlx::SqlitePool,
    currencies: Arc<CurrencyService>,
    creation: AccountCreationUseCase,
    accounts: Arc<AccountService>,
    profiles: Arc<ProfileService>,
    moving: ProfileMoveUseCase,
    assets: Arc<AssetService>,
    trade: TradeUseCase,
    cash: CashUseCase,
    transfer: TransferUseCase,
}

async fn ctx() -> Ctx {
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .expect("test pool");
    sqlx::migrate!("./migrations")
        .run(&pool)
        .await
        .expect("migrations");
    let bus = Arc::new(SideEffectEventBus::new());
    let profiles = Arc::new(
        ProfileService::new(Box::new(SqliteProfileRepository::new(pool.clone())))
            .with_event_bus(Arc::clone(&bus)),
    );
    let accounts = Arc::new(
        AccountService::new(
            Box::new(SqliteAccountRepository::new(pool.clone())),
            Box::new(SqliteHoldingRepository::new(pool.clone())),
            Box::new(SqliteTransactionRepository::new(pool.clone())),
        )
        .with_event_bus(Arc::clone(&bus))
        .with_profiles(Arc::new(ProfilesFromService(Arc::clone(&profiles)))),
    );
    let assets = Arc::new(
        AssetService::new(
            Box::new(SqliteAssetRepository::new(pool.clone())),
            Box::new(SqliteAssetCategoryRepository::new(pool.clone())),
            Box::new(SqliteAssetPriceRepository::new(pool.clone())),
        )
        .with_event_bus(Arc::clone(&bus)),
    );
    let currencies = Arc::new(CurrencyService::new(
        Box::new(SqliteCurrencyPairRepository::new(pool.clone())),
        Box::new(SqliteCurrencyRateRepository::new(pool.clone())),
    ));
    Ctx {
        creation: AccountCreationUseCase::new(
            accounts.clone(),
            assets.clone(),
            Arc::new(SqliteTransactionManager::new(pool.clone())),
        ),
        profiles: profiles.clone(),
        moving: ProfileMoveUseCase::new(profiles, accounts.clone()),
        trade: TradeUseCase::new(accounts.clone(), assets.clone()),
        cash: CashUseCase::new(accounts.clone(), assets.clone()),
        transfer: TransferUseCase::new(accounts.clone(), assets.clone(), currencies.clone()),
        currencies,
        pool,
        bus,
        accounts,
        assets,
    }
}

async fn account(ctx: &Ctx, name: &str) -> String {
    ctx.accounts
        .create(name.into(), String::new(), "EUR".into(), false)
        .await
        .expect("account")
        .id
}

/// The profile the account is in, whichever is in use.
async fn profile_of(ctx: &Ctx, account_id: &str) -> String {
    across_profiles(ctx.accounts.get_by_id(account_id))
        .await
        .expect("read")
        .expect("account")
        .profile_id
}

// PFL-011 / PFL-013 / PFL-021 / PFL-023 — the default profile exists unnamed and holds the
// accounts, a new one included;
// it is listed first, with its count.
#[tokio::test]
async fn pfl_011_the_default_profile_holds_the_accounts() {
    let ctx = ctx().await;
    let id = account(&ctx, "PEA").await;
    assert_eq!(profile_of(&ctx, &id).await, DEFAULT_PROFILE_ID);
    ctx.profiles.create("Parent").await.expect("created");
    let listed = ctx.profiles.list().await.expect("listed");
    assert_eq!(listed.in_use, DEFAULT_PROFILE_ID);
    let seen: Vec<(Option<String>, u32)> = listed
        .profiles
        .iter()
        .map(|s| (s.profile.name.clone(), s.account_count))
        .collect();
    assert_eq!(seen, [(None, 1), (Some("Parent".into()), 0)]);
}

// #810 / PFL-020 — the case is ignored for every letter, an accented one included.
#[tokio::test]
async fn pfl_020_names_differing_only_in_accented_capitals_are_one_name() {
    let ctx = ctx().await;
    ctx.profiles.create("Élodie").await.expect("created");
    assert!(matches!(
        ctx.profiles.create("élodie").await,
        Err(ProfileError::ProfileNameAlreadyExists)
    ));
    assert!(matches!(
        ctx.profiles.rename(DEFAULT_PROFILE_ID, "éLODIE").await,
        Err(ProfileError::ProfileNameAlreadyExists)
    ));
}

// PFL-020 / PFL-030 — a name is trimmed and never empty, never another profile's, case
// ignored; the default profile is renamed; an unknown one is rejected.
#[tokio::test]
async fn pfl_020_a_profile_is_named_once() {
    let ctx = ctx().await;
    let parent = ctx.profiles.create("  Parent ").await.expect("created");
    assert_eq!(parent.name.as_deref(), Some("Parent"));
    assert!(matches!(
        ctx.profiles.create("   ").await,
        Err(ProfileError::ProfileNameEmpty)
    ));
    assert!(matches!(
        ctx.profiles.create("parent").await,
        Err(ProfileError::ProfileNameAlreadyExists)
    ));
    let renamed = ctx
        .profiles
        .rename(DEFAULT_PROFILE_ID, "Me")
        .await
        .expect("renamed");
    assert_eq!(renamed.name.as_deref(), Some("Me"));
    assert!(matches!(
        ctx.profiles.rename(DEFAULT_PROFILE_ID, "PARENT").await,
        Err(ProfileError::ProfileNameAlreadyExists)
    ));
    assert!(matches!(
        ctx.profiles.rename("nope", "Other").await,
        Err(ProfileError::ProfileNotFound { .. })
    ));
}

// PFL-031 / PFL-022 — an account moves with its history; to its own profile it changes
// nothing; two profiles may each hold an account of one name, never one profile.
#[tokio::test]
async fn pfl_031_an_account_moves_and_names_are_per_profile() {
    let ctx = ctx().await;
    let parent = ctx.profiles.create("Parent").await.expect("created").id;
    let mine = account(&ctx, "PEA").await;
    ctx.cash
        .record_deposit(
            &mine,
            EntryDate::on_the_day(day("2024-01-02")),
            micro(1_000),
            None,
        )
        .await
        .expect("deposit");
    ctx.moving
        .move_account(&mine, &parent)
        .await
        .expect("moved");
    assert_eq!(profile_of(&ctx, &mine).await, parent);
    // PFL-051B — read and moved again from the profile it is in now.
    let history = within_profile(
        parent.clone(),
        ctx.accounts.get_all_transactions_for_account(&mine),
    )
    .await
    .expect("history");
    assert_eq!(history.len(), 1);
    within_profile(parent.clone(), ctx.moving.move_account(&mine, &parent))
        .await
        .expect("in place");
    // PFL-022 — the default profile can now hold its own "PEA".
    let other = account(&ctx, "PEA").await;
    assert!(matches!(
        ctx.moving.move_account(&other, &parent).await,
        Err(ProfileMoveError::Account(AccountError::NameAlreadyExists))
    ));
    // #810 — a name differing only by the case of an accented letter is the same name.
    let accented = account(&ctx, "épargne").await;
    ctx.moving
        .move_account(&accented, &parent)
        .await
        .expect("moved");
    let capital = account(&ctx, "ÉPARGNE").await;
    assert!(matches!(
        ctx.moving.move_account(&capital, &parent).await,
        Err(ProfileMoveError::Account(AccountError::NameAlreadyExists))
    ));
    assert!(matches!(
        ctx.moving.move_account(&other, "nope").await,
        Err(ProfileMoveError::Profile(
            ProfileError::ProfileNotFound { .. }
        ))
    ));
}

// PFL-033 / PFL-051B — a transfer links two accounts of one profile: an account of another
// profile is an unknown one, and moving an account a transfer links is rejected.
#[tokio::test]
async fn pfl_033_no_transfer_across_profiles() {
    let ctx = ctx().await;
    let parent = ctx.profiles.create("Parent").await.expect("created").id;
    let acme = ctx
        .assets
        .create_asset(CreateAssetDTO {
            kind: None,
            name: "Acme".into(),
            reference: "ACM".into(),
            isin: None,
            class: AssetClass::Stocks,
            currency: "EUR".into(),
            risk_level: 3,
            category_id: SYSTEM_CATEGORY_ID.into(),
            exchange: None,
            interest_bearing: false,
        })
        .await
        .expect("asset")
        .id;
    let from = account(&ctx, "Depot").await;
    let to = account(&ctx, "Depot 2").await;
    ctx.trade
        .open_holding(
            &from,
            acme.clone(),
            EntryDate::on_the_day(day("2024-01-02")),
            from_surface(micro(10)),
            micro(100),
            Some(1_000_000),
        )
        .await
        .expect("opening balance");
    let figures = || TransferFigures {
        date: EntryDate::on_the_day(day("2024-02-01")),
        quantity_sent: from_surface(micro(5)),
        quantity_received: from_surface(micro(5)),
        exchange_rate: None,
        note: None,
    };
    ctx.transfer
        .record_transfer(&from, &to, acme.clone(), figures())
        .await
        .expect("transfer within one profile");
    assert!(matches!(
        ctx.moving.move_account(&to, &parent).await,
        Err(ProfileMoveError::Account(
            AccountError::TransferAcrossProfiles
        ))
    ));
    let elsewhere = account(&ctx, "Elsewhere").await;
    ctx.moving
        .move_account(&elsewhere, &parent)
        .await
        .expect("moved");
    assert!(matches!(
        ctx.transfer
            .record_transfer(&from, &elsewhere, acme, figures())
            .await,
        Err(TransferError::Account(AccountError::AccountNotFound { account_id })) if account_id == elsewhere
    ));
}

// TRF-071 / PFL-033 — a cash transfer links two accounts of one profile as any transfer:
// an account of another profile is an unknown one, and moving an account it links is rejected.
#[tokio::test]
async fn trf_071_no_cash_transfer_across_profiles() {
    let ctx = ctx().await;
    let parent = ctx.profiles.create("Parent").await.expect("created").id;
    let from = account(&ctx, "Current").await;
    let to = account(&ctx, "Savings").await;
    ctx.cash
        .record_deposit(
            &from,
            EntryDate::on_the_day(day("2024-01-02")),
            micro(1_000),
            None,
        )
        .await
        .expect("deposit");
    let entry = || CashTransferEntry {
        date: EntryDate::on_the_day(day("2024-02-01")),
        amount: micro(100),
        exchange_rate: None,
        note: None,
    };
    ctx.transfer
        .record_cash_transfer(&from, &to, entry())
        .await
        .expect("cash transfer within one profile");
    assert!(matches!(
        ctx.moving.move_account(&to, &parent).await,
        Err(ProfileMoveError::Account(
            AccountError::TransferAcrossProfiles
        ))
    ));
    let elsewhere = account(&ctx, "Elsewhere").await;
    ctx.moving
        .move_account(&elsewhere, &parent)
        .await
        .expect("moved");
    assert!(matches!(
        ctx.transfer
            .record_cash_transfer(&from, &elsewhere, entry())
            .await,
        Err(TransferError::Account(AccountError::AccountNotFound { account_id })) if account_id == elsewhere
    ));
}

// PFL-040 — only an empty profile is removed; never the default one; an unknown one is
// rejected.
#[tokio::test]
async fn pfl_040_only_an_empty_profile_is_removed() {
    let ctx = ctx().await;
    let parent = ctx.profiles.create("Parent").await.expect("created").id;
    let id = account(&ctx, "PEA").await;
    ctx.moving.move_account(&id, &parent).await.expect("moved");
    assert!(matches!(
        ctx.profiles.remove(&parent).await,
        Err(ProfileError::ProfileNotEmpty)
    ));
    assert!(matches!(
        ctx.profiles.remove(DEFAULT_PROFILE_ID).await,
        Err(ProfileError::DefaultProfileKept)
    ));
    within_profile(
        parent.clone(),
        ctx.moving.move_account(&id, DEFAULT_PROFILE_ID),
    )
    .await
    .expect("moved back");
    ctx.profiles.remove(&parent).await.expect("removed");
    assert!(matches!(
        ctx.profiles.remove(&parent).await,
        Err(ProfileError::ProfileNotFound { .. })
    ));
}

// PFL-012 / PFL-032 — the profile in use is the default one until another is chosen;
// choosing an unknown one is rejected, choosing the one in use changes nothing.
#[tokio::test]
async fn pfl_032_the_profile_in_use_is_chosen() {
    let ctx = ctx().await;
    assert_eq!(
        ctx.profiles.in_use().await.expect("read"),
        DEFAULT_PROFILE_ID
    );
    let parent = ctx.profiles.create("Parent").await.expect("created").id;
    ctx.profiles.choose(&parent).await.expect("chosen");
    ctx.profiles.choose(&parent).await.expect("chosen again");
    assert_eq!(ctx.profiles.list().await.expect("listed").in_use, parent);
    assert!(matches!(
        ctx.profiles.choose("nope").await,
        Err(ProfileError::ProfileNotFound { .. })
    ));
    assert_eq!(ctx.profiles.in_use().await.expect("read"), parent);
}

// PFL-014 — a profile in use that is removed gives way to the default profile.
#[tokio::test]
async fn pfl_014_a_profile_in_use_removed_gives_way_to_the_default() {
    let ctx = ctx().await;
    let parent = ctx.profiles.create("Parent").await.expect("created").id;
    ctx.profiles.choose(&parent).await.expect("chosen");
    ctx.profiles.remove(&parent).await.expect("removed");
    assert_eq!(
        ctx.profiles.in_use().await.expect("read"),
        DEFAULT_PROFILE_ID
    );
}

// PFL-021 / PFL-031 — a profile removed between the check of an account's creation or move
// and its write leaves the account naming a profile that is gone: it reads in the default one.
#[tokio::test]
async fn pfl_021_an_account_whose_profile_went_meanwhile_reads_in_the_default_one() {
    let ctx = ctx().await;
    let id = account(&ctx, "PEA").await;
    sqlx::query("UPDATE accounts SET profile_id = 'gone-meanwhile' WHERE id = ?")
        .bind(&id)
        .execute(&ctx.pool)
        .await
        .expect("the account names a profile that is gone");

    assert_eq!(profile_of(&ctx, &id).await, DEFAULT_PROFILE_ID);
    let listed = ctx.profiles.list().await.expect("listed");
    let counts: Vec<u32> = listed.profiles.iter().map(|s| s.account_count).collect();
    assert_eq!(counts, [1]);
    let in_use = ctx.accounts.get_all().await.expect("the accounts in use");
    assert_eq!(in_use.len(), 1);
}

// PFL-021 — a new account goes into the profile in use, or the one given; an unknown one
// given is rejected and creates nothing.
#[tokio::test]
async fn pfl_021_a_new_account_goes_into_the_profile_in_use() {
    let ctx = ctx().await;
    let parent = ctx.profiles.create("Parent").await.expect("created").id;
    ctx.profiles.choose(&parent).await.expect("chosen");
    let create = |name: &'static str, profile: Option<String>| {
        ctx.creation.create_with_method(
            AccountEntry {
                name: name.into(),
                bank_name: String::new(),
                currency: "EUR".into(),
                management_fees_enabled: false,
                country: None,
                wrapper: None,
            },
            None,
            profile,
            None,
        )
    };
    let in_use = create("PEA", None).await.expect("created");
    assert_eq!(in_use.profile_id, parent);
    let given = create("PEA", Some(DEFAULT_PROFILE_ID.into()))
        .await
        .expect("PFL-022: the same name in another profile");
    assert_eq!(given.profile_id, DEFAULT_PROFILE_ID);
    assert!(matches!(
        create("Other", Some("nope".into())).await,
        Err(AccountError::ProfileNotFound { .. })
    ));
    let every = across_profiles(ctx.accounts.get_all()).await.expect("read");
    assert_eq!(every.len(), 2);
}

/// Two accounts named "PEA", the default profile's holding 1 000 and Parent's 300, with
/// Parent the profile in use; returns Parent's account.
async fn two_profiles_parent_in_use(ctx: &Ctx) -> String {
    let parent = ctx.profiles.create("Parent").await.expect("created").id;
    let mine = account(ctx, "PEA").await;
    ctx.cash
        .record_deposit(
            &mine,
            EntryDate::on_the_day(day("2024-01-02")),
            micro(1_000),
            None,
        )
        .await
        .expect("deposit");
    ctx.profiles.choose(&parent).await.expect("chosen");
    let theirs = ctx
        .creation
        .create_with_method(
            AccountEntry {
                name: "PEA".into(),
                bank_name: String::new(),
                currency: "EUR".into(),
                management_fees_enabled: false,
                country: None,
                wrapper: None,
            },
            None,
            None,
            None,
        )
        .await
        .expect("created in the profile in use")
        .id;
    ctx.cash
        .record_deposit(
            &theirs,
            EntryDate::on_the_day(day("2024-01-02")),
            micro(300),
            None,
        )
        .await
        .expect("deposit");
    theirs
}

// PFL-050 — the account summaries, their total and the global performance read the profile
// in use's accounts only.
#[tokio::test]
async fn pfl_050_figures_read_the_profile_in_use() {
    let ctx = ctx().await;
    let theirs = two_profiles_parent_in_use(&ctx).await;
    let summaries = AccountSummaryUseCase::new(
        ctx.accounts.clone(),
        ctx.assets.clone(),
        ctx.currencies.clone(),
    )
    .get_account_summaries()
    .await
    .expect("summaries");
    let ids: Vec<&str> = summaries.summaries.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(ids, [theirs.as_str()]);
    assert_eq!(summaries.total.total_global_value, micro(300));

    let performance = GlobalPerformanceUseCase::new(
        ctx.accounts.clone(),
        ctx.assets.clone(),
        ctx.currencies.clone(),
    )
    .get_global_performance(None, None)
    .await
    .expect("performance");
    assert_eq!(
        performance.yearly.last().map(|period| period.end_value),
        Some(micro(300))
    );
}

// PFL-051 / PFL-022 — the account list and a lookup by name read the profile in use's
// accounts: one name in two profiles is not ambiguous.
#[tokio::test]
async fn pfl_051_lists_and_lookups_read_the_profile_in_use() {
    let ctx = ctx().await;
    let theirs = two_profiles_parent_in_use(&ctx).await;
    let listed: Vec<String> = ctx
        .accounts
        .get_all_by_name()
        .await
        .expect("listed")
        .into_iter()
        .map(|a| a.id)
        .collect();
    assert_eq!(listed, std::slice::from_ref(&theirs));
    let found = find_account_by_name(&ctx.accounts, "pea")
        .await
        .expect("found in the profile in use");
    assert_eq!(found.id, theirs);
    let every = across_profiles(ctx.accounts.get_all()).await.expect("read");
    assert_eq!(every.len(), 2);
}

async fn stock(ctx: &Ctx, name: &str) -> String {
    ctx.assets
        .create_asset(CreateAssetDTO {
            kind: None,
            name: name.into(),
            reference: name.to_uppercase(),
            isin: None,
            class: AssetClass::Stocks,
            currency: "EUR".into(),
            risk_level: 3,
            category_id: SYSTEM_CATEGORY_ID.into(),
            exchange: None,
            interest_bearing: false,
        })
        .await
        .expect("asset")
        .id
}

// PFL-050 / MKT-200 — the newest price date is that of the assets the profile in use's
// accounts hold.
#[tokio::test]
async fn pfl_050_the_newest_price_date_reads_the_profile_in_use() {
    let ctx = ctx().await;
    let parent = ctx.profiles.create("Parent").await.expect("created").id;
    let mine = account(&ctx, "Depot").await;
    let theirs = account(&ctx, "Their depot").await;
    ctx.moving
        .move_account(&theirs, &parent)
        .await
        .expect("moved");
    for (account_id, name, date) in [
        (&mine, "Acme", "2025-06-01"),
        (&theirs, "Bolt", "2025-03-01"),
    ] {
        let asset = stock(&ctx, name).await;
        across_profiles(ctx.trade.open_holding(
            account_id,
            asset.clone(),
            EntryDate::on_the_day(day("2024-01-02")),
            from_surface(micro(1)),
            micro(10),
            Some(1_000_000),
        ))
        .await
        .expect("opening balance");
        ctx.assets
            .record_asset_price_in_micros(&asset, day(date), micro(12))
            .await
            .expect("price");
    }
    let freshness = PriceFreshnessUseCase::new(
        ctx.accounts.clone(),
        ctx.assets.clone(),
        Arc::new(SqlitePriceFetchLogRepository::new(ctx.pool.clone())),
    );
    let read = |label: &'static str| {
        let freshness = &freshness;
        async move { freshness.read().await.expect(label).newest_price_date }
    };
    assert_eq!(read("default in use").await, Some(day("2025-06-01")));
    ctx.profiles.choose(&parent).await.expect("chosen");
    assert_eq!(read("parent in use").await, Some(day("2025-03-01")));
}

// PFL-034 / PFL-032A — creating, renaming, choosing and removing a profile are signalled by
// `ProfileUpdated`, choosing the profile in use again by nothing; a move by `AccountUpdated`.
#[tokio::test]
async fn pfl_034_profile_changes_are_signalled() {
    use folioneer_lib::core::Event;
    let ctx = ctx().await;
    let mut rx = ctx.bus.subscribe();
    let parent = ctx.profiles.create("Parent").await.expect("created").id;
    assert_eq!(rx.drain(), [Event::ProfileUpdated]);
    ctx.profiles.rename(&parent, "Mum").await.expect("renamed");
    assert_eq!(rx.drain(), [Event::ProfileUpdated]);
    ctx.profiles.choose(&parent).await.expect("chosen");
    assert_eq!(rx.drain(), [Event::ProfileUpdated]);
    ctx.profiles.choose(&parent).await.expect("chosen again");
    assert_eq!(rx.drain(), []);
    ctx.profiles
        .choose(DEFAULT_PROFILE_ID)
        .await
        .expect("chosen");
    let id = account(&ctx, "PEA").await;
    rx.drain();
    ctx.moving.move_account(&id, &parent).await.expect("moved");
    assert!(rx.drain().contains(&Event::AccountUpdated));
    let other = ctx.profiles.create("Other").await.expect("created").id;
    rx.drain();
    ctx.profiles.remove(&other).await.expect("removed");
    assert_eq!(rx.drain(), [Event::ProfileUpdated]);
}

// PFL-055 — every profile with its own value, computed within it; a profile without an
// account is worth 0 with no performance; no row adds profiles together.
#[tokio::test]
async fn pfl_055_every_profile_has_its_own_figures() {
    let ctx = ctx().await;
    let theirs = two_profiles_parent_in_use(&ctx).await;
    let son = ctx.profiles.create("Son").await.expect("created").id;
    let overview = ProfileOverviewUseCase::new(
        ctx.profiles.clone(),
        ctx.accounts.clone(),
        ctx.assets.clone(),
        ctx.currencies.clone(),
    )
    .read()
    .await
    .expect("overview");
    let parent = ctx
        .accounts
        .get_by_id(&theirs)
        .await
        .expect("read")
        .expect("account")
        .profile_id;
    assert_eq!(overview.in_use, parent);
    assert_eq!(overview.currency, "EUR");
    let rows: Vec<(String, u32, i64)> = overview
        .rows
        .iter()
        .map(|row| (row.profile.id.clone(), row.account_count, row.value))
        .collect();
    assert_eq!(
        rows,
        [
            (DEFAULT_PROFILE_ID.to_string(), 1, micro(1_000)),
            (parent, 1, micro(300)),
            (son, 0, 0),
        ]
    );
    assert_eq!(overview.rows[2].ytd_performance_pct, None);
}

// PFL-055 / PRF-034 — a profile whose accounts started this year has a year-to-date
// percentage: the current month row's, as an account's (ACC-024). A deposit weighs by the
// days left after it (PRF-032): dated today, on 1 January, it gives no percentage yet.
#[tokio::test]
async fn pfl_055_a_profile_started_this_year_has_a_year_to_date_percentage() {
    let ctx = ctx().await;
    let today = jiff::ZonedDateTime::now().date();
    let start = today.first_of_year();
    let id = account(&ctx, "PEA").await;
    ctx.cash
        .record_deposit(&id, EntryDate::on_the_day(start), micro(1_000), None)
        .await
        .expect("deposit");
    let overview = ProfileOverviewUseCase::new(
        ctx.profiles.clone(),
        ctx.accounts.clone(),
        ctx.assets.clone(),
        ctx.currencies.clone(),
    )
    .read()
    .await
    .expect("overview");
    assert_eq!(
        overview.rows[0].ytd_performance_pct,
        (start < today).then_some(0)
    );
}

// ACC-050 — a holder is trimmed, an empty one clears it, the same one signals nothing; an
// unknown account is rejected.
#[tokio::test]
async fn acc_050_an_account_names_its_holder() {
    use folioneer_lib::core::Event;
    let ctx = ctx().await;
    let id = account(&ctx, "PEA").await;
    let mut rx = ctx.bus.subscribe();
    let named = ctx
        .accounts
        .set_holder(&id, Some("  Claire ".into()))
        .await
        .expect("named");
    assert_eq!(named.holder.as_deref(), Some("Claire"));
    assert!(rx.drain().contains(&Event::AccountUpdated));
    ctx.accounts
        .set_holder(&id, Some("Claire".into()))
        .await
        .expect("the same");
    assert_eq!(rx.drain(), []);
    let cleared = ctx
        .accounts
        .set_holder(&id, Some(" ".into()))
        .await
        .expect("cleared");
    assert_eq!(cleared.holder, None);
    assert!(matches!(
        ctx.accounts.set_holder("nope", None).await,
        Err(AccountError::AccountNotFound { .. })
    ));
}

// ACC-051 / ACC-052 — the summaries give the holders once, case ignored, and one holder's
// accounts on request, the total staying every account's; no figure reads the holder.
#[tokio::test]
async fn acc_051_the_holders_read_with_the_summaries() {
    let ctx = ctx().await;
    let claire = account(&ctx, "PEA").await;
    let marc = account(&ctx, "CTO").await;
    for (id, amount) in [(&claire, 1_000), (&marc, 300)] {
        ctx.cash
            .record_deposit(
                id,
                EntryDate::on_the_day(day("2024-01-02")),
                micro(amount),
                None,
            )
            .await
            .expect("deposit");
    }
    let summaries = AccountSummaryUseCase::new(
        ctx.accounts.clone(),
        ctx.assets.clone(),
        ctx.currencies.clone(),
    );
    let before = summaries.get_account_summaries().await.expect("before");
    ctx.accounts
        .set_holder(&claire, Some("Claire".into()))
        .await
        .expect("named");
    ctx.accounts
        .set_holder(&marc, Some("marc".into()))
        .await
        .expect("named");
    let all = summaries
        .get_account_summaries_for_holder(None)
        .await
        .expect("all");
    assert_eq!(all.holders, ["Claire", "marc"]);
    assert_eq!(
        all.total.total_global_value,
        before.total.total_global_value
    );
    let one = summaries
        .get_account_summaries_for_holder(Some("CLAIRE".into()))
        .await
        .expect("one holder");
    let ids: Vec<&str> = one.summaries.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(ids, [claire.as_str()]);
    assert_eq!(one.total.total_global_value, micro(1_300));
    assert_eq!(one.holders, ["Claire", "marc"]);
    // ACC-051A — a blank holder reads every account.
    let blank = summaries
        .get_account_summaries_for_holder(Some("  ".into()))
        .await
        .expect("blank");
    assert_eq!(blank.summaries.len(), 2);
}

// AGT-100 — work scoped to a profile (an AI agent's session) reads that profile as the one in
// use, whatever the window chose: its accounts, its lookups, and where it creates one.
#[tokio::test]
async fn agt_100_scoped_work_reads_its_profile_not_the_windows() {
    use folioneer_lib::context::profile::within_profile;
    let ctx = ctx().await;
    let parent = ctx.profiles.create("Parent").await.expect("created").id;
    let mine = account(&ctx, "PEA").await;
    let theirs = account(&ctx, "Livret A").await;
    ctx.moving
        .move_account(&theirs, &parent)
        .await
        .expect("moved");
    assert_eq!(
        ctx.profiles.in_use().await.expect("read"),
        DEFAULT_PROFILE_ID
    );

    let (listed, found, created) = within_profile(parent.clone(), async {
        let listed: Vec<String> = ctx
            .accounts
            .accounts_in_use()
            .await
            .expect("listed")
            .into_iter()
            .map(|a| a.id)
            .collect();
        let found = find_account_by_name(&ctx.accounts, "PEA").await.is_ok();
        let created = ctx
            .creation
            .create_with_method(
                AccountEntry {
                    name: "CTO".into(),
                    bank_name: String::new(),
                    currency: "EUR".into(),
                    management_fees_enabled: false,
                    country: None,
                    wrapper: None,
                },
                None,
                None,
                None,
            )
            .await
            .expect("created");
        (listed, found, created)
    })
    .await;
    assert_eq!(listed, [theirs]);
    assert!(
        !found,
        "the window's profile's account is not found in the scope"
    );
    assert_eq!(created.profile_id, parent);
    let outside: Vec<String> = ctx
        .accounts
        .accounts_in_use()
        .await
        .expect("listed")
        .into_iter()
        .map(|a| a.id)
        .collect();
    assert_eq!(outside, [mine]);
}

// AGT-100B — a session whose profile was removed meanwhile lists no account, and an account
// it creates is refused as one given an unknown profile.
#[tokio::test]
async fn agt_100b_a_removed_profile_lists_nothing_and_creates_nothing() {
    use folioneer_lib::context::profile::within_profile;
    let ctx = ctx().await;
    account(&ctx, "PEA").await;
    let gone = ctx.profiles.create("Gone").await.expect("created").id;
    ctx.profiles.remove(&gone).await.expect("removed");

    let (listed, created) = within_profile(gone, async {
        let listed = ctx.accounts.accounts_in_use().await.expect("listed");
        let created = ctx
            .creation
            .create_with_method(
                AccountEntry {
                    name: "CTO".into(),
                    bank_name: String::new(),
                    currency: "EUR".into(),
                    management_fees_enabled: false,
                    country: None,
                    wrapper: None,
                },
                None,
                None,
                None,
            )
            .await;
        (listed, created)
    })
    .await;
    assert!(listed.is_empty());
    assert!(
        created.is_err(),
        "an account in a removed profile is refused"
    );
}
