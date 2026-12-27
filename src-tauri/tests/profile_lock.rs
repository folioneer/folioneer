//! The lock between profiles (PFL-051B, PFL-051C): whatever names an account of another profile
//! than the one in use, or anything of it, is answered as if it did not exist; only the work
//! that serves every profile reaches them all.
//!
//! Exercises the full stack through the container the application is wired with, over real
//! in-memory SQLite. The portfolio is invented data.

#[path = "common/day.rs"]
mod day;

use folioneer_lib::context::account::AccountEntry;
use folioneer_lib::context::account::EntryDate;
use std::sync::Arc;

use day::day;
use folioneer_lib::context::account::{
    AccountError, FractionEntry, JournalFilter, TransactionType,
};
use folioneer_lib::context::asset::{AssetClass, CreateAssetDTO, SYSTEM_CATEGORY_ID};
use folioneer_lib::context::fee_schedule::{FeeFrequency, FeeScheduleError};
use folioneer_lib::context::profile::{across_profiles, DEFAULT_PROFILE_ID};
use folioneer_lib::shared::domain::quantity::from_surface;
use folioneer_lib::shared::infrastructure::container::AppContainer;
use folioneer_lib::use_cases::files::data_export::{DataExportUseCase, ExportFormat};
use folioneer_lib::use_cases::portfolio::account_creation::AccountCreationUseCase;
use folioneer_lib::use_cases::portfolio::account_deletion::AccountDeletionUseCase;
use folioneer_lib::use_cases::portfolio::account_details::AccountDetailsUseCase;
use folioneer_lib::use_cases::portfolio::profile_overview::ProfileOverviewUseCase;
use folioneer_lib::use_cases::transaction::cash::CashUseCase;
use folioneer_lib::use_cases::transaction::fee_generation::FeeGenerationOrchestrator;
use folioneer_lib::use_cases::transaction::fee_schedule::{
    FeeScheduleCommandError, FeeScheduleUseCase,
};
use folioneer_lib::use_cases::transaction::transfer::{CashTransferEntry, TransferUseCase};

fn micro(v: i64) -> i64 {
    v * 1_000_000
}

struct Ctx {
    services: AppContainer,
    fund: String,
    parents: String,
}

impl Ctx {
    async fn new() -> Self {
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .expect("test pool");
        sqlx::migrate!("./migrations")
            .run(&pool)
            .await
            .expect("migrations");
        let services = AppContainer::for_headless(pool);
        let fund = services
            .asset_service
            .create_asset(CreateAssetDTO {
                kind: None,
                name: "World Fund".to_string(),
                reference: "WORLD".to_string(),
                isin: None,
                class: AssetClass::Stocks,
                currency: "EUR".to_string(),
                risk_level: 3,
                category_id: SYSTEM_CATEGORY_ID.to_string(),
                exchange: None,
                interest_bearing: false,
            })
            .await
            .expect("asset")
            .id;
        let parents = services
            .profile_service
            .create("Parents")
            .await
            .expect("profile")
            .id;
        Self {
            services,
            fund,
            parents,
        }
    }

    async fn choose(&self, profile_id: &str) {
        self.services
            .profile_service
            .choose(profile_id)
            .await
            .expect("chosen");
    }

    /// An account of the profile in use holding cash and 10 units of the fund, held since
    /// 2 January 2024.
    async fn broker(&self, name: &str) -> String {
        let accounts = &self.services.account_service;
        let id = AccountCreationUseCase::new(
            Arc::clone(accounts) as _,
            Arc::clone(&self.services.asset_service) as _,
            Arc::clone(&self.services.transactions),
        )
        .create_with_method(
            AccountEntry {
                name: name.into(),
                bank_name: String::new(),
                currency: "EUR".into(),
                management_fees_enabled: true,
                country: None,
                wrapper: None,
            },
            None,
            None,
            None,
        )
        .await
        .expect("account")
        .id;
        self.cash()
            .record_deposit(
                &id,
                EntryDate::on_the_day(day("2024-01-02")),
                micro(1_000),
                None,
            )
            .await
            .expect("deposit");
        accounts
            .open_holding(
                &id,
                self.fund.clone(),
                EntryDate::on_the_day(day("2024-01-02")),
                from_surface(micro(10)),
                micro(100),
                1_000_000,
            )
            .await
            .expect("opening balance");
        id
    }

