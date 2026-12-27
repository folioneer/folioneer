//! Integration tests for an Account Fee (AFE-S1 to AFE-S7): a charge taken from an account's
//! cash, counted as a cost and never as money taken out.
//!
//! Exercises the full stack through the public `folioneer_lib` API: the use cases → the
//! services as the application builds them → real in-memory SQLite. Invented data.

use folioneer_lib::context::account::EntryDate;
use folioneer_lib::context::account::{
    AccountError, AccountService, JournalFilter, Transaction, TransactionType,
};
use folioneer_lib::context::asset::{
    AssetClass, AssetServiceContract, CreateAssetDTO, SYSTEM_CATEGORY_ID,
};
use folioneer_lib::core::{Event, SideEffectEventBus};
use folioneer_lib::shared::domain::quantity::from_surface;
use folioneer_lib::shared::infrastructure::container::AppContainer;
use folioneer_lib::use_cases::files::data_export::{DataExportUseCase, ExportFormat};
use folioneer_lib::use_cases::performance::global_performance::GlobalPerformanceUseCase;
use folioneer_lib::use_cases::portfolio::account_details::{
    AccountDetailsResponse, AccountDetailsUseCase,
};
use folioneer_lib::use_cases::shared::performance::PerformancePeriod;
use folioneer_lib::use_cases::transaction::account_fee::AccountFeeUseCase;
use folioneer_lib::use_cases::transaction::cash::CashUseCase;
use folioneer_lib::use_cases::transaction::correction::CorrectionFields;
use folioneer_lib::use_cases::transaction::correction::CorrectionUseCase;
use folioneer_lib::use_cases::transaction::trade::TradeFigures;
use folioneer_lib::use_cases::transaction::trade::TradeUseCase;
use jiff::civil::Date;
use std::sync::Arc;

fn micro(v: i64) -> i64 {
    v * 1_000_000
}

fn day(text: &str) -> Date {
    text.parse().expect("a date")
}

struct Ctx {
    services: AppContainer,
    accounts: Arc<AccountService>,
    recording: CorrectionUseCase,
    trade: TradeUseCase,
    cash: CashUseCase,
    fees: AccountFeeUseCase,
    bus: Arc<SideEffectEventBus>,
    account: String,
}

/// One EUR account named "Broker", that `cash` was paid into on 2024-01-02.
async fn broker_with(cash: i64) -> Ctx {
    broker_in("EUR", cash).await
}

/// `broker_with`, the account kept in `currency`.
async fn broker_in(currency: &str, cash: i64) -> Ctx {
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
    let services = AppContainer::build(pool, None, None, Some(Arc::clone(&bus)));
    let accounts = Arc::clone(&services.account_service);
    let assets: Arc<dyn AssetServiceContract> = Arc::clone(&services.asset_service) as _;
    let account = services
        .account_service
        .create(
            "Broker".to_string(),
            String::new(),
            currency.to_string(),
            true,
        )
        .await
        .expect("account")
        .id;
    let ctx = Ctx {
        trade: TradeUseCase::new(Arc::clone(&accounts), Arc::clone(&assets)),
        recording: CorrectionUseCase::new(Arc::clone(&accounts), Arc::clone(&assets)),
        cash: CashUseCase::new(Arc::clone(&accounts), Arc::clone(&assets)),
        fees: AccountFeeUseCase::new(Arc::clone(&accounts), assets),
        accounts,
        services,
        bus,
        account,
    };
    ctx.cash
        .record_deposit(
            &ctx.account,
            EntryDate::on_the_day(day("2024-01-02")),
            cash,
            None,
        )
        .await
        .expect("deposit");
    ctx
}

impl Ctx {
    async fn charge(&self, date: &str, amount: i64) -> Result<Transaction, AccountError> {
        let note = Some("Custody fees".to_string());
        self.fees
            .record_account_fee(
                &self.account,
                EntryDate::new(day(date), day("2026-01-01")),
                amount,
                note,
            )
            .await
    }

    async fn remove(&self, transaction_id: &str) {
        self.recording
            .cancel_transaction(&self.account, transaction_id)
            .await
            .expect("removed");
    }

    /// One month of the account's performance, of the portfolio's, or of one asset's position.
    async fn month(&self, scope: Scope<'_>, year: i32, month: u8) -> PerformancePeriod {
        let (account, asset) = match scope {
            Scope::Account => (Some(self.account.as_str()), None),
            Scope::Portfolio => (None, None),
            Scope::Position(asset) => (Some(self.account.as_str()), Some(asset)),
        };
        GlobalPerformanceUseCase::new(
            Arc::clone(&self.accounts),
            Arc::clone(&self.services.asset_service) as _,
            Arc::clone(&self.services.currency_service),
        )
        .get_global_performance(account, asset)
        .await
        .expect("performance")
        .monthly
        .into_iter()
        .find(|row| row.year == year && row.month == Some(month))
        .expect("the month's row")
    }

