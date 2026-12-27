//! Integration tests for an archived account (ACC-060 to ACC-065): archived once emptied,
//! refused every write whatever asks, its history still counted.
//!
//! Exercises the full stack through the public `folioneer_lib` API: the use cases → the
//! services as the application builds them → real in-memory SQLite.

#[path = "common/day.rs"]
mod day;

use day::day;
use folioneer_lib::context::account::AccountEntry;
use folioneer_lib::context::account::AmountPaid;
use folioneer_lib::context::account::EntryDate;
use folioneer_lib::context::account::{
    Account, AccountError, AccountService, CostBasisMethod, EnteredAmount, FractionEntry,
    FractionPart, TransactionType, TransferEnd, WriteOffReason,
};
use folioneer_lib::context::asset::{
    AssetClass, AssetServiceContract, CreateAssetDTO, SYSTEM_CATEGORY_ID,
};
use folioneer_lib::context::fee_schedule::FeeFrequency;
use folioneer_lib::context::profile::{
    ProfileError, ProfileService, SqliteProfileRepository, DEFAULT_PROFILE_ID,
};
use folioneer_lib::core::{Event, SideEffectEventBus};
use folioneer_lib::shared::domain::quantity::from_surface;
use folioneer_lib::shared::infrastructure::container::AppContainer;
use folioneer_lib::use_cases::performance::global_performance::GlobalPerformanceUseCase;
use folioneer_lib::use_cases::portfolio::account_creation::AccountCreationUseCase;
use folioneer_lib::use_cases::portfolio::account_deletion::AccountDeletionUseCase;
use folioneer_lib::use_cases::portfolio::account_details::AccountDetailsUseCase;
use folioneer_lib::use_cases::portfolio::account_summary::AccountSummaryUseCase;
use folioneer_lib::use_cases::portfolio::profile_move::ProfileMoveUseCase;
use folioneer_lib::use_cases::shared::performance::{
    AccountPerformanceResponse, PerformancePeriod,
};
use folioneer_lib::use_cases::transaction::cash::CashUseCase;
use folioneer_lib::use_cases::transaction::correction::CorrectionFields;
use folioneer_lib::use_cases::transaction::correction::CorrectionUseCase;
use folioneer_lib::use_cases::transaction::fee_generation::FeeGenerationOrchestrator;
use folioneer_lib::use_cases::transaction::fee_schedule::FeeScheduleUseCase;
use folioneer_lib::use_cases::transaction::fraction::FractionUseCase;
use folioneer_lib::use_cases::transaction::income::IncomeUseCase;
use folioneer_lib::use_cases::transaction::management_fee::ManagementFeeUseCase;
use folioneer_lib::use_cases::transaction::share_exchange::{
    ShareExchangeCorrection, ShareExchangeError, ShareExchangeRequest, ShareExchangeUseCase,
};
use folioneer_lib::use_cases::transaction::split::SplitUseCase;
use folioneer_lib::use_cases::transaction::trade::TradeFigures;
use folioneer_lib::use_cases::transaction::trade::{DraftKind, TradeUseCase, TransactionDraft};
use folioneer_lib::use_cases::transaction::transfer::{
    CashTransferEntry, ReplacementError, TransferError, TransferFigures, TransferUseCase,
};
use folioneer_lib::use_cases::transaction::write_off::WriteOffUseCase;
use std::sync::Arc;

const NOWHERE: &str = "no-such-asset";

fn micro(v: i64) -> i64 {
    v * 1_000_000
}

fn units(v: i64) -> i64 {
    from_surface(micro(v))
}