    /// One free share of the fund received in the account: the operation's id.
    async fn free_shares(&self, account_id: &str) -> String {
        self.services
            .account_service
            .record_free_shares(
                account_id,
                self.fund.clone(),
                EntryDate::on_the_day(day("2024-06-01")),
                from_surface(micro(1)),
                None,
            )
            .await
            .expect("free shares")
            .id
    }

    fn schedules(&self) -> FeeScheduleUseCase {
        FeeScheduleUseCase::new(
            Arc::clone(&self.services.account_service),
            Arc::clone(&self.services.fee_schedules),
        )
    }

    fn cash(&self) -> CashUseCase {
        CashUseCase::new(
            Arc::clone(&self.services.account_service),
            Arc::clone(&self.services.asset_service) as _,
        )
    }

    /// Everything the account holds, whatever the profile in use.
    async fn written(&self, account_id: &str) -> String {
        let accounts = &self.services.account_service;
        let schedules = self.schedules();
        across_profiles(async {
            let account = accounts.get_by_id(account_id).await.expect("read");
            let holdings = accounts
                .get_holdings_for_account(account_id)
                .await
                .expect("holdings");
            let transactions = accounts
                .get_all_transactions_for_account(account_id)
                .await
                .expect("transactions");
            let notes = self
                .services
                .holding_notes
                .get_holding_notes(account_id)
                .await
                .expect("notes");
            let schedule = schedules
                .get_fee_schedule(account_id, &self.fund)
                .await
                .expect("schedule");
            assert!(!transactions.is_empty() && !notes.is_empty() && schedule.is_some());
            format!("{account:?}{holdings:?}{transactions:?}{notes:?}{schedule:?}")
        })
        .await
    }
}

fn naming(fund: &str, operation: &str) -> FractionEntry {
    FractionEntry {
        asset_id: fund.to_string(),
        date: EntryDate::on_the_day(day("2024-06-18")),
        quantity: from_surface(500_000),
        cash: micro(5),
        operation_group_id: None,
        operation_id: Some(operation.to_string()),
        note: None,
    }
}

fn not_found<T>(answer: Result<T, AccountError>) -> bool {
    matches!(answer, Err(AccountError::AccountNotFound { .. }))
}