    async fn details(&self) -> AccountDetailsResponse {
        AccountDetailsUseCase::new(
            Arc::clone(&self.accounts),
            Arc::clone(&self.services.asset_service) as _,
            Arc::clone(&self.services.currency_service),
        )
        .get_account_details(&self.account, None)
        .await
        .expect("details")
    }

    async fn cash(&self) -> i64 {
        self.accounts
            .get_by_id(&self.account)
            .await
            .expect("read")
            .expect("account");
        self.services
            .account_service
            .get_holdings_for_account(&self.account)
            .await
            .expect("holdings")
            .iter()
            .find(|holding| holding.asset_id == "system-cash-eur")
            .expect("cash")
            .quantity
    }

    /// The amounts of the account's fees, as the journal shows them.
    async fn fees_in_the_journal(&self) -> Vec<(Option<i64>, Option<String>)> {
        self.services
            .account_service
            .get_account_journal(&self.account, &JournalFilter::default())
            .await
            .expect("journal")
            .rows
            .into_iter()
            .filter(|row| row.transaction.transaction_type == TransactionType::AccountFee)
            .map(|row| (row.cash_out, row.transaction.note))
            .collect()
    }
}

enum Scope<'a> {
    Account,
    Portfolio,
    Position(&'a str),
}

// AFE-S1 — AFE-010, AFE-020, AFE-050: the fee takes cash, lowers the result and is no cash
// in/out, in the account's performance and in the portfolio's.
#[tokio::test]
async fn afe_s1_the_yearly_custody_fees() {
    let ctx = broker_with(micro(500)).await;
    let mut events = ctx.bus.subscribe();
    events.drain();
    let before = ctx.details().await;

    let fee = ctx.charge("2024-12-16", micro(48)).await.expect("recorded");

    assert_eq!(fee.transaction_type, TransactionType::AccountFee);
    assert_eq!(events.drain(), [Event::TransactionUpdated]);
    assert_eq!(ctx.cash().await, micro(452));
    for scope in [Scope::Account, Scope::Portfolio] {
        let december = ctx.month(scope, 2024, 12).await;
        assert_eq!(december.pnl, -micro(48));
        assert_eq!((december.cash_flow, december.asset_flow), (0, 0));
        assert_eq!(december.end_value, micro(452));
    }
    assert_eq!(
        ctx.fees_in_the_journal().await,
        [(Some(micro(48)), Some("Custody fees".to_string()))]
    );
    let after = ctx.details().await;
    assert_eq!(after.total_net_cash_input, before.total_net_cash_input);
    assert_eq!(
        after.total_capital_brought_in,
        before.total_capital_brought_in
    );
    assert_eq!(after.total_realized_pnl, before.total_realized_pnl);
}

// AFE-S2 — AFE-020: a fee the cash does not cover records nothing.
#[tokio::test]
async fn afe_s2_more_than_the_cash() {
    let ctx = broker_with(micro(20)).await;

    let refused = ctx.charge("2024-12-16", micro(36)).await;

    assert!(matches!(
        refused,
        Err(AccountError::InsufficientCash { current_balance_micros, currency })
            if current_balance_micros == micro(20) && currency == "EUR"
    ));
    assert_eq!(ctx.cash().await, micro(20));
    assert_eq!(ctx.fees_in_the_journal().await, []);
}

// AFE-S3 — AFE-030: a corrected amount replaces the first one.
#[tokio::test]
async fn afe_s3_a_wrong_amount() {
    let ctx = broker_with(micro(500)).await;
    let fee = ctx.charge("2024-12-16", micro(84)).await.expect("recorded");

    let corrected = ctx
        .recording
        .correct_transaction(
            &ctx.account,
            &fee.id,
            CorrectionFields {
                date: EntryDate::on_the_day(fee.date),
                quantity: micro(48),
                unit_price: fee.unit_price,
                currency: None,
                exchange_rate: Some(fee.exchange_rate),
                fees: 0,
                total: None,
                note: fee.note.clone(),
            },
        )
        .await
        .expect("corrected");

    assert_eq!(corrected.transaction_type, TransactionType::AccountFee);
    assert_eq!(ctx.cash().await, micro(452));
    assert_eq!(
        ctx.fees_in_the_journal().await,
        [(Some(micro(48)), Some("Custody fees".to_string()))]
    );
}