struct Ctx {
    services: AppContainer,
    accounts: Arc<AccountService>,
    recording: CorrectionUseCase,
    fractions: FractionUseCase,
    splits: SplitUseCase,
    trade: TradeUseCase,
    income: IncomeUseCase,
    write_off: WriteOffUseCase,
    fees: ManagementFeeUseCase,
    cash: CashUseCase,
    transfer: TransferUseCase,
    profiles: Arc<ProfileService>,
    bus: Arc<SideEffectEventBus>,
    share: String,
    pool: sqlx::SqlitePool,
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
    let services = AppContainer::build(pool.clone(), None, None, Some(Arc::clone(&bus)));
    let accounts = Arc::clone(&services.account_service);
    let assets: Arc<dyn AssetServiceContract> = Arc::clone(&services.asset_service) as _;
    let share = services
        .asset_service
        .create_asset(CreateAssetDTO {
            kind: None,
            name: "Acme World".to_string(),
            reference: "ACM".to_string(),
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
    Ctx {
        trade: TradeUseCase::new(Arc::clone(&accounts), Arc::clone(&assets)),
        recording: CorrectionUseCase::new(Arc::clone(&accounts), Arc::clone(&assets)),
        fractions: FractionUseCase::new(Arc::clone(&accounts), Arc::clone(&assets)),
        splits: SplitUseCase::new(Arc::clone(&accounts), Arc::clone(&assets)),
        income: IncomeUseCase::new(Arc::clone(&accounts), Arc::clone(&assets)),
        write_off: WriteOffUseCase::new(Arc::clone(&accounts), Arc::clone(&assets)),
        fees: ManagementFeeUseCase::new(
            Arc::clone(&accounts),
            Arc::clone(&assets),
            Arc::clone(&services.fee_schedules),
        ),
        cash: CashUseCase::new(Arc::clone(&accounts), Arc::clone(&assets)),
        transfer: TransferUseCase::new(
            Arc::clone(&accounts),
            assets,
            Arc::clone(&services.currency_service),
        ),
        profiles: Arc::new(ProfileService::new(Box::new(SqliteProfileRepository::new(
            pool.clone(),
        )))),
        accounts,
        services,
        bus,
        share,
        pool,
    }
}

impl Ctx {
    fn schedules(&self) -> FeeScheduleUseCase {
        FeeScheduleUseCase::new(
            Arc::clone(&self.accounts),
            Arc::clone(&self.services.fee_schedules),
        )
    }

    async fn create(&self, name: &str) -> Result<Account, AccountError> {
        AccountCreationUseCase::new(
            Arc::clone(&self.accounts),
            Arc::clone(&self.services.asset_service) as _,
            Arc::clone(&self.services.transactions),
        )
        .create_with_method(
            AccountEntry {
                name: name.to_string(),
                bank_name: String::new(),
                currency: "EUR".to_string(),
                management_fees_enabled: true,
                country: None,
                wrapper: None,
            },
            None,
            None,
            None,
        )
        .await
    }

    async fn account(&self, name: &str) -> String {
        self.create(name).await.expect("account").id
    }

    async fn deposit(&self, account_id: &str, date: &str, amount: i64) {
        self.cash
            .record_deposit(account_id, EntryDate::on_the_day(day(date)), amount, None)
            .await
            .expect("deposit");
    }

    async fn withdraw(&self, account_id: &str, date: &str, amount: i64) {
        self.cash
            .record_withdrawal(account_id, EntryDate::on_the_day(day(date)), amount, None)
            .await
            .expect("withdrawal");
    }

    async fn buy(&self, account_id: &str, date: &str, quantity: i64, price: i64) -> String {
        self.trade
            .buy_holding(
                account_id,
                TradeFigures {
                    asset_id: self.share.clone(),
                    date: EntryDate::on_the_day(day(date)),
                    quantity: units(quantity),
                    unit_price: micro(price),
                    exchange_rate: Some(micro(1)),
                    fees: 0,
                    total_amount: None,
                    note: None,
                },
            )
            .await
            .expect("purchase")
            .id
    }

    async fn sell(&self, account_id: &str, date: &str, quantity: i64, price: i64) {
        self.trade
            .sell_holding(
                account_id,
                TradeFigures {
                    asset_id: self.share.clone(),
                    date: EntryDate::on_the_day(day(date)),
                    quantity: units(quantity),
                    unit_price: micro(price),
                    exchange_rate: Some(micro(1)),
                    fees: 0,
                    total_amount: None,
                    note: None,
                },
            )
            .await
            .expect("sale");
    }

    /// The performance of one account, or of the whole portfolio, optionally of one asset.
    async fn performance(
        &self,
        account_id: Option<&str>,
        asset_id: Option<&str>,
    ) -> AccountPerformanceResponse {
        GlobalPerformanceUseCase::new(
            Arc::clone(&self.accounts),
            Arc::clone(&self.services.asset_service) as _,
            Arc::clone(&self.services.currency_service),
        )
        .get_global_performance(account_id, asset_id)
        .await
        .expect("performance")
    }

    async fn archive(&self, account_id: &str) {
        let archived = self.accounts.archive(account_id).await.expect("archived");
        assert!(archived.archived);
    }

    async fn is_archived(&self, account_id: &str) -> bool {
        self.accounts
            .get_by_id(account_id)
            .await
            .expect("read")
            .expect("account")
            .archived
    }

    async fn history(&self, account_id: &str) -> String {
        let transactions = self
            .accounts
            .get_all_transactions_for_account(account_id)
            .await
            .expect("history");
        assert!(!transactions.is_empty());
        format!("{transactions:?}")
    }

    /// Everything both accounts hold written down, to say that nothing moved.
    async fn written(&self, account_ids: &[&str]) -> String {
        let mut written = String::new();
        for id in account_ids {
            let account = self.accounts.get_by_id(id).await.expect("read");
            let holdings = self
                .services
                .account_service
                .get_holdings_for_account(id)
                .await;
            let transactions = self.accounts.get_all_transactions_for_account(id).await;
            written += &format!("{account:?}{holdings:?}{transactions:?}");
        }
        written
    }

    /// Ten shares bought in Bank, transferred to Old Broker and sold there, Old Broker then
    /// emptied and archived: Bank, Old Broker, the purchase and the transfer.
    async fn shares_gone_to_an_archived_account(&self) -> (String, String, String, String) {
        let bank = self.account("Bank").await;
        let old = self.account("Old Broker").await;
        self.deposit(&bank, "2019-01-02", micro(1_000)).await;
        let purchase = self.buy(&bank, "2019-01-03", 10, 50).await;
        let parts = self
            .transfer
            .record_transfer(&bank, &old, self.share.clone(), sent("2019-02-01"))
            .await
            .expect("transfer");
        let transfer_id = parts[0].transfer_id.clone().expect("a transfer");
        self.sell(&old, "2019-03-01", 10, 60).await;
        self.withdraw(&old, "2019-03-02", micro(600)).await;
        self.archive(&old).await;
        (bank, old, purchase, transfer_id)
    }
}

fn sent(date: &str) -> TransferFigures {
    TransferFigures {
        date: EntryDate::on_the_day(day(date)),
        quantity_sent: units(10),
        quantity_received: units(10),
        exchange_rate: None,
        note: None,
    }
}

fn cash(date: &str, amount: i64) -> CashTransferEntry {
    CashTransferEntry {
        date: EntryDate::on_the_day(day(date)),
        amount,
        exchange_rate: None,
        note: None,
    }
}

/// The account a refusal names and the end of the transfer it is at.
fn refused(error: &AccountError) -> (&str, Option<TransferEnd>) {
    match error {
        AccountError::ArchivedAccount {
            account_name,
            transfer_end,
            ..
        } => (account_name, *transfer_end),
        other => panic!("not the archived account's refusal: {other:?}"),
    }
}

fn account_error(error: TransferError) -> AccountError {
    match error {
        TransferError::Account(error) => error,
        other => panic!("not an account's refusal: {other:?}"),
    }
}

// ACC-S1 — archiving an old broker's account changes no figure of the portfolio.
#[tokio::test]
async fn acc_s1_an_old_broker_s_account() {
    let ctx = ctx().await;
    let old = ctx.account("Old Broker").await;
    let bank = ctx.account("Bank").await;
    ctx.deposit(&bank, "2017-01-02", micro(42_550)).await;
    ctx.deposit(&old, "2018-01-02", micro(5_000)).await;
    ctx.buy(&old, "2018-01-03", 10, 500).await;
    ctx.sell(&old, "2018-11-01", 10, 620).await;
    ctx.withdraw(&old, "2019-01-05", micro(6_200)).await;
    let summaries = AccountSummaryUseCase::new(
        Arc::clone(&ctx.accounts),
        Arc::clone(&ctx.services.asset_service) as _,
        Arc::clone(&ctx.services.currency_service),
    );
    let gained =
        || async { serde_json::to_value(ctx.performance(None, None).await).expect("json") };
    let before = gained().await;
    let history = ctx.history(&old).await;

    ctx.archive(&old).await;

    let read = summaries.get_account_summaries().await.expect("summaries");
    assert_eq!(read.total.total_global_value, micro(42_550));
    // ACC-065 — every account is given, and says whether it is archived.
    let mut archived: Vec<(&str, bool)> = read
        .summaries
        .iter()
        .map(|summary| (summary.name.as_str(), summary.archived))
        .collect();
    archived.sort_unstable();
    assert_eq!(archived, [("Bank", false), ("Old Broker", true)]);
    assert_eq!(gained().await, before);
    let of_2018 = before["yearly"]
        .as_array()
        .and_then(|years| years.iter().find(|year| year["year"] == 2018))
        .expect("2018");
    assert!(of_2018.to_string().contains("1200000000"), "{of_2018}");
    assert_eq!(ctx.history(&old).await, history);
}

// ACC-S2 — an account that still holds cash is not archived.
#[tokio::test]
async fn acc_s2_an_account_that_still_holds_something() {
    let ctx = ctx().await;
    let pea = ctx.account("PEA").await;
    ctx.deposit(&pea, "2024-01-02", 12_400_000).await;
    assert!(matches!(
        ctx.accounts.archive(&pea).await,
        Err(AccountError::AccountNotEmpty)
    ));
    assert!(!ctx.is_archived(&pea).await);
}

// ACC-S3 — unarchived, an account takes a forgotten dividend, and must be emptied again.
#[tokio::test]
async fn acc_s3_a_forgotten_dividend() {
    let ctx = ctx().await;
    let old = ctx.account("Old Broker").await;
    ctx.deposit(&old, "2017-01-02", micro(500)).await;
    ctx.buy(&old, "2017-01-03", 10, 50).await;
    ctx.sell(&old, "2018-01-03", 10, 50).await;
    ctx.withdraw(&old, "2018-01-04", micro(500)).await;
    ctx.archive(&old).await;

    let again = ctx.accounts.unarchive(&old).await.expect("unarchived");
    assert!(!again.archived);
    ctx.income
        .record_dividend(
            &old,
            ctx.share.clone(),
            EntryDate::on_the_day(day("2017-06-01")),
            AmountPaid::new(micro(25), None, Some(micro(1))),
            None,
        )
        .await
        .expect("dividend");
    assert!(matches!(
        ctx.accounts.archive(&old).await,
        Err(AccountError::AccountNotEmpty)
    ));
    let held: i64 = ctx
        .services
        .account_service
        .get_holdings_for_account(&old)
        .await
        .expect("holdings")
        .iter()
        .map(|holding| holding.quantity)
        .sum();
    assert_eq!(held, micro(25));
    assert!(!ctx.is_archived(&old).await);
}

// ACC-S4 — a cash transfer from an archived account is not cancelled from the other one.
#[tokio::test]
async fn acc_s4_cancelling_a_transfer_from_an_archived_account() {
    let ctx = ctx().await;
    let old = ctx.account("Old Broker").await;
    let bank = ctx.account("Bank").await;
    ctx.deposit(&old, "2019-01-02", micro(1_000)).await;
    let sides = ctx
        .transfer
        .record_cash_transfer(&old, &bank, cash("2019-01-03", micro(1_000)))
        .await
        .expect("transfer");
    ctx.archive(&old).await;
    let before = ctx.written(&[&old, &bank]).await;

    let received = sides
        .iter()
        .find(|side| side.transaction_type == TransactionType::TransferIn)
        .expect("received");
    let error = ctx
        .recording
        .cancel_transaction(&bank, &received.id)
        .await
        .expect_err("refused");
    assert_eq!(refused(&error), ("Old Broker", Some(TransferEnd::Sending)));
    // Asked from the archived account itself, the refusal is the same.
    let sent = sides
        .iter()
        .find(|side| side.id != received.id)
        .expect("sent");
    let error = ctx
        .recording
        .cancel_transaction(&old, &sent.id)
        .await
        .expect_err("refused");
    assert_eq!(refused(&error), ("Old Broker", Some(TransferEnd::Sending)));
    assert_eq!(ctx.written(&[&old, &bank]).await, before);
}

// ACC-S5 — a transfer to an archived account is not corrected from the other one, nor
// cancelled.
#[tokio::test]
async fn acc_s5_correcting_a_transfer_to_an_archived_account() {
    let ctx = ctx().await;
    let (bank, old, _, transfer_id) = ctx.shares_gone_to_an_archived_account().await;
    let before = ctx.written(&[&old, &bank]).await;
    let error = ctx
        .transfer
        .correct_transfer(&transfer_id, sent("2019-02-15"))
        .await
        .expect_err("refused");
    assert_eq!(
        refused(&account_error(error)),
        ("Old Broker", Some(TransferEnd::Receiving))
    );
    let error = ctx
        .services
        .account_service
        .cancel_transfer(&transfer_id)
        .await
        .expect_err("refused");
    assert_eq!(
        refused(&error),
        ("Old Broker", Some(TransferEnd::Receiving))
    );
    assert_eq!(ctx.written(&[&old, &bank]).await, before);
}

// ACC-S6 — a purchase whose shares went to an archived account keeps its price.
#[tokio::test]
async fn acc_s6_a_purchase_whose_shares_went_to_an_archived_account() {
    let ctx = ctx().await;
    let (bank, old, purchase, _) = ctx.shares_gone_to_an_archived_account().await;
    let before = ctx.written(&[&old, &bank]).await;
    let correct = |price: i64, note: Option<String>| {
        ctx.recording.correct_transaction(
            &bank,
            &purchase,
            CorrectionFields {
                date: EntryDate::on_the_day(day("2019-01-03")),
                quantity: units(10),
                unit_price: micro(price),
                currency: None,
                exchange_rate: Some(micro(1)),
                fees: 0,
                total: None,
                note,
            },
        )
    };
    let error = correct(55, None).await.expect_err("refused");
    assert_eq!(
        refused(&error),
        ("Old Broker", Some(TransferEnd::Receiving))
    );
    assert_eq!(ctx.written(&[&old, &bank]).await, before);
    // A correction that moves no cost is taken: Bank is not archived.
    correct(50, Some("by phone".to_string()))
        .await
        .expect("corrected");
}

// ACC-061B — a cost reaches the archived account through a transfer onward.
#[tokio::test]
async fn acc_061b_a_cost_that_follows_two_transfers_is_refused() {
    let ctx = ctx().await;
    let bank = ctx.account("Bank").await;
    let between = ctx.account("Between").await;
    let old = ctx.account("Old Broker").await;
    ctx.deposit(&bank, "2019-01-02", micro(1_000)).await;
    let purchase = ctx.buy(&bank, "2019-01-03", 10, 50).await;
    for (from, to, date) in [
        (&bank, &between, "2019-02-01"),
        (&between, &old, "2019-02-02"),
    ] {
        ctx.transfer
            .record_transfer(from, to, ctx.share.clone(), sent(date))
            .await
            .expect("transfer");
    }
    ctx.sell(&old, "2019-03-01", 10, 60).await;
    ctx.withdraw(&old, "2019-03-02", micro(600)).await;
    ctx.archive(&old).await;
    let before = ctx.written(&[&bank, &between, &old]).await;
    let error = ctx
        .recording
        .correct_transaction(
            &bank,
            &purchase,
            CorrectionFields {
                date: EntryDate::on_the_day(day("2019-01-03")),
                quantity: units(10),
                unit_price: micro(55),
                currency: None,
                exchange_rate: Some(micro(1)),
                fees: 0,
                total: None,
                note: None,
            },
        )
        .await
        .expect_err("refused");
    assert_eq!(
        refused(&error),
        ("Old Broker", Some(TransferEnd::Receiving))
    );
    assert_eq!(ctx.written(&[&bank, &between, &old]).await, before);
}

// ACC-S9 — the name of an archived account stays taken, and the refusal says by what.
#[tokio::test]
async fn acc_s9_the_name_of_an_archived_account() {
    let ctx = ctx().await;
    let bank = ctx.account("Bank").await;
    let other = ctx.account("Other").await;
    ctx.archive(&bank).await;
    assert!(matches!(
        ctx.create("bank").await,
        Err(AccountError::NameOfArchivedAccount)
    ));
    let renamed = ctx
        .services
        .account_service
        .update(
            other,
            "Bank".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await;
    assert!(matches!(renamed, Err(AccountError::NameOfArchivedAccount)));
    let accounts = ctx.accounts.get_all().await.expect("accounts");
    assert_eq!(accounts.len(), 2);
}

// ACC-061 — every write in an archived account is refused as such before any other rule: each
// is asked with figures the core refuses too. Nothing is written.
#[tokio::test]
async fn acc_061_every_write_in_an_archived_account_is_refused() {
    let ctx = ctx().await;
    let old = ctx.account("Old Broker").await;
    ctx.deposit(&old, "2019-01-02", micro(500)).await;
    let bought = ctx.buy(&old, "2019-01-03", 10, 50).await;
    ctx.sell(&old, "2019-02-03", 10, 50).await;
    ctx.withdraw(&old, "2019-02-04", micro(500)).await;
    ctx.archive(&old).await;
    let before = ctx.written(&[&old]).await;

    let service = &ctx.services.account_service;
    let notes = &ctx.services.holding_notes;
    let uc = &ctx.recording;
    let nowhere = || NOWHERE.to_string();
    let never = || day("1800-01-01");
    let trade = || TradeFigures {
        asset_id: nowhere(),
        date: EntryDate::on_the_day(never()),
        quantity: 0,
        unit_price: 0,
        exchange_rate: None,
        fees: 0,
        total_amount: None,
        note: None,
    };
    let fraction = || FractionPart {
        quantity: 0,
        cash: 0,
        date: None,
    };
    let fraction_alone = FractionEntry {
        asset_id: nowhere(),
        date: EntryDate::on_the_day(never()),
        quantity: 0,
        cash: 0,
        operation_group_id: None,
        operation_id: None,
        note: None,
    };
    let details = AccountDetailsUseCase::new(
        Arc::clone(&ctx.accounts),
        Arc::clone(&ctx.services.asset_service) as _,
        Arc::clone(&ctx.services.currency_service),
    )
    .with_split_marks(Arc::clone(&ctx.services.split_marks));
    let moving = ProfileMoveUseCase::new(Arc::clone(&ctx.profiles), Arc::clone(&ctx.accounts));
    let deletion = AccountDeletionUseCase::new(
        Arc::clone(&ctx.accounts),
        Arc::clone(&ctx.services.transactions),
        Arc::clone(&ctx.services.fee_schedules),
        Arc::clone(&ctx.services.holding_notes),
    );
    let schedules = ctx.schedules();
    let split_day = jiff::civil::date(2019, 1, 10);
    // What each write answers, as text: the errors are of several types.
    macro_rules! said {
        ($write:expr) => {
            format!("{:?}", $write.await.err())
        };
    }
    let read_before = service.get_by_id(&old).await.unwrap().unwrap();
    let writes = [
        (
            "deposit",
            said!(ctx
                .cash
                .record_deposit(&old, EntryDate::on_the_day(never()), 0, None)),
        ),
        (
            "withdrawal",
            said!(ctx
                .cash
                .record_withdrawal(&old, EntryDate::on_the_day(never()), 0, None)),
        ),
        (
            "purchase",
            said!(ctx.trade.buy_holding(
                &old,
                TradeFigures {
                    asset_id: nowhere(),
                    date: EntryDate::on_the_day(never()),
                    quantity: 0,
                    unit_price: 0,
                    exchange_rate: Some(0),
                    fees: 0,
                    total_amount: None,
                    note: None
                }
            )),
        ),
        (
            "purchase preview",
            said!(ctx.trade.preview_buy(&old, trade())),
        ),
        (
            "sale",
            said!(ctx.trade.sell_holding(
                &old,
                TradeFigures {
                    asset_id: nowhere(),
                    date: EntryDate::on_the_day(never()),
                    quantity: 0,
                    unit_price: 0,
                    exchange_rate: Some(0),
                    fees: 0,
                    total_amount: None,
                    note: None
                }
            )),
        ),
        ("sale preview", said!(ctx.trade.preview_sell(&old, trade()))),
        (
            "opening balance",
            said!(ctx.trade.open_holding(
                &old,
                nowhere(),
                EntryDate::on_the_day(never()),
                0,
                0,
                Some(1_000_000)
            )),
        ),
        (
            "dividend",
            said!(ctx.income.record_dividend(
                &old,
                nowhere(),
                EntryDate::on_the_day(never()),
                AmountPaid::new(0, None, Some(0)),
                None
            )),
        ),
        (
            "interest",
            said!(ctx.income.record_interest(
                &old,
                nowhere(),
                EntryDate::on_the_day(never()),
                None,
                None,
                None
            )),
        ),
        (
            "free shares",
            said!(ctx.splits.record_free_shares(
                &old,
                nowhere(),
                EntryDate::on_the_day(never()),
                0,
                None
            )),
        ),
        (
            "split",
            said!(ctx.splits.record_split(
                &old,
                nowhere(),
                EntryDate::on_the_day(never()),
                0,
                None
            )),
        ),
        (
            "write-off",
            said!(ctx.write_off.record_write_off(
                &old,
                nowhere(),
                EntryDate::on_the_day(never()),
                0,
                WriteOffReason::NetworkFee,
                None
            )),
        ),
        (
            "write-off correction",
            said!(ctx.recording.correct_write_off(
                &old,
                &bought,
                EntryDate::on_the_day(never()),
                0,
                WriteOffReason::NetworkFee,
                None
            )),
        ),
        (
            "fraction",
            said!(ctx.fractions.record_fraction(&old, fraction_alone)),
        ),
        (
            "free shares with a fraction",
            said!(ctx.splits.record_free_shares_with_fraction(
                &old,
                nowhere(),
                EntryDate::on_the_day(never()),
                0,
                None,
                fraction()
            )),
        ),
        (
            "split with a fraction",
            said!(ctx.splits.record_split_with_fraction(
                &old,
                nowhere(),
                EntryDate::on_the_day(never()),
                0,
                None,
                fraction()
            )),
        ),
        (
            "management fee",
            said!(ctx.fees.record_management_fee_entry(
                &old,
                nowhere(),
                EntryDate::on_the_day(never()),
                None,
                None,
                None
            )),
        ),
        (
            "correction",
            said!(uc.correct_transaction(
                &old,
                &bought,
                CorrectionFields {
                    date: EntryDate::on_the_day(never()),
                    quantity: 0,
                    unit_price: 0,
                    currency: None,
                    exchange_rate: Some(0),
                    fees: 0,
                    total: None,
                    note: None
                }
            )),
        ),
        ("removal", said!(uc.cancel_transaction(&old, "no-such-id"))),
        (
            "group removal",
            said!(ctx.fractions.remove_operation_group(&old, "no-such-group")),
        ),
        (
            "fee schedule",
            said!(schedules.create_fee_schedule(
                &old,
                nowhere(),
                0,
                FeeFrequency::Monthly,
                never(),
                None
            )),
        ),
        (
            "fee schedule change",
            said!(schedules.update_fee_schedule(&old, NOWHERE, 0, None, true, day("2026-01-31"))),
        ),
        (
            "fee schedule removal",
            said!(schedules.delete_fee_schedule(&old, NOWHERE)),
        ),
        (
            "holding note",
            said!(notes.upsert_holding_note(&old, nowhere(), String::new(), None, None)),
        ),
        (
            "holding note removal",
            said!(notes.delete_holding_note(&old, NOWHERE)),
        ),
        (
            "split mark",
            said!(details.add_split_mark(&old, NOWHERE, split_day)),
        ),
        (
            "split mark removal",
            said!(details.remove_split_mark(&old, NOWHERE, split_day)),
        ),
        ("import", said!(service.account_to_record_in(&old))),
        (
            "import on an account read before",
            said!(service.prepare_recordings(read_before, &[], false)),
        ),
        (
            "edit",
            said!(service.update_classified(
                old.clone(),
                AccountEntry {
                    name: String::new(),
                    bank_name: String::new(),
                    currency: "nope".to_string(),
                    management_fees_enabled: false,
                    country: None,
                    wrapper: None
                }
            )),
        ),
        // ACC-050A / PFL-031 — what would change nothing is refused too.
        ("holder", said!(service.set_holder(&old, None))),
        (
            "same cost basis method",
            said!(service.change_cost_basis_method(&old, CostBasisMethod::default())),
        ),
        (
            "unknown profile",
            said!(moving.move_account(&old, "no-such-profile")),
        ),
        (
            "same profile",
            said!(moving.move_account(&old, DEFAULT_PROFILE_ID)),
        ),
        ("deletion", said!(deletion.delete_account(&old))),
    ];
    for (write, answer) in &writes {
        assert!(answer.contains("ArchivedAccount"), "{write}: {answer}");
        assert!(answer.contains("Old Broker"), "{write}: {answer}");
    }
    assert_eq!(ctx.written(&[&old]).await, before);
}

// ACC-061A — a transfer with an archived account at either end is refused, the sending one
// named when both are.
#[tokio::test]
async fn acc_061a_a_new_transfer_names_the_archived_end() {
    let ctx = ctx().await;
    let old = ctx.account("Old Broker").await;
    let older = ctx.account("Older Broker").await;
    let bank = ctx.account("Bank").await;
    ctx.archive(&old).await;
    ctx.archive(&older).await;
    for (from, to, name, end) in [
        (&old, &bank, "Old Broker", TransferEnd::Sending),
        (&bank, &old, "Old Broker", TransferEnd::Receiving),
        (&older, &old, "Older Broker", TransferEnd::Sending),
    ] {
        let of_cash = ctx
            .transfer
            .record_cash_transfer(from, to, cash("1800-01-01", 0))
            .await
            .expect_err("refused");
        let of_shares = ctx
            .transfer
            .record_transfer(from, to, NOWHERE.to_string(), sent("1800-01-01"))
            .await
            .expect_err("refused");
        for error in [of_cash, of_shares] {
            assert_eq!(refused(&account_error(error)), (name, Some(end)));
        }
    }
}

// ACC-061A — an account that is not archived is deleted, whatever transfer links it to one
// that is.
#[tokio::test]
async fn acc_061a_an_account_linked_to_an_archived_one_is_deleted() {
    let ctx = ctx().await;
    let (bank, old, ..) = ctx.shares_gone_to_an_archived_account().await;
    let before = ctx.written(&[&old]).await;
    AccountDeletionUseCase::new(
        Arc::clone(&ctx.accounts),
        Arc::clone(&ctx.services.transactions),
        Arc::clone(&ctx.services.fee_schedules),
        Arc::clone(&ctx.services.holding_notes),
    )
    .delete_account(&bank)
    .await
    .expect("deleted");
    assert_eq!(ctx.written(&[&old]).await, before);
}

// ACC-061 / SHX-010 — a share exchange too, before its assets are read.
#[tokio::test]
async fn acc_061_a_share_exchange_in_an_archived_account_is_refused() {
    let ctx = ctx().await;
    let old = ctx.account("Old Broker").await;
    ctx.archive(&old).await;
    let exchange = ShareExchangeUseCase::new(
        Arc::clone(&ctx.accounts),
        Arc::clone(&ctx.services.asset_service) as _,
        Arc::clone(&ctx.services.currency_service),
    );
    let answer = exchange
        .record_share_exchange(
            &old,
            ShareExchangeRequest {
                asset_given_id: NOWHERE.to_string(),
                asset_received_id: NOWHERE.to_string(),
                date: EntryDate::on_the_day(day("1800-01-01")),
                quantity_given: 0,
                quantity_received: 0,
                cash_paid: None,
                cash_rate: None,
                value_received: None,
                value_rate: None,
                note: None,
                spin_off: false,
                spin_off_percentage: None,
                fraction: None,
            },
        )
        .await;
    assert!(
        format!("{:?}", answer.err()).contains("ArchivedAccount"),
        "the archived account's refusal"
    );
}

// ACC-061 — a share exchange already in the archived account is neither corrected nor removed.
#[tokio::test]
async fn acc_061_a_share_exchange_of_an_archived_account_stays_as_it_is() {
    let ctx = ctx().await;
    let old = ctx.account("Old Broker").await;
    let received = ctx
        .services
        .asset_service
        .create_asset(CreateAssetDTO {
            kind: None,
            name: "Acme Europe".to_string(),
            reference: "ACE".to_string(),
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
    ctx.deposit(&old, "2019-01-02", micro(500)).await;
    ctx.buy(&old, "2019-01-03", 10, 50).await;
    let exchange = ShareExchangeUseCase::new(
        Arc::clone(&ctx.accounts),
        Arc::clone(&ctx.services.asset_service) as _,
        Arc::clone(&ctx.services.currency_service),
    );
    let parts = exchange
        .record_share_exchange(
            &old,
            ShareExchangeRequest {
                asset_given_id: ctx.share.clone(),
                asset_received_id: received.clone(),
                date: EntryDate::on_the_day(day("2019-02-01")),
                quantity_given: units(10),
                quantity_received: units(10),
                cash_paid: None,
                cash_rate: None,
                value_received: Some(micro(50)),
                value_rate: None,
                note: None,
                spin_off: false,
                spin_off_percentage: None,
                fraction: None,
            },
        )
        .await
        .expect("exchange");
    let exchange_id = parts[0].share_exchange_id.clone().expect("an exchange");
    ctx.trade
        .sell_holding(
            &old,
            TradeFigures {
                asset_id: received.clone(),
                date: EntryDate::on_the_day(day("2019-03-01")),
                quantity: units(10),
                unit_price: micro(50),
                exchange_rate: Some(micro(1)),
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .expect("sale");
    ctx.withdraw(&old, "2019-03-02", micro(500)).await;
    ctx.archive(&old).await;
    let before = ctx.written(&[&old]).await;
    let corrected = exchange
        .correct_share_exchange(
            &exchange_id,
            ShareExchangeCorrection {
                date: EntryDate::on_the_day(day("2019-02-02")),
                quantity_given: units(10),
                quantity_received: units(10),
                cash_paid: None,
                cash_rate: None,
                value_received: Some(micro(50)),
                value_rate: None,
                note: None,
                spin_off: false,
                spin_off_percentage: None,
            },
        )
        .await;
    let Err(ShareExchangeError::Account(corrected)) = corrected else {
        panic!("not the archived account's refusal: {corrected:?}");
    };
    assert_eq!(refused(&corrected), ("Old Broker", None));
    let removed = ctx
        .services
        .account_service
        .cancel_share_exchange(&exchange_id)
        .await
        .expect_err("refused");
    assert_eq!(refused(&removed), ("Old Broker", None));
    assert_eq!(ctx.written(&[&old]).await, before);
}

// ACC-061A — four transactions are not replaced by a transfer from an archived account.
#[tokio::test]
async fn acc_061a_no_transfer_replaces_what_an_archived_account_holds() {
    let ctx = ctx().await;
    let old = ctx.account("Old Broker").await;
    let bank = ctx.account("Bank").await;
    ctx.deposit(&old, "2019-01-02", micro(500)).await;
    ctx.buy(&old, "2019-01-03", 10, 50).await;
    ctx.sell(&old, "2019-02-01", 10, 50).await;
    ctx.withdraw(&old, "2019-02-01", micro(500)).await;
    ctx.deposit(&bank, "2019-02-01", micro(500)).await;
    ctx.buy(&bank, "2019-02-01", 10, 50).await;
    ctx.archive(&old).await;
    let mut four = Vec::new();
    for id in [&old, &bank] {
        let transactions = ctx.accounts.get_all_transactions_for_account(id).await;
        four.extend(transactions.expect("history"));
    }
    four.retain(|t| t.date == day("2019-02-01"));
    assert_eq!(four.len(), 4);
    let error = match ctx.transfer.ask_replacement(four, None).await {
        Err(ReplacementError::Refused(error)) => account_error(error),
        other => panic!("not the archived account's refusal: {other:?}"),
    };
    assert_eq!(refused(&error), ("Old Broker", Some(TransferEnd::Sending)));
}

// ACC-061B / CBM-024 (f) — a transfer recorded before its sides carried lots moves no cost
// when its account is written in: an archived account at its end refuses nothing, and it
// carries its lots from the next write once that account is unarchived.
#[tokio::test]
async fn acc_061b_a_transfer_without_lots_refuses_nothing() {
    let ctx = ctx().await;
    let bank = ctx.account("Bank").await;
    let old = ctx.account("Old Broker").await;
    for id in [&bank, &old] {
        ctx.services
            .account_service
            .change_cost_basis_method(id, CostBasisMethod::Fifo)
            .await
            .expect("first in, first out");
    }
    ctx.deposit(&bank, "2019-01-02", micro(1_000)).await;
    ctx.buy(&bank, "2019-01-03", 10, 50).await;
    ctx.transfer
        .record_transfer(&bank, &old, ctx.share.clone(), sent("2019-02-01"))
        .await
        .expect("transfer");
    ctx.sell(&old, "2019-03-01", 10, 60).await;
    ctx.withdraw(&old, "2019-03-02", micro(600)).await;
    sqlx::query("UPDATE transactions SET carried_lots = NULL")
        .execute(&ctx.pool)
        .await
        .expect("lots removed");
    let lots = || async {
        let sides: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM transactions WHERE carried_lots IS NOT NULL")
                .fetch_one(&ctx.pool)
                .await
                .expect("sides carrying lots");
        sides
    };
    ctx.archive(&old).await;
    let before = ctx.written(&[&old]).await;
    ctx.deposit(&bank, "2019-04-01", micro(10)).await;
    ctx.deposit(&bank, "2019-04-02", micro(10)).await;
    assert_eq!(ctx.written(&[&old]).await, before);
    assert_eq!(lots().await, 0);

    ctx.accounts.unarchive(&old).await.expect("unarchived");
    ctx.deposit(&bank, "2019-04-03", micro(10)).await;
    assert_eq!(lots().await, 2);
}

// ACC-062 / FEE-078 — the fee catch-up passes over an archived account, its cursor kept, and
// takes it up again once unarchived.
#[tokio::test]
async fn acc_062_the_fee_schedules_of_an_archived_account_wait() {
    let ctx = ctx().await;
    let old = ctx.account("Old Broker").await;
    ctx.deposit(&old, "2024-01-01", micro(5_000)).await;
    ctx.buy(&old, "2024-01-01", 100, 50).await;
    let schedules = ctx.schedules();
    schedules
        .create_fee_schedule(
            &old,
            ctx.share.clone(),
            12_000_000,
            FeeFrequency::Monthly,
            day("2024-01-01"),
            None,
        )
        .await
        .expect("schedule");
    ctx.sell(&old, "2024-06-15", 100, 50).await;
    ctx.withdraw(&old, "2024-06-16", micro(5_000)).await;
    ctx.archive(&old).await;
    let fees = FeeGenerationOrchestrator::new(
        Arc::clone(&ctx.accounts),
        Arc::clone(&ctx.services.fee_schedules),
        Arc::clone(&ctx.services.transactions),
    );
    let cursor = || async {
        schedules
            .get_fee_schedule(&old, &ctx.share)
            .await
            .expect("read")
            .expect("schedule")
            .last_applied_period
    };
    let before = ctx.written(&[&old]).await;

    fees.apply_due_fee_deductions().await.expect("caught up");
    assert_eq!(cursor().await, None);
    assert_eq!(ctx.written(&[&old]).await, before);

    ctx.accounts.unarchive(&old).await.expect("unarchived");
    fees.apply_due_fee_deductions().await.expect("caught up");
    assert!(cursor().await.is_some());
}

// ACC-061 — a draft check does not report the archive: recording does.
#[tokio::test]
async fn acc_061_a_draft_is_checked_as_if_the_account_were_not_archived() {
    let ctx = ctx().await;
    let old = ctx.account("Old Broker").await;
    ctx.archive(&old).await;
    let draft = |kind: DraftKind| TransactionDraft {
        account_id: old.clone(),
        asset_id: ctx.share.clone(),
        date: "2024-01-02".into(),
        kind,
        quantity: units(1),
        currency: None,
        entered: EnteredAmount::UnitPrice {
            unit_price: micro(10),
            exchange_rate: micro(1),
            fees: 0,
        },
        correcting: None,
    };
    ctx.trade
        .validate_draft(draft(DraftKind::Purchase))
        .await
        .expect("a valid draft");
    let sale = ctx.trade.validate_draft(draft(DraftKind::Sell)).await;
    assert!(
        !format!("{:?}", sale.expect_err("nothing held")).contains("Archived"),
        "the sale's own refusal"
    );
}

// ACC-022 / ACC-063A / ACC-063B — each change of state is signalled once; the same state again
// changes and signals nothing; an unknown account is refused.
#[tokio::test]
async fn acc_063a_the_same_state_again_signals_nothing() {
    let ctx = ctx().await;
    let old = ctx.account("Old Broker").await;
    let mut signals = ctx.bus.subscribe();
    signals.drain();
    ctx.archive(&old).await;
    assert_eq!(signals.drain(), [Event::AccountUpdated]);
    ctx.archive(&old).await;
    assert!(signals.drain().is_empty());
    ctx.accounts.unarchive(&old).await.expect("unarchived");
    assert_eq!(signals.drain(), [Event::AccountUpdated]);
    ctx.accounts.unarchive(&old).await.expect("unchanged");
    assert!(signals.drain().is_empty());
    for answer in [
        ctx.accounts.archive("no-such-account").await,
        ctx.accounts.unarchive("no-such-account").await,
    ] {
        assert!(matches!(answer, Err(AccountError::AccountNotFound { .. })));
    }
}

// PFL-S1 / PFL-023 / PFL-040 — a profile whose accounts are all archived counts none, may not
// be removed, and the refusal says why.
#[tokio::test]
async fn pfl_s1_a_profile_with_only_archived_accounts() {
    let ctx = ctx().await;
    let parents = ctx.profiles.create("Parents").await.expect("profile").id;
    let old = ctx.account("Old Broker").await;
    ProfileMoveUseCase::new(Arc::clone(&ctx.profiles), Arc::clone(&ctx.accounts))
        .move_account(&old, &parents)
        .await
        .expect("moved");
    ctx.profiles.choose(&parents).await.expect("chosen");
    ctx.archive(&old).await;
    let listed = ctx.profiles.list().await.expect("profiles");
    let summary = listed
        .profiles
        .iter()
        .find(|summary| summary.profile.id == parents)
        .expect("Parents");
    assert_eq!(summary.account_count, 0);
    assert_eq!(summary.archived_account_count, 1);
    assert!(!summary.removable);
    assert!(matches!(
        ctx.profiles.remove(&parents).await,
        Err(ProfileError::ProfileHoldsArchivedAccounts)
    ));
    ctx.accounts.unarchive(&old).await.expect("unarchived");
    assert!(matches!(
        ctx.profiles.remove(&parents).await,
        Err(ProfileError::ProfileNotEmpty)
    ));
}

fn years(rows: &[PerformancePeriod]) -> Vec<i32> {
    rows.iter().map(|row| row.year).collect()
}

// PRF-S1 — PRF-040A, PRF-081: an archived account's rows end at the period of its latest
// transaction, one asset's too though it left earlier; the rows that stay keep their figures.
#[tokio::test]
async fn prf_s1_an_account_emptied_years_ago() {
    let ctx = ctx().await;
    let old = ctx.account("Old Broker").await;
    ctx.deposit(&old, "2015-03-02", micro(500)).await;
    ctx.buy(&old, "2015-03-03", 10, 50).await;
    ctx.sell(&old, "2016-06-01", 10, 60).await;
    ctx.withdraw(&old, "2019-05-10", micro(600)).await;
    let before = ctx.performance(Some(&old), None).await;
    let of_the_asset = ctx.performance(Some(&old), Some(&ctx.share)).await;

    ctx.archive(&old).await;

    let after = ctx.performance(Some(&old), None).await;
    assert_eq!(years(&after.yearly), [2019, 2018, 2017, 2016, 2015]);
    let latest = &after.monthly[0];
    assert_eq!((latest.year, latest.month), (2019, Some(5)));
    let scoped = ctx.performance(Some(&old), Some(&ctx.share)).await;
    assert_eq!(years(&scoped.yearly), [2019, 2018, 2017, 2016, 2015]);
    assert_eq!(
        (scoped.monthly[0].year, scoped.monthly[0].month),
        (2019, Some(5))
    );
    for (kept, were) in [
        (&after.yearly, &before.yearly),
        (&after.monthly, &before.monthly),
        (&scoped.yearly, &of_the_asset.yearly),
        (&scoped.monthly, &of_the_asset.monthly),
    ] {
        assert_eq!(
            format!("{kept:?}"),
            format!("{:?}", &were[were.len() - kept.len()..])
        );
    }
}

// PRF-S2 — PRF-040: unarchived, the rows run to the current period again, worth nothing.
#[tokio::test]
async fn prf_s2_unarchived() {
    let ctx = ctx().await;
    let old = ctx.account("Old Broker").await;
    ctx.deposit(&old, "2018-01-02", micro(500)).await;
    ctx.withdraw(&old, "2019-05-10", micro(500)).await;
    let before = ctx.performance(Some(&old), None).await;
    ctx.archive(&old).await;
    ctx.accounts.unarchive(&old).await.expect("unarchived");

    let after = ctx.performance(Some(&old), None).await;

    assert_eq!(format!("{after:?}"), format!("{before:?}"));
    assert!(after.yearly[0].year > 2019);
    assert!(after
        .yearly
        .iter()
        .filter(|row| row.year > 2019)
        .all(|row| row.end_value == 0));
}

// PRF-S3 — GPF-013, ACC-064: the whole portfolio's rows run to the current period, and count
// what the archived account held.
#[tokio::test]
async fn prf_s3_the_whole_portfolio() {
    let ctx = ctx().await;
    let old = ctx.account("Old Broker").await;
    let bank = ctx.account("Bank").await;
    ctx.deposit(&old, "2018-01-02", micro(10_000)).await;
    ctx.deposit(&bank, "2018-01-02", micro(5_000)).await;
    ctx.withdraw(&old, "2019-05-10", micro(10_000)).await;
    let before = ctx.performance(None, None).await;

    ctx.archive(&old).await;

    let after = ctx.performance(None, None).await;
    assert_eq!(format!("{after:?}"), format!("{before:?}"));
    assert!(after.yearly[0].year > 2019);
    let of_2018 = after.yearly.iter().find(|row| row.year == 2018);
    assert_eq!(of_2018.map(|row| row.end_value), Some(micro(15_000)));
}

// PRF-040A / PRF-043 — an archived account never used has no row.
#[tokio::test]
async fn prf_040a_an_archived_account_never_used_has_no_row() {
    let ctx = ctx().await;
    let old = ctx.account("Old Broker").await;
    ctx.archive(&old).await;
    let read = ctx.performance(Some(&old), None).await;
    assert!(read.yearly.is_empty() && read.monthly.is_empty());
}