// PFL-S2 — the account read in one profile is not there from another, nor is anything of it,
// read or written; back in its own, it holds all it held.
#[tokio::test]
async fn pfl_s2_an_account_of_another_profile_does_not_exist() {
    let ctx = Ctx::new().await;
    let accounts = Arc::clone(&ctx.services.account_service);
    let schedules = ctx.schedules();
    let broker = ctx.broker("Broker").await;
    let fund = ctx.fund.as_str();
    ctx.services
        .holding_notes
        .upsert_holding_note(&broker, fund.into(), "Keep".into(), None, None)
        .await
        .expect("note");
    schedules
        .create_fee_schedule(
            &broker,
            fund.into(),
            1_000_000,
            FeeFrequency::Monthly,
            day("2024-01-01"),
            None,
        )
        .await
        .expect("schedule");
    let transaction = accounts
        .get_all_transactions_for_account(&broker)
        .await
        .expect("read")
        .remove(0);
    let before = ctx.written(&broker).await;

    ctx.choose(&ctx.parents).await;

    // Read.
    let account = accounts.get_by_id(&broker).await.expect("read");
    assert!(account.is_none());
    let listed = accounts.get_all().await.expect("read");
    assert!(listed.is_empty());
    let holdings = accounts
        .get_holdings_for_account(&broker)
        .await
        .expect("read");
    assert!(holdings.is_empty());
    let holding = accounts
        .get_holding_by_account_asset(&broker, fund)
        .await
        .expect("read");
    assert!(holding.is_none());
    let read = accounts
        .get_transaction_by_id(&transaction.id)
        .await
        .expect("read");
    assert!(read.is_none());
    let history = accounts
        .get_all_transactions_for_account(&broker)
        .await
        .expect("read");
    assert!(history.is_empty());
    let of_the_fund = accounts
        .get_transactions(&broker, fund)
        .await
        .expect("read");
    assert!(of_the_fund.is_empty());
    let journal = accounts
        .get_account_journal(&broker, &JournalFilter::default())
        .await
        .expect("read");
    assert!(journal.rows.is_empty());
    let assets = accounts
        .get_asset_ids_for_account(&broker)
        .await
        .expect("read");
    assert!(assets.is_empty());
    let counts = accounts.get_deletion_summary(&broker).await.expect("read");
    assert_eq!(counts, (0, 0));
    let held = accounts
        .held_on_or_before(&broker, fund, day("2024-06-01"))
        .await
        .expect("read");
    assert!(!held);
    let snapshot = accounts
        .holding_snapshot_as_of(&broker, fund, day("2024-06-01"))
        .await
        .expect("read");
    assert_eq!(snapshot.quantity, 0);
    let notes = ctx
        .services
        .holding_notes
        .get_holding_notes(&broker)
        .await
        .expect("read");
    assert!(notes.is_empty());
    let schedule = schedules
        .get_fee_schedule(&broker, fund)
        .await
        .expect("read");
    assert!(schedule.is_none());
    // The rates of its active schedules are read with its details.
    let details = AccountDetailsUseCase::new(
        Arc::clone(&accounts) as _,
        Arc::clone(&ctx.services.asset_service) as _,
        Arc::clone(&ctx.services.currency_service),
    )
    .with_fee_schedules(Arc::clone(&ctx.services.fee_schedules))
    .get_account_details(&broker, None)
    .await;
    assert!(not_found(details));

    // Written.
    let deposit = ctx
        .cash()
        .record_deposit(
            &broker,
            EntryDate::on_the_day(day("2024-02-01")),
            micro(1),
            None,
        )
        .await;
    assert!(deposit.is_err());
    let opened = accounts
        .open_holding(
            &broker,
            fund.into(),
            EntryDate::on_the_day(day("2024-02-01")),
            from_surface(micro(1)),
            micro(100),
            1_000_000,
        )
        .await;
    assert!(not_found(opened));
    let cancelled = accounts.cancel_transaction(&broker, &transaction.id).await;
    assert!(not_found(cancelled));
    let renamed = accounts
        .update(
            broker.clone(),
            "Mine".into(),
            String::new(),
            "EUR".into(),
            true,
        )
        .await;
    assert!(not_found(renamed));
    let holder = accounts.set_holder(&broker, Some("Ana".into())).await;
    assert!(not_found(holder));
    let archived = accounts.archive(&broker).await;
    assert!(not_found(archived));
    let moved = accounts.move_to_profile(&broker, &ctx.parents).await;
    assert!(not_found(moved));
    let noted = ctx
        .services
        .holding_notes
        .upsert_holding_note(&broker, fund.into(), "Sell".into(), None, None)
        .await;
    assert!(not_found(noted));
    let scheduled = schedules
        .update_fee_schedule(&broker, fund, 2_000_000, None, true, day("2024-06-01"))
        .await;
    assert!(matches!(
        scheduled,
        Err(FeeScheduleCommandError::FeeSchedule(
            FeeScheduleError::ScheduleNotFound
        ))
    ));
    // What succeeds on nothing removes nothing.
    ctx.services
        .holding_notes
        .delete_holding_note(&broker, fund)
        .await
        .expect("no such note");
    schedules
        .delete_fee_schedule(&broker, fund)
        .await
        .expect("no such schedule");
    AccountDeletionUseCase::new(
        Arc::clone(&accounts) as _,
        Arc::clone(&ctx.services.transactions),
        Arc::clone(&ctx.services.fee_schedules),
        Arc::clone(&ctx.services.holding_notes),
    )
    .with_split_marks(Arc::clone(&ctx.services.split_marks))
    .delete_account(&broker)
    .await
    .expect("no such account");

    ctx.choose(DEFAULT_PROFILE_ID).await;
    let account = accounts.get_by_id(&broker).await.expect("read");
    assert_eq!(account.map(|account| account.name), Some("Broker".into()));
    assert_eq!(ctx.written(&broker).await, before);
}

// TRF-010 / TRF-071 / PFL-051B — a transfer of another profile is an unknown one, to read as to
// remove.
#[tokio::test]
async fn pfl_051b_a_transfer_of_another_profile_does_not_exist() {
    let ctx = Ctx::new().await;
    let accounts = &ctx.services.account_service;
    let from = ctx.broker("Broker").await;
    let to = ctx.broker("Savings").await;
    TransferUseCase::new(
        Arc::clone(accounts) as _,
        Arc::clone(&ctx.services.asset_service) as _,
        Arc::clone(&ctx.services.currency_service),
    )
    .record_cash_transfer(
        &from,
        &to,
        CashTransferEntry {
            date: EntryDate::on_the_day(day("2024-02-01")),
            amount: micro(100),
            exchange_rate: None,
            note: None,
        },
    )
    .await
    .expect("transfer");
    let transfer = accounts
        .get_all_transactions_for_account(&to)
        .await
        .expect("read")
        .into_iter()
        .find_map(|transaction| transaction.transfer_id)
        .expect("a transfer");

    ctx.choose(&ctx.parents).await;
    let read = accounts.transfer_view(&transfer).await;
    assert!(matches!(read, Err(AccountError::TransferNotFound)));
    let removed = accounts.cancel_transfer(&transfer).await;
    assert!(matches!(removed, Err(AccountError::TransferNotFound)));

    ctx.choose(DEFAULT_PROFILE_ID).await;
    accounts
        .transfer_view(&transfer)
        .await
        .expect("still there");
}