// AFE-030 — a fee's date and note are corrected; a correction the cash does not cover is
// refused and leaves the fee as it was (CSH-033).
#[tokio::test]
async fn afe_030_the_date_and_the_note_are_corrected_and_the_cash_judged() {
    let ctx = broker_with(micro(500)).await;
    let fee = ctx.charge("2024-12-16", micro(84)).await.expect("recorded");
    let correct = |amount: i64| {
        ctx.recording.correct_transaction(
            &ctx.account,
            &fee.id,
            CorrectionFields {
                date: EntryDate::on_the_day(day("2024-11-04")),
                quantity: amount,
                unit_price: fee.unit_price,
                currency: None,
                exchange_rate: Some(fee.exchange_rate),
                fees: 0,
                total: None,
                note: Some("Account keeping".to_string()),
            },
        )
    };

    let refused = correct(micro(501)).await;
    assert!(matches!(
        refused,
        Err(AccountError::InsufficientCash { .. })
    ));
    assert_eq!(ctx.cash().await, micro(416));

    let corrected = correct(micro(84)).await.expect("corrected");
    assert_eq!(corrected.date, day("2024-11-04"));
    assert_eq!(
        ctx.fees_in_the_journal().await,
        [(Some(micro(84)), Some("Account keeping".to_string()))]
    );
}

// AFE-020 / CSH-082 / CSH-033 — a fee is judged on every later day, and a deposit it spent
// is not removed.
#[tokio::test]
async fn csh_082_a_fee_is_judged_on_the_later_days_too() {
    let ctx = broker_with(micro(500)).await;
    ctx.cash
        .record_withdrawal(
            &ctx.account,
            EntryDate::on_the_day(day("2024-12-01")),
            micro(480),
            None,
        )
        .await
        .expect("withdrawal");

    let early = ctx.charge("2024-06-10", micro(48)).await;
    assert!(matches!(early, Err(AccountError::InsufficientCash { .. })));

    let deposit = ctx
        .cash
        .record_deposit(
            &ctx.account,
            EntryDate::on_the_day(day("2024-06-10")),
            micro(30),
            None,
        )
        .await
        .expect("deposit");
    ctx.charge("2024-06-10", micro(48)).await.expect("recorded");
    let removed = ctx
        .recording
        .cancel_transaction(&ctx.account, &deposit.id)
        .await;
    assert!(matches!(
        removed,
        Err(AccountError::InsufficientCash { .. })
    ));
}

// AFE-050 / GPF-041 — in the portfolio, a fee of an account in another currency lowers the
// result at the rate of the period's end.
#[tokio::test]
async fn afe_050_a_fee_in_another_currency_at_the_rate_of_the_period_end() {
    let ctx = broker_in("USD", micro(500)).await;
    let currencies = &ctx.services.currency_service;
    currencies
        .declare_currency_pair("USD".into(), "EUR".into())
        .await
        .expect("pair");
    for (date, rate) in [("2024-01-02", 500_000), ("2024-12-31", 600_000)] {
        currencies
            .record_currency_rate("USD".into(), "EUR".into(), day(date), rate)
            .await
            .expect("rate");
    }
    let before = ctx.month(Scope::Portfolio, 2024, 12).await;

    ctx.charge("2024-12-16", micro(50)).await.expect("recorded");

    let after = ctx.month(Scope::Portfolio, 2024, 12).await;
    assert_eq!(after.pnl - before.pnl, -micro(30));
    assert_eq!((after.cash_flow, after.asset_flow), (0, 0));
}

// AFE-S4 and AFE-S6 — AFE-030, AFE-050: a removed fee gives back the cash and the result.
#[tokio::test]
async fn afe_s4_afe_s6_a_removed_fee_gives_back_cash_and_result() {
    let ctx = broker_with(micro(500)).await;
    ctx.charge("2024-06-10", micro(48)).await.expect("recorded");
    let twice = ctx.charge("2024-06-10", micro(48)).await.expect("recorded");
    let before = ctx.month(Scope::Account, 2024, 6).await;

    ctx.remove(&twice.id).await;

    assert_eq!(ctx.cash().await, micro(452));
    let after = ctx.month(Scope::Account, 2024, 6).await;
    assert_eq!((before.pnl, after.pnl), (-micro(96), -micro(48)));
}