// PFL-S3 / FRA-013A — a fraction naming the free shares of another profile's account is told
// that the operation does not exist; of another account of its own profile, that it is that
// account's. Nothing is recorded.
#[tokio::test]
async fn pfl_s3_a_fraction_cannot_name_an_operation_of_another_profile() {
    let ctx = Ctx::new().await;
    let accounts = &ctx.services.account_service;
    ctx.choose(&ctx.parents).await;
    let theirs = ctx.free_shares(&ctx.broker("Broker").await).await;
    ctx.choose(DEFAULT_PROFILE_ID).await;
    let mine = ctx.broker("Broker").await;
    let beside = ctx.free_shares(&ctx.broker("Savings").await).await;

    let other_profile = accounts
        .record_fraction(&mine, naming(&ctx.fund, &theirs))
        .await;
    assert!(matches!(
        other_profile,
        Err(AccountError::FractionOperationNotFound)
    ));
    let other_account = accounts
        .record_fraction(&mine, naming(&ctx.fund, &beside))
        .await;
    assert!(matches!(
        other_account,
        Err(AccountError::FractionOperationOfAnotherAccount)
    ));
    let history = accounts
        .get_all_transactions_for_account(&mine)
        .await
        .expect("read");
    assert_eq!(history.len(), 2);
}

// PFL-S4 / PFL-051C — the fees at the start, the export and the figures of every profile reach
// the profile that is not in use, which stays so; the assets and prices are shared (PFL-052).
#[tokio::test]
async fn pfl_s4_what_serves_every_profile_still_does() {
    let ctx = Ctx::new().await;
    let accounts = &ctx.services.account_service;
    ctx.choose(&ctx.parents).await;
    let theirs = ctx.broker("Broker").await;
    ctx.schedules()
        .create_fee_schedule(
            &theirs,
            ctx.fund.clone(),
            1_000_000,
            FeeFrequency::Monthly,
            day("2024-01-01"),
            None,
        )
        .await
        .expect("schedule");
    ctx.choose(DEFAULT_PROFILE_ID).await;

    FeeGenerationOrchestrator::new(
        Arc::clone(accounts) as _,
        Arc::clone(&ctx.services.fee_schedules),
        Arc::clone(&ctx.services.transactions),
    )
    .apply_due_fee_deductions()
    .await
    .expect("fees");
    let today = jiff::ZonedDateTime::now().date().to_string();
    ctx.services
        .asset_service
        .record_asset_price_in_micros(&ctx.fund, day(&today), micro(200))
        .await
        .expect("price");

    let history = across_profiles(accounts.get_all_transactions_for_account(&theirs))
        .await
        .expect("read");
    let taken = history
        .iter()
        .filter(|line| line.transaction_type == TransactionType::ManagementFee)
        .count();
    assert!(taken > 0);

    let overview = ProfileOverviewUseCase::new(
        Arc::clone(&ctx.services.profile_service),
        Arc::clone(accounts) as _,
        Arc::clone(&ctx.services.asset_service) as _,
        Arc::clone(&ctx.services.currency_service),
    )
    .read()
    .await
    .expect("overview");
    assert_eq!(overview.in_use, DEFAULT_PROFILE_ID);
    let parents = overview
        .rows
        .iter()
        .find(|row| row.profile.id == ctx.parents)
        .expect("Parents");
    assert_eq!(parents.account_count, 1);
    // The cash and fewer than ten units, at the new price.
    assert!(parents.value > micro(2_900) && parents.value < micro(3_000));

    let folder = tempfile::tempdir().expect("folder");
    DataExportUseCase::new(
        Arc::clone(accounts) as _,
        Arc::clone(&ctx.services.asset_service) as _,
        Arc::clone(&ctx.services.currency_service),
    )
    .export(ExportFormat::Json, folder.path())
    .await
    .expect("export");
    let exported = std::fs::read_dir(folder.path())
        .expect("folder")
        .map(|file| std::fs::read_to_string(file.expect("file").path()).expect("read"))
        .collect::<String>();
    assert!(exported.contains(&theirs));
}