// AFE-S5 — AFE-050, AFE-051: a withdrawal recorded again as a fee moves the same amount from
// the cash in/out to the result, and leaves the position held as it was.
#[tokio::test]
async fn afe_s5_a_fee_typed_as_a_withdrawal_before() {
    let ctx = broker_with(micro(1_000)).await;
    let ardent = ctx
        .services
        .asset_service
        .create_asset(CreateAssetDTO {
            kind: None,
            name: "Ardent".to_string(),
            reference: "ARD".to_string(),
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
    ctx.trade
        .buy_holding(
            &ctx.account,
            TradeFigures {
                asset_id: ardent.clone(),
                date: EntryDate::on_the_day(day("2024-01-10")),
                quantity: from_surface(micro(10)),
                unit_price: micro(50),
                exchange_rate: Some(micro(1)),
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .expect("purchase");
    let typed = ctx
        .cash
        .record_withdrawal(
            &ctx.account,
            EntryDate::on_the_day(day("2024-03-05")),
            micro(48),
            None,
        )
        .await
        .expect("withdrawal");
    let cash = ctx.cash().await;
    let march = ctx.month(Scope::Account, 2024, 3).await;
    let position = ctx.month(Scope::Position(&ardent), 2024, 3).await;

    ctx.remove(&typed.id).await;
    ctx.charge("2024-03-05", micro(48)).await.expect("recorded");

    assert_eq!(ctx.cash().await, cash);
    let after = ctx.month(Scope::Account, 2024, 3).await;
    assert_eq!(after.cash_flow - march.cash_flow, micro(48));
    assert_eq!(after.pnl - march.pnl, -micro(48));
    let position_after = ctx.month(Scope::Position(&ardent), 2024, 3).await;
    assert_eq!(format!("{position_after:?}"), format!("{position:?}"));
}

// AFE-S7 — EXP-023, EXP-024, EXP-031, EXP-032: the fee's row in the export names no asset.
#[tokio::test]
async fn afe_s7_the_fee_in_the_export() {
    let ctx = broker_with(micro(500)).await;
    ctx.charge("2024-12-16", micro(48)).await.expect("recorded");
    let out = tempfile::tempdir().expect("folder");

    let report = DataExportUseCase::new(
        Arc::clone(&ctx.accounts),
        Arc::clone(&ctx.services.asset_service) as _,
        Arc::clone(&ctx.services.currency_service),
    )
    .export(ExportFormat::Json, out.path())
    .await
    .expect("exported");

    let written = std::fs::read_to_string(report.written_to).expect("the file");
    let value: serde_json::Value = serde_json::from_str(&written).expect("JSON");
    assert_eq!(value["version"], 10);
    let fee = &value["transactions"][1];
    assert_eq!(fee["type"], "AccountFee");
    assert_eq!(fee["total_amount"], "48");
    assert_eq!(fee["quantity"], "48");
    for empty in ["unit_price", "exchange_rate", "fees"] {
        assert!(fee[empty].is_null(), "{empty}");
    }
    assert_eq!(fee["note"], "Custody fees");
    assert!(fee["asset_id"].is_null());
    assert!(fee["realized_pnl"].is_null());
}

// AFE-010 — what a withdrawal refuses, a fee does, each with the same error.
#[tokio::test]
async fn afe_010_refused_as_a_withdrawal_is() {
    let ctx = broker_with(micro(500)).await;
    let above_the_limit = micro(100_000_000_001);
    for (date, amount) in [
        ("2024-12-16", 0),
        ("2024-12-16", -1),
        ("2024-12-16", above_the_limit),
        ("1899-12-31", micro(1)),
        ("9999-01-01", micro(1)),
    ] {
        let withdrawal = ctx
            .cash
            .record_withdrawal(
                &ctx.account,
                EntryDate::new(day(date), day("2026-01-01")),
                amount,
                None,
            )
            .await
            .expect_err("a withdrawal is refused");
        let fee = ctx
            .charge(date, amount)
            .await
            .expect_err("a fee is refused");
        assert_eq!(format!("{fee:?}"), format!("{withdrawal:?}"));
    }
    let unknown = ctx
        .fees
        .record_account_fee(
            "nowhere",
            EntryDate::on_the_day(day("2024-12-16")),
            micro(1),
            None,
        )
        .await;
    assert!(matches!(unknown, Err(AccountError::AccountNotFound { .. })));
}

// AFE-010 / ACC-061 — an archived account takes no fee.
#[tokio::test]
async fn afe_010_an_archived_account_is_refused() {
    let ctx = broker_with(micro(500)).await;
    ctx.cash
        .record_withdrawal(
            &ctx.account,
            EntryDate::on_the_day(day("2024-06-01")),
            micro(500),
            None,
        )
        .await
        .expect("emptied");
    ctx.accounts.archive(&ctx.account).await.expect("archived");

    let refused = ctx.charge("2024-05-01", micro(1)).await;

    assert!(matches!(refused, Err(AccountError::ArchivedAccount { .. })));
}
