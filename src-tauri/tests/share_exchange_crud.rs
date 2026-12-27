//! Integration tests for the share exchange's core (SHX spec, #957): one asset given for
//! another within an account, the cost moved, a cash part taking its share, the lots kept
//! under FIFO, the figures following the given holding, read and cancelled as one.
//!
//! Exercises the full stack through the public `folioneer_lib` API:
//! `ShareExchangeUseCase` → `AccountService` / `AssetService` / `CurrencyService` → real
//! in-memory SQLite. No mocks — per test-rules.md Tier 3 constraint.

#[path = "common/day.rs"]
mod day;

use day::day;
use folioneer_lib::context::account::EntryDate;
use folioneer_lib::context::account::{
    AccountError, AccountService, AmountPaid, CostBasisMethod, FractionEntry, FractionPart, PaidIn,
    PaymentTerms, SqliteAccountRepository, SqliteHoldingRepository, SqliteTransactionRepository,
    TransactionType,
};
use folioneer_lib::context::asset::{
    AssetClass, AssetService, CreateAssetDTO, SqliteAssetCategoryRepository,
    SqliteAssetPriceRepository, SqliteAssetRepository, SYSTEM_CATEGORY_ID,
};
use folioneer_lib::context::currency::{
    CurrencyService, SqliteCurrencyPairRepository, SqliteCurrencyRateRepository,
};
use folioneer_lib::core::{Event, SideEffectEventBus};
use folioneer_lib::use_cases::transaction::cash::CashUseCase;
use folioneer_lib::use_cases::transaction::correction::CorrectionFields;
use folioneer_lib::use_cases::transaction::correction::CorrectionUseCase;
use folioneer_lib::use_cases::transaction::fraction::FractionUseCase;
use folioneer_lib::use_cases::transaction::income::IncomeUseCase;
use folioneer_lib::use_cases::transaction::share_exchange::{
    ShareExchangeCorrection, ShareExchangeError, ShareExchangeRequest, ShareExchangeTask,
    ShareExchangeUseCase,
};
use folioneer_lib::use_cases::transaction::trade::TradeFigures;
use folioneer_lib::use_cases::transaction::trade::TradeUseCase;
use std::sync::Arc;

const CASH: &str = "system-cash-eur";

fn micro(v: i64) -> i64 {
    v * 1_000_000
}

fn units(v: i64) -> i64 {
    folioneer_lib::shared::domain::quantity::from_surface(micro(v))
}

async fn make_pool() -> sqlx::Pool<sqlx::Sqlite> {
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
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

struct Ctx {
    exchange: ShareExchangeUseCase,
    recording: CorrectionUseCase,
    fractions: FractionUseCase,
    trade: TradeUseCase,
    income: IncomeUseCase,
    cash: CashUseCase,
    account_service: Arc<AccountService>,
    asset_service: Arc<AssetService>,
    bus: Arc<SideEffectEventBus>,
}

async fn build_ctx() -> Ctx {
    let pool = make_pool().await;
    let bus = Arc::new(SideEffectEventBus::new());
    let account_service = Arc::new(
        AccountService::new(
            Box::new(SqliteAccountRepository::new(pool.clone())),
            Box::new(SqliteHoldingRepository::new(pool.clone())),
            Box::new(SqliteTransactionRepository::new(pool.clone())),
        )
        .with_event_bus(Arc::clone(&bus)),
    );
    let asset_service = Arc::new(
        AssetService::new(
            Box::new(SqliteAssetRepository::new(pool.clone())),
            Box::new(SqliteAssetCategoryRepository::new(pool.clone())),
            Box::new(SqliteAssetPriceRepository::new(pool.clone())),
        )
        .with_event_bus(Arc::clone(&bus)),
    );
    let currency_service = Arc::new(CurrencyService::new(
        Box::new(SqliteCurrencyPairRepository::new(pool.clone())),
        Box::new(SqliteCurrencyRateRepository::new(pool.clone())),
    ));
    Ctx {
        exchange: ShareExchangeUseCase::new(
            account_service.clone(),
            asset_service.clone(),
            currency_service,
        ),
        trade: TradeUseCase::new(account_service.clone(), asset_service.clone()),
        recording: CorrectionUseCase::new(account_service.clone(), asset_service.clone()),
        fractions: FractionUseCase::new(account_service.clone(), asset_service.clone()),
        income: IncomeUseCase::new(account_service.clone(), asset_service.clone()),
        cash: CashUseCase::new(account_service.clone(), asset_service.clone()),
        account_service,
        asset_service,
        bus,
    }
}

async fn asset(ctx: &Ctx, reference: &str) -> String {
    asset_in(ctx, reference, "EUR").await
}

async fn asset_in(ctx: &Ctx, reference: &str, currency: &str) -> String {
    ctx.asset_service
        .create_asset(CreateAssetDTO {
            kind: None,
            name: format!("Company {reference}"),
            reference: reference.to_string(),
            isin: None,
            class: AssetClass::Stocks,
            currency: currency.to_string(),
            risk_level: 4,
            category_id: SYSTEM_CATEGORY_ID.to_string(),
            exchange: None,
            interest_bearing: false,
        })
        .await
        .unwrap()
        .id
}

/// An EUR account with 10 000 deposited, under `method`.
async fn account(ctx: &Ctx, method: CostBasisMethod) -> String {
    let account = ctx
        .account_service
        .create("PEA".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    ctx.cash
        .record_deposit(
            &account.id,
            EntryDate::on_the_day(day("2024-01-01")),
            micro(10_000),
            None,
        )
        .await
        .unwrap();
    if method == CostBasisMethod::Fifo {
        ctx.account_service
            .change_cost_basis_method(&account.id, method)
            .await
            .unwrap();
    }
    account.id
}

async fn buy(ctx: &Ctx, account: &str, asset: &str, date: &str, quantity: i64, price: i64) {
    ctx.trade
        .buy_holding(
            account,
            TradeFigures {
                asset_id: asset.to_string(),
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
        .unwrap();
}

fn request(
    given: &str,
    received: &str,
    quantity_given: i64,
    quantity_received: i64,
) -> ShareExchangeRequest {
    ShareExchangeRequest {
        asset_given_id: given.to_string(),
        asset_received_id: received.to_string(),
        date: EntryDate::on_the_day(day("2024-06-01")),
        quantity_given: units(quantity_given),
        quantity_received: units(quantity_received),
        cash_paid: None,
        cash_rate: None,
        value_received: None,
        value_rate: None,
        note: Some("Merger".to_string()),
        spin_off: false,
        spin_off_percentage: None,
        fraction: None,
    }
}

async fn holding(ctx: &Ctx, account: &str, asset: &str) -> (i64, i64, i64) {
    ctx.account_service
        .get_holding_by_account_asset(account, asset)
        .await
        .unwrap()
        .map(|h| (h.quantity, h.average_price, h.total_realized_pnl))
        .unwrap_or((0, 0, 0))
}

/// An EUR account holding 10 of A bought at 50 (cost 500), and asset B.
async fn seed(ctx: &Ctx) -> (String, String, String) {
    let a = asset(ctx, "AAA").await;
    let b = asset(ctx, "BBB").await;
    let account = account(ctx, CostBasisMethod::WeightedAverage).await;
    buy(ctx, &account, &a, "2024-01-15", 10, 50).await;
    (account, a, b)
}

// TRX-020 — the unit cost the shares received take (SHX-020) is held to the largest amount:
// a cost of twenty thousand over one hundred-millionth of a share is refused, nothing
// written; over two, at the limit, it is recorded.
#[tokio::test]
async fn trx_020_a_unit_cost_past_the_limit_is_refused() {
    let ctx = build_ctx().await;
    let a = asset(&ctx, "AAA").await;
    let b = asset(&ctx, "BBB").await;
    let account = account(&ctx, CostBasisMethod::WeightedAverage).await;
    ctx.cash
        .record_deposit(
            &account,
            EntryDate::on_the_day(day("2024-01-02")),
            micro(10_000),
            None,
        )
        .await
        .unwrap();
    buy(&ctx, &account, &a, "2024-01-15", 10, 2_000).await;
    let exchange = |quantity_received| ShareExchangeRequest {
        quantity_received,
        ..request(&a, &b, 10, 1)
    };

    let refused = ctx
        .exchange
        .record_share_exchange(&account, exchange(1))
        .await;
    assert!(
        matches!(
            refused,
            Err(ShareExchangeError::Account(
                AccountError::UnitPriceOutOfRange
            ))
        ),
        "{refused:?}"
    );
    assert_eq!(holding(&ctx, &account, &b).await.0, 0, "nothing written");

    ctx.exchange
        .record_share_exchange(&account, exchange(2))
        .await
        .expect("at the limit");
    assert_eq!(holding(&ctx, &account, &b).await.0, 2);
}

// SHX-020 / SHX-022 / SHX-024 — without cash, the shares received keep the whole cost given
// up; the given position closes, nothing is realized and no cash moves.
#[tokio::test]
async fn shx_020_the_cost_given_up_moves_to_the_shares_received() {
    let ctx = build_ctx().await;
    let (account, a, b) = seed(&ctx).await;
    let cash_before = holding(&ctx, &account, CASH).await.0;

    let parts = ctx
        .exchange
        .record_share_exchange(&account, request(&a, &b, 10, 5))
        .await
        .expect("recorded");

    assert_eq!(parts.len(), 2, "no cash part without cash paid");
    assert_eq!(holding(&ctx, &account, &a).await, (0, micro(50), 0));
    assert_eq!(
        holding(&ctx, &account, &b).await,
        (units(5), micro(100), 0),
        "5 received at the 500 given up"
    );
    assert_eq!(holding(&ctx, &account, CASH).await.0, cash_before);
}

// SHX-021 — a cash part credits the cash and takes cost × cash ÷ (cash + value) of the cost;
// the rest of the cost goes to the shares received.
#[tokio::test]
async fn shx_021_a_cash_part_takes_its_share_of_the_cost_and_realizes_the_rest() {
    let ctx = build_ctx().await;
    let (account, a, b) = seed(&ctx).await;
    let cash_before = holding(&ctx, &account, CASH).await.0;
    let with_cash = ShareExchangeRequest {
        cash_paid: Some(micro(100)),
        value_received: Some(micro(200)),
        ..request(&a, &b, 10, 4)
    };

    ctx.exchange
        .record_share_exchange(&account, with_cash)
        .await
        .expect("recorded");

    // value 4 × 200 = 800; share = floor(500 × 100 ÷ 900) = 55.555555; realized 44.444445.
    let (_, _, realized) = holding(&ctx, &account, &a).await;
    assert_eq!(
        realized, 44_444_445,
        "the cash part's result counts on the given holding"
    );
    let (quantity, average, _) = holding(&ctx, &account, &b).await;
    assert_eq!(quantity, units(4));
    assert_eq!(average, 111_111_111, "444.444445 over 4, rounded down");
    assert_eq!(
        holding(&ctx, &account, CASH).await.0,
        cash_before + micro(100)
    );
}

// SHX-023 — under FIFO the shares received keep the lots the given side took, each with its
// date, scaled to the quantity and the cost received.
#[tokio::test]
async fn shx_023_under_fifo_the_shares_received_keep_the_lots_and_their_dates() {
    let ctx = build_ctx().await;
    let a = asset(&ctx, "AAA").await;
    let b = asset(&ctx, "BBB").await;
    let account = account(&ctx, CostBasisMethod::Fifo).await;
    buy(&ctx, &account, &a, "2024-01-10", 2, 100).await;
    buy(&ctx, &account, &a, "2024-02-10", 3, 200).await;

    ctx.exchange
        .record_share_exchange(&account, request(&a, &b, 5, 10))
        .await
        .expect("recorded");

    let lots = ctx
        .account_service
        .holding_lots(&account, &b)
        .await
        .unwrap()
        .lots;
    let read: Vec<(String, i64)> = lots
        .iter()
        .map(|lot| (lot.acquired_on.to_string(), lot.cost))
        .collect();
    assert_eq!(
        read,
        vec![
            ("2024-01-10".to_string(), micro(200)),
            ("2024-02-10".to_string(), micro(600)),
        ]
    );
    assert_eq!(lots[0].quantity, "4");
    assert_eq!(lots[1].quantity, "6");
}

// SHX-025 — a purchase of the given asset backdated before the exchange re-costs it: the
// shares received follow.
#[tokio::test]
async fn shx_025_the_shares_received_follow_the_given_holding() {
    let ctx = build_ctx().await;
    let (account, a, b) = seed(&ctx).await;
    ctx.exchange
        .record_share_exchange(&account, request(&a, &b, 10, 5))
        .await
        .expect("recorded");

    buy(&ctx, &account, &a, "2024-01-20", 2, 80).await;

    // 10 at 50 and 2 at 80: average 55; the exchange gives up 10 at 550.
    assert_eq!(holding(&ctx, &account, &b).await.1, micro(110));
    assert_eq!(holding(&ctx, &account, &a).await.0, units(2));
}

// SHX-012 — the quantity given is held on the date; a sale backdated before the exchange that
// would leave its given side short is refused.
#[tokio::test]
async fn shx_012_the_quantity_given_is_held_and_stays_held() {
    let ctx = build_ctx().await;
    let (account, a, b) = seed(&ctx).await;

    let above = ctx
        .exchange
        .record_share_exchange(&account, request(&a, &b, 11, 5))
        .await;
    assert!(
        matches!(
            above,
            Err(ShareExchangeError::Account(AccountError::Oversell { .. }))
        ),
        "{above:?}"
    );

    ctx.exchange
        .record_share_exchange(&account, request(&a, &b, 10, 5))
        .await
        .expect("recorded");
    let backdated = ctx
        .trade
        .sell_holding(
            &account,
            TradeFigures {
                asset_id: a.clone(),
                date: EntryDate::on_the_day(day("2024-03-01")),
                quantity: units(1),
                unit_price: micro(60),
                exchange_rate: Some(micro(1)),
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await;
    assert!(
        matches!(backdated, Err(AccountError::CascadingOversell)),
        "{backdated:?}"
    );
}

// SHX-040 / SHX-050 — read as one, then cancelled as one: the given holding is back, the
// received one gone; refused while a later sale of the asset received depends on it.
#[tokio::test]
async fn shx_040_an_exchange_is_read_and_cancelled_as_one() {
    let ctx = build_ctx().await;
    let (account, a, b) = seed(&ctx).await;
    let parts = ctx
        .exchange
        .record_share_exchange(&account, request(&a, &b, 10, 5))
        .await
        .expect("recorded");
    let id = parts[0].share_exchange_id.clone().expect("linked");

    let view = ctx.exchange.get_share_exchange(&id).await.expect("read");
    assert_eq!(
        (
            view.asset_given_id.as_str(),
            view.asset_received_id.as_str()
        ),
        (a.as_str(), b.as_str())
    );
    assert_eq!(
        (view.cost_given, view.cost_received),
        (micro(500), micro(500))
    );
    assert_eq!(view.note.as_deref(), Some("Merger"));

    ctx.trade
        .sell_holding(
            &account,
            TradeFigures {
                asset_id: b.clone(),
                date: EntryDate::on_the_day(day("2024-07-01")),
                quantity: units(5),
                unit_price: micro(120),
                exchange_rate: Some(micro(1)),
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .expect("sold");
    let refused = ctx.account_service.cancel_share_exchange(&id).await;
    assert!(
        matches!(refused, Err(AccountError::CascadingOversell)),
        "{refused:?}"
    );

    let sale = ctx
        .account_service
        .get_transactions(&account, &b)
        .await
        .unwrap()
        .into_iter()
        .find(|t| t.transaction_type == TransactionType::Sell)
        .expect("sale");
    ctx.recording
        .cancel_transaction(&account, &sale.id)
        .await
        .expect("sale removed");
    // Cancelling a part cancels the whole exchange.
    let received_part = parts
        .iter()
        .find(|t| t.transaction_type == TransactionType::ShareExchangeReceived)
        .expect("a received side");
    ctx.recording
        .cancel_transaction(&account, &received_part.id)
        .await
        .expect("cancelled");
    assert_eq!(holding(&ctx, &account, &a).await.0, units(10));
    assert_eq!(holding(&ctx, &account, &b).await.0, 0);
    let unknown = ctx.exchange.get_share_exchange(&id).await;
    assert!(matches!(
        unknown,
        Err(ShareExchangeError::Account(
            AccountError::ShareExchangeNotFound
        ))
    ));
}

// SHX-011 / SHX-011A — the value defaults to the price recorded on the date; with cash and no value, given
// or recorded, the exchange is refused.
#[tokio::test]
async fn shx_011_the_value_is_the_price_recorded_on_the_date() {
    let ctx = build_ctx().await;
    let (account, a, b) = seed(&ctx).await;
    let with_cash = ShareExchangeRequest {
        cash_paid: Some(micro(100)),
        ..request(&a, &b, 10, 4)
    };

    let missing = ctx
        .exchange
        .record_share_exchange(&account, with_cash.clone())
        .await;
    assert!(
        matches!(
            missing,
            Err(ShareExchangeError::Account(
                AccountError::ShareExchangeValueMissing
            ))
        ),
        "{missing:?}"
    );

    ctx.asset_service
        .record_asset_price_in_micros(&b, day("2024-06-01"), micro(200))
        .await
        .unwrap();
    let parts = ctx
        .exchange
        .record_share_exchange(&account, with_cash)
        .await
        .expect("recorded");
    let received = parts
        .iter()
        .find(|t| t.transaction_type == TransactionType::ShareExchangeReceived)
        .expect("a received side");
    assert_eq!(received.value_received, Some(micro(200)));
    assert_eq!(received.total_amount, 444_444_445);
}

// SHX-010 — a rate other than one between the same currencies, one asset given for itself and
// a Cash Asset are each refused.
#[tokio::test]
async fn shx_010_what_an_exchange_refuses() {
    let ctx = build_ctx().await;
    let (account, a, b) = seed(&ctx).await;

    let rate = ctx
        .exchange
        .record_share_exchange(
            &account,
            ShareExchangeRequest {
                cash_paid: Some(micro(100)),
                cash_rate: Some(micro(2)),
                value_received: Some(micro(200)),
                ..request(&a, &b, 10, 4)
            },
        )
        .await;
    assert!(
        matches!(
            rate,
            Err(ShareExchangeError::Account(
                AccountError::ShareExchangeRateNotOne
            ))
        ),
        "{rate:?}"
    );

    let same = ctx
        .exchange
        .record_share_exchange(&account, request(&a, &a, 10, 4))
        .await;
    assert!(
        matches!(
            same,
            Err(ShareExchangeError::Account(
                AccountError::ShareExchangeSameAsset
            ))
        ),
        "{same:?}"
    );

    let cash = ctx
        .exchange
        .record_share_exchange(&account, request(&a, CASH, 10, 4))
        .await;
    assert!(
        matches!(
            cash,
            Err(ShareExchangeError::UseCase(
                ShareExchangeTask::ShareExchangeOfCash
            ))
        ),
        "{cash:?}"
    );
}

// SHX-031 — a part of an exchange is not corrected through the transactions' modification:
// it is refused, and stays a part of its exchange.
#[tokio::test]
async fn shx_031_a_part_is_not_corrected_alone() {
    let ctx = build_ctx().await;
    let (account, a, b) = seed(&ctx).await;
    let parts = ctx
        .exchange
        .record_share_exchange(&account, request(&a, &b, 10, 5))
        .await
        .expect("recorded");
    let received = parts
        .iter()
        .find(|t| t.transaction_type == TransactionType::ShareExchangeReceived)
        .expect("a received side");

    let refused = ctx
        .recording
        .correct_transaction(
            &account,
            &received.id,
            CorrectionFields {
                date: EntryDate::on_the_day(day("2024-06-01")),
                quantity: units(6),
                unit_price: micro(100),
                currency: None,
                exchange_rate: Some(micro(1)),
                fees: 0,
                total: None,
                note: None,
            },
        )
        .await;
    assert!(
        matches!(refused, Err(AccountError::PartOfShareExchange)),
        "{refused:?}"
    );
    let id = received.share_exchange_id.clone().expect("linked");
    let view = ctx
        .exchange
        .get_share_exchange(&id)
        .await
        .expect("still one");
    assert_eq!(view.quantity_received, units(5));
}

// SHX-029 — recording an exchange, and cancelling it, each publish `TransactionUpdated` once.
#[tokio::test]
async fn shx_029_an_exchange_is_announced_once() {
    let ctx = build_ctx().await;
    let (account, a, b) = seed(&ctx).await;
    let mut rx = ctx.bus.subscribe();
    let updated = |events: Vec<Event>| {
        events
            .into_iter()
            .filter(|e| *e == Event::TransactionUpdated)
            .count()
    };

    let parts = ctx
        .exchange
        .record_share_exchange(&account, request(&a, &b, 10, 5))
        .await
        .expect("recorded");
    assert_eq!(updated(rx.drain()), 1, "recorded");
    let id = parts[0].share_exchange_id.clone().expect("linked");
    ctx.account_service
        .cancel_share_exchange(&id)
        .await
        .expect("cancelled");
    assert_eq!(updated(rx.drain()), 1, "cancelled");
}

// ROC-031 (SHX-030, SHX-040) — a correction or a cancellation that leaves a return of capital
// of the asset received before any holding is refused.
#[tokio::test]
async fn roc_031_an_exchange_never_leaves_a_return_of_capital_before_any_holding() {
    let ctx = build_ctx().await;
    let (account, a, b) = seed(&ctx).await;
    let parts = ctx
        .exchange
        .record_share_exchange(&account, request(&a, &b, 10, 5))
        .await
        .expect("recorded");
    let id = parts[0].share_exchange_id.clone().expect("linked");
    ctx.account_service
        .record_return_of_capital(
            &account,
            b.clone(),
            PaymentTerms::new(
                EntryDate::on_the_day(day("2024-07-01")),
                micro(10),
                PaidIn::new("EUR", micro(1)),
                None,
            ),
        )
        .await
        .expect("a return of capital");

    let later = ShareExchangeCorrection {
        date: EntryDate::on_the_day(day("2024-08-01")),
        ..correction(10, 5)
    };
    let moved = ctx.exchange.correct_share_exchange(&id, later).await;
    assert!(
        matches!(
            moved,
            Err(ShareExchangeError::Account(
                AccountError::ReturnOfCapitalBeforeHolding
            ))
        ),
        "{moved:?}"
    );
    let cancelled = ctx.account_service.cancel_share_exchange(&id).await;
    assert!(
        matches!(cancelled, Err(AccountError::ReturnOfCapitalBeforeHolding)),
        "{cancelled:?}"
    );
}

// SHX-040 — a cancellation that leaves a dividend of the asset received before any holding,
// or a later withdrawal short of the cash part's cash, is refused.
#[tokio::test]
async fn shx_040_a_cancellation_leaving_a_dividend_or_a_debit_short_is_refused() {
    let ctx = build_ctx().await;
    let (account, a, b) = seed(&ctx).await;
    let parts = ctx
        .exchange
        .record_share_exchange(&account, request(&a, &b, 10, 5))
        .await
        .expect("recorded");
    let id = parts[0].share_exchange_id.clone().expect("linked");
    ctx.income
        .record_dividend(
            &account,
            b.clone(),
            EntryDate::on_the_day(day("2024-07-01")),
            AmountPaid::new(micro(10), None, Some(micro(1))),
            None,
        )
        .await
        .expect("dividend");
    let dividend = ctx.account_service.cancel_share_exchange(&id).await;
    assert!(
        matches!(dividend, Err(AccountError::DividendBeforeHolding)),
        "{dividend:?}"
    );

    let ctx = build_ctx().await;
    let (account, a, b) = seed(&ctx).await;
    let with_cash = ShareExchangeRequest {
        cash_paid: Some(micro(100)),
        value_received: Some(micro(200)),
        ..request(&a, &b, 10, 4)
    };
    let parts = ctx
        .exchange
        .record_share_exchange(&account, with_cash)
        .await
        .expect("recorded");
    let id = parts[0].share_exchange_id.clone().expect("linked");
    let balance = holding(&ctx, &account, CASH).await.0;
    ctx.cash
        .record_withdrawal(
            &account,
            EntryDate::on_the_day(day("2024-07-01")),
            balance,
            None,
        )
        .await
        .expect("everything withdrawn");
    let short = ctx.account_service.cancel_share_exchange(&id).await;
    assert!(
        matches!(short, Err(AccountError::InsufficientCash { .. })),
        "{short:?}"
    );
}

// SHX-011 — a value in another currency takes the rate given, else the stored rate of the
// date; with neither it is refused.
#[tokio::test]
async fn shx_011_a_value_in_another_currency_needs_its_rate() {
    let ctx = build_ctx().await;
    let a = asset(&ctx, "AAA").await;
    let b = asset_in(&ctx, "BBB", "USD").await;
    let account = account(&ctx, CostBasisMethod::WeightedAverage).await;
    buy(&ctx, &account, &a, "2024-01-15", 10, 50).await;
    let valued = ShareExchangeRequest {
        cash_paid: Some(micro(100)),
        value_received: Some(micro(250)),
        ..request(&a, &b, 10, 4)
    };

    let missing = ctx
        .exchange
        .record_share_exchange(&account, valued.clone())
        .await;
    assert!(
        matches!(
            missing,
            Err(ShareExchangeError::Account(
                AccountError::ShareExchangeRateMissing { .. }
            ))
        ),
        "{missing:?}"
    );

    let parts = ctx
        .exchange
        .record_share_exchange(
            &account,
            ShareExchangeRequest {
                value_rate: Some(800_000),
                ..valued
            },
        )
        .await
        .expect("recorded");
    // value 4 × 250 USD × 0.8 = 800 EUR; share = floor(500 × 100 ÷ 900) = 55.555555.
    let received = parts
        .iter()
        .find(|t| t.transaction_type == TransactionType::ShareExchangeReceived)
        .expect("a received side");
    assert_eq!(received.total_amount, 444_444_445);
    assert_eq!(received.exchange_rate, 800_000);
}

// SHX-025 — a chain: the asset received is exchanged again, and a write before the first
// exchange reaches the last asset received.
#[tokio::test]
async fn shx_025_a_chain_of_exchanges_follows_to_its_end() {
    let ctx = build_ctx().await;
    let (account, a, b) = seed(&ctx).await;
    let c = asset(&ctx, "CCC").await;
    ctx.exchange
        .record_share_exchange(&account, request(&a, &b, 10, 5))
        .await
        .expect("first");
    ctx.exchange
        .record_share_exchange(
            &account,
            ShareExchangeRequest {
                date: EntryDate::on_the_day(day("2024-08-01")),
                ..request(&b, &c, 5, 20)
            },
        )
        .await
        .expect("second");

    buy(&ctx, &account, &a, "2024-01-20", 2, 80).await;

    // A gives up 10 at 550, B then 5 at 550: C holds 20 at 27.5.
    assert_eq!(
        holding(&ctx, &account, &c).await,
        (units(20), 27_500_000, 0)
    );
}

// SHX-025 / CBM-030 — a change of method re-costs an exchange: under FIFO the shares received
// keep the lots of the shares given up.
#[tokio::test]
async fn shx_025_a_change_of_method_re_costs_the_exchange() {
    let ctx = build_ctx().await;
    let a = asset(&ctx, "AAA").await;
    let b = asset(&ctx, "BBB").await;
    let account = account(&ctx, CostBasisMethod::WeightedAverage).await;
    buy(&ctx, &account, &a, "2024-01-10", 2, 100).await;
    buy(&ctx, &account, &a, "2024-02-10", 3, 200).await;
    ctx.exchange
        .record_share_exchange(&account, request(&a, &b, 2, 4))
        .await
        .expect("recorded");
    // Weighted average: 2 of A at 160 → B costs 320.
    assert_eq!(holding(&ctx, &account, &b).await.1, micro(80));

    ctx.account_service
        .change_cost_basis_method(&account, CostBasisMethod::Fifo)
        .await
        .expect("changed");

    // FIFO: the 2 given are the oldest, bought at 100 → B costs 200, dated 2024-01-10.
    assert_eq!(holding(&ctx, &account, &b).await.1, micro(50));
    let lots = ctx
        .account_service
        .holding_lots(&account, &b)
        .await
        .unwrap()
        .lots;
    assert_eq!(lots.len(), 1);
    assert_eq!(lots[0].acquired_on, day("2024-01-10"));
}

// SHX-010 / SHX-010A — an unknown asset, an archived one, a rate other than one for a value in the
// account's own currency and a rate for a cash part the exchange does not have are refused.
#[tokio::test]
async fn shx_010_more_of_what_an_exchange_refuses() {
    let ctx = build_ctx().await;
    let (account, a, b) = seed(&ctx).await;

    let unknown = ctx
        .exchange
        .record_share_exchange(&account, request(&a, "no-such-asset", 10, 5))
        .await;
    assert!(
        matches!(
            unknown,
            Err(ShareExchangeError::UseCase(
                ShareExchangeTask::AssetNotFound
            ))
        ),
        "{unknown:?}"
    );

    let rate = ctx
        .exchange
        .record_share_exchange(
            &account,
            ShareExchangeRequest {
                value_received: Some(micro(200)),
                value_rate: Some(micro(2)),
                ..request(&a, &b, 10, 5)
            },
        )
        .await;
    assert!(
        matches!(
            rate,
            Err(ShareExchangeError::Account(
                AccountError::ShareExchangeRateNotOne
            ))
        ),
        "{rate:?}"
    );

    let without_cash = ctx
        .exchange
        .record_share_exchange(
            &account,
            ShareExchangeRequest {
                cash_rate: Some(micro(1)),
                ..request(&a, &b, 10, 5)
            },
        )
        .await;
    assert!(
        matches!(
            without_cash,
            Err(ShareExchangeError::Account(
                AccountError::ShareExchangeRateWithoutCash
            ))
        ),
        "{without_cash:?}"
    );

    let rate_without_value = ctx
        .exchange
        .record_share_exchange(
            &account,
            ShareExchangeRequest {
                value_rate: Some(micro(1)),
                ..request(&a, &b, 10, 5)
            },
        )
        .await;
    assert!(
        matches!(
            rate_without_value,
            Err(ShareExchangeError::Account(
                AccountError::ShareExchangeRateWithoutValue
            ))
        ),
        "{rate_without_value:?}"
    );

    ctx.asset_service.archive_asset(&b).await.unwrap();
    let archived = ctx
        .exchange
        .record_share_exchange(&account, request(&a, &b, 10, 5))
        .await;
    assert!(
        matches!(
            archived,
            Err(ShareExchangeError::UseCase(
                ShareExchangeTask::ArchivedAsset
            ))
        ),
        "{archived:?}"
    );
}

// SHX-011A — without a cash part, a price in another currency with no stored rate leaves the
// value none instead of refusing what nothing typed.
#[tokio::test]
async fn shx_011a_a_default_price_without_its_rate_leaves_no_value() {
    let ctx = build_ctx().await;
    let a = asset(&ctx, "AAA").await;
    let b = asset_in(&ctx, "BBB", "USD").await;
    let account = account(&ctx, CostBasisMethod::WeightedAverage).await;
    buy(&ctx, &account, &a, "2024-01-15", 10, 50).await;
    ctx.asset_service
        .record_asset_price_in_micros(&b, day("2024-06-01"), micro(250))
        .await
        .unwrap();

    let parts = ctx
        .exchange
        .record_share_exchange(&account, request(&a, &b, 10, 4))
        .await
        .expect("recorded");

    let received = parts
        .iter()
        .find(|t| t.transaction_type == TransactionType::ShareExchangeReceived)
        .expect("a received side");
    assert_eq!(received.value_received, None);
    assert_eq!(received.total_amount, micro(500));
}

fn correction(quantity_given: i64, quantity_received: i64) -> ShareExchangeCorrection {
    ShareExchangeCorrection {
        date: EntryDate::on_the_day(day("2024-06-01")),
        quantity_given: units(quantity_given),
        quantity_received: units(quantity_received),
        cash_paid: None,
        cash_rate: None,
        value_received: None,
        value_rate: None,
        note: Some("Merger".to_string()),
        spin_off: false,
        spin_off_percentage: None,
    }
}

// SHX-030 — an exchange is corrected as one: each part keeps its identity, a cash part is added
// and taken away, and both holdings follow.
#[tokio::test]
async fn shx_030_an_exchange_is_corrected_as_one() {
    let ctx = build_ctx().await;
    let (account, a, b) = seed(&ctx).await;
    let parts = ctx
        .exchange
        .record_share_exchange(&account, request(&a, &b, 10, 5))
        .await
        .expect("recorded");
    let id = parts[0].share_exchange_id.clone().expect("linked");
    let ids: Vec<String> = parts.iter().map(|t| t.id.clone()).collect();

    let corrected = ctx
        .exchange
        .correct_share_exchange(&id, correction(6, 3))
        .await
        .expect("corrected");
    assert!(
        corrected.iter().all(|t| ids.contains(&t.id)),
        "each part keeps its id"
    );
    let entered: Vec<&String> = parts.iter().map(|t| &t.created_at).collect();
    assert!(
        corrected.iter().all(|t| entered.contains(&&t.created_at)),
        "each part keeps the moment it was entered"
    );
    assert_eq!(holding(&ctx, &account, &a).await.0, units(4));
    assert_eq!(holding(&ctx, &account, &b).await, (units(3), micro(100), 0));

    let with_cash = ctx
        .exchange
        .correct_share_exchange(
            &id,
            ShareExchangeCorrection {
                cash_paid: Some(micro(100)),
                value_received: Some(micro(200)),
                ..correction(6, 3)
            },
        )
        .await
        .expect("cash added");
    assert_eq!(with_cash.len(), 3, "a cash part added");
    let without = ctx
        .exchange
        .correct_share_exchange(&id, correction(6, 3))
        .await
        .expect("cash taken away");
    assert_eq!(without.len(), 2, "the cash part removed");
    let view = ctx.exchange.get_share_exchange(&id).await.expect("read");
    assert_eq!(view.cash_paid, None);
}

// SHX-030 — a correction that would leave a later sale of the asset received above what is
// held is refused, the exchange left as it was.
#[tokio::test]
async fn shx_030_a_correction_leaving_a_later_sale_short_is_refused() {
    let ctx = build_ctx().await;
    let (account, a, b) = seed(&ctx).await;
    let parts = ctx
        .exchange
        .record_share_exchange(&account, request(&a, &b, 10, 5))
        .await
        .expect("recorded");
    let id = parts[0].share_exchange_id.clone().expect("linked");
    ctx.trade
        .sell_holding(
            &account,
            TradeFigures {
                asset_id: b.clone(),
                date: EntryDate::on_the_day(day("2024-07-01")),
                quantity: units(5),
                unit_price: micro(120),
                exchange_rate: Some(micro(1)),
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .expect("sold");

    let refused = ctx
        .exchange
        .correct_share_exchange(&id, correction(10, 3))
        .await;
    assert!(
        matches!(
            refused,
            Err(ShareExchangeError::Account(AccountError::CascadingOversell))
        ),
        "{refused:?}"
    );
    let view = ctx.exchange.get_share_exchange(&id).await.expect("read");
    assert_eq!(view.quantity_received, units(5));
}

// SHX-030 / SHX-011A — a date moved with no value given reads the price of the new date.
#[tokio::test]
async fn shx_030_a_date_moved_reads_the_price_of_the_new_date() {
    let ctx = build_ctx().await;
    let (account, a, b) = seed(&ctx).await;
    ctx.asset_service
        .record_asset_price_in_micros(&b, day("2024-06-01"), micro(200))
        .await
        .unwrap();
    ctx.asset_service
        .record_asset_price_in_micros(&b, day("2024-06-03"), micro(400))
        .await
        .unwrap();
    let parts = ctx
        .exchange
        .record_share_exchange(
            &account,
            ShareExchangeRequest {
                cash_paid: Some(micro(100)),
                ..request(&a, &b, 10, 4)
            },
        )
        .await
        .expect("recorded");
    let id = parts[0].share_exchange_id.clone().expect("linked");

    ctx.exchange
        .correct_share_exchange(
            &id,
            ShareExchangeCorrection {
                date: EntryDate::on_the_day(day("2024-06-03")),
                cash_paid: Some(micro(100)),
                ..correction(10, 4)
            },
        )
        .await
        .expect("corrected");

    let view = ctx.exchange.get_share_exchange(&id).await.expect("read");
    assert_eq!(view.value_received, Some(micro(400)));
    // value 1 600; share = floor(500 × 100 ÷ 1 700) = 29.411764.
    assert_eq!(view.cash_realized, Some(70_588_236));
}

// SHX-029 / SHX-030 — a correction publishes `TransactionUpdated` once; an unknown exchange is
// refused, and so is a correction taking away a cash part a later withdrawal spent.
#[tokio::test]
async fn shx_030_what_a_correction_refuses_and_announces() {
    let ctx = build_ctx().await;
    let (account, a, b) = seed(&ctx).await;
    let unknown = ctx
        .exchange
        .correct_share_exchange("no-such-exchange", correction(10, 5))
        .await;
    assert!(
        matches!(
            unknown,
            Err(ShareExchangeError::Account(
                AccountError::ShareExchangeNotFound
            ))
        ),
        "{unknown:?}"
    );
    let parts = ctx
        .exchange
        .record_share_exchange(
            &account,
            ShareExchangeRequest {
                cash_paid: Some(micro(100)),
                value_received: Some(micro(200)),
                ..request(&a, &b, 10, 4)
            },
        )
        .await
        .expect("recorded");
    let id = parts[0].share_exchange_id.clone().expect("linked");
    let mut rx = ctx.bus.subscribe();
    ctx.exchange
        .correct_share_exchange(
            &id,
            ShareExchangeCorrection {
                cash_paid: Some(micro(100)),
                value_received: Some(micro(250)),
                ..correction(10, 4)
            },
        )
        .await
        .expect("corrected");
    let updated = rx
        .drain()
        .into_iter()
        .filter(|e| *e == Event::TransactionUpdated)
        .count();
    assert_eq!(updated, 1);

    let balance = holding(&ctx, &account, CASH).await.0;
    ctx.cash
        .record_withdrawal(
            &account,
            EntryDate::on_the_day(day("2024-07-01")),
            balance,
            None,
        )
        .await
        .expect("everything withdrawn");
    let short = ctx
        .exchange
        .correct_share_exchange(&id, correction(10, 4))
        .await;
    assert!(
        matches!(
            short,
            Err(ShareExchangeError::Account(
                AccountError::InsufficientCash { .. }
            ))
        ),
        "{short:?}"
    );
}

// SHX-052 — an exchange not recorded reads as one as recording it would make it, the price
// recorded on the date taken as its value, with nothing written.
#[tokio::test]
async fn shx_052_an_exchange_previews_as_one_with_nothing_written() {
    let ctx = build_ctx().await;
    let (account, a, b) = seed(&ctx).await;
    ctx.asset_service
        .record_asset_price_in_micros(&b, day("2024-06-01"), micro(200))
        .await
        .unwrap();
    let with_cash = ShareExchangeRequest {
        cash_paid: Some(micro(100)),
        ..request(&a, &b, 10, 4)
    };
    let cash_before = holding(&ctx, &account, CASH).await.0;
    let mut rx = ctx.bus.subscribe();

    let view = ctx
        .exchange
        .preview_share_exchange_view(&account, with_cash)
        .await
        .expect("previewed");

    assert_eq!(view.account_id, account);
    assert_eq!(view.asset_given_id, a);
    assert_eq!(view.asset_received_id, b);
    assert_eq!(view.date, day("2024-06-01"));
    assert_eq!(view.note.as_deref(), Some("Merger"));
    assert_eq!(view.quantity_given, units(10));
    assert_eq!(view.quantity_received, units(4));
    assert_eq!(view.cost_given, micro(500));
    assert_eq!(
        view.value_received,
        Some(micro(200)),
        "the price of the date"
    );
    assert_eq!(view.value_rate, 1_000_000, "one within a currency");
    assert_eq!(view.cash_paid, Some(micro(100)));
    assert_eq!(view.cash_rate, Some(1_000_000));
    assert_eq!(view.cash_credited, Some(micro(100)));
    // value 4 × 200 = 800; share = floor(500 × 100 ÷ 900) = 55.555555; realized 44.444445.
    assert_eq!(view.cash_share, Some(55_555_555));
    assert_eq!(view.cash_realized, Some(44_444_445));
    assert_eq!(view.cost_received, 444_444_445);
    assert_eq!(
        holding(&ctx, &account, &a).await.0,
        units(10),
        "nothing written"
    );
    assert_eq!(holding(&ctx, &account, &b).await.0, 0);
    assert_eq!(holding(&ctx, &account, CASH).await.0, cash_before);
    assert!(
        !rx.drain().contains(&Event::TransactionUpdated),
        "nothing published"
    );
}

// SHX-052 — a preview is refused as the recording would be, with the same errors (SHX-010,
// SHX-012).
#[tokio::test]
async fn shx_052_a_preview_is_refused_as_the_recording() {
    let ctx = build_ctx().await;
    let (account, a, b) = seed(&ctx).await;

    let refused = ctx
        .exchange
        .preview_share_exchange_view(&account, request(&a, &a, 10, 4))
        .await;

    assert!(
        matches!(
            refused,
            Err(ShareExchangeError::Account(
                AccountError::ShareExchangeSameAsset
            ))
        ),
        "{refused:?}"
    );
    let over = ctx
        .exchange
        .preview_share_exchange_view(&account, request(&a, &b, 11, 4))
        .await;
    assert!(
        matches!(
            over,
            Err(ShareExchangeError::Account(AccountError::Oversell { .. }))
        ),
        "{over:?}"
    );
}

/// A spin-off of `a` bringing `received` of `b`, with `percentage` (in percent) of its cost.
fn spin_off(a: &str, b: &str, received: i64, percentage: Option<i64>) -> ShareExchangeRequest {
    ShareExchangeRequest {
        spin_off: true,
        spin_off_percentage: percentage.map(|p| p * 1_000_000),
        quantity_given: 0,
        ..request(a, b, 1, received)
    }
}

// SHX-010B / SHX-020A / SHX-022A — a spin-off keeps every share of the original, moves the
// percentage of its cost to the shares received, and realizes nothing.
#[tokio::test]
async fn shx_020a_a_spin_off_moves_the_percentage_of_the_cost() {
    let ctx = build_ctx().await;
    let (account, a, b) = seed(&ctx).await;
    let cash_before = holding(&ctx, &account, CASH).await.0;

    let parts = ctx
        .exchange
        .record_share_exchange(&account, spin_off(&a, &b, 4, Some(25)))
        .await
        .expect("recorded");

    assert_eq!(parts.len(), 2);
    assert_eq!(
        holding(&ctx, &account, &a).await,
        (units(10), micro(375) / 10, 0),
        "10 kept, at 375 of the 500"
    );
    assert_eq!(
        holding(&ctx, &account, &b).await,
        (units(4), micro(125) / 4, 0)
    );
    assert_eq!(holding(&ctx, &account, CASH).await.0, cash_before);
}

// SHX-010B — without a percentage the shares received cost nothing (owner, 2026-10-18).
#[tokio::test]
async fn shx_010b_without_a_percentage_the_shares_received_cost_nothing() {
    let ctx = build_ctx().await;
    let (account, a, b) = seed(&ctx).await;

    ctx.exchange
        .record_share_exchange(&account, spin_off(&a, &b, 4, None))
        .await
        .expect("recorded");

    assert_eq!(holding(&ctx, &account, &a).await, (units(10), micro(50), 0));
    assert_eq!(holding(&ctx, &account, &b).await, (units(4), 0, 0));
}

// SHX-010B — a percentage not above 0, above 100 or with five decimals, and a cash part, are
// refused, nothing written.
#[tokio::test]
async fn shx_010b_a_spin_off_out_of_its_bounds_is_refused() {
    let ctx = build_ctx().await;
    let (account, a, b) = seed(&ctx).await;
    for percentage in [0, 100_000_001, 12_345_678] {
        let refused = ctx
            .exchange
            .record_share_exchange(
                &account,
                ShareExchangeRequest {
                    spin_off_percentage: Some(percentage),
                    ..spin_off(&a, &b, 4, None)
                },
            )
            .await;
        assert!(
            matches!(
                refused,
                Err(ShareExchangeError::Account(
                    AccountError::SpinOffPercentageOutOfRange
                ))
            ),
            "{percentage}: {refused:?}"
        );
    }
    let with_cash = ctx
        .exchange
        .record_share_exchange(
            &account,
            ShareExchangeRequest {
                cash_paid: Some(micro(10)),
                value_received: Some(micro(20)),
                ..spin_off(&a, &b, 4, Some(10))
            },
        )
        .await;
    assert!(
        matches!(
            with_cash,
            Err(ShareExchangeError::Account(AccountError::SpinOffWithCash))
        ),
        "{with_cash:?}"
    );
    assert_eq!(holding(&ctx, &account, &b).await.0, 0, "nothing written");
}

// SHX-012A — the original is held on a spin-off's date, and a later sale that would leave it
// not held there is refused.
#[tokio::test]
async fn shx_012a_the_original_stays_held_on_a_spin_offs_date() {
    let ctx = build_ctx().await;
    let (account, a, b) = seed(&ctx).await;
    let before = ctx
        .exchange
        .record_share_exchange(
            &account,
            ShareExchangeRequest {
                date: EntryDate::on_the_day(day("2024-01-10")),
                ..spin_off(&a, &b, 4, Some(25))
            },
        )
        .await;
    assert!(
        matches!(
            before,
            Err(ShareExchangeError::Account(AccountError::ClosedPosition))
        ),
        "{before:?}"
    );

    ctx.exchange
        .record_share_exchange(&account, spin_off(&a, &b, 4, Some(25)))
        .await
        .expect("recorded");
    let backdated = ctx
        .trade
        .sell_holding(
            &account,
            TradeFigures {
                asset_id: a.clone(),
                date: EntryDate::on_the_day(day("2024-03-01")),
                quantity: units(10),
                unit_price: micro(60),
                exchange_rate: Some(micro(1)),
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await;
    assert!(
        matches!(backdated, Err(AccountError::CascadingOversell)),
        "{backdated:?}"
    );
}

// SHX-020A / SHX-023A — under FIFO each lot gives its percentage and keeps its units; the
// shares received get one lot for each, with its date, in proportion to the units held.
#[tokio::test]
async fn shx_023a_under_fifo_the_shares_received_get_a_lot_for_each_lot() {
    let ctx = build_ctx().await;
    let a = asset(&ctx, "AAA").await;
    let b = asset(&ctx, "BBB").await;
    let account = account(&ctx, CostBasisMethod::Fifo).await;
    buy(&ctx, &account, &a, "2024-01-10", 2, 100).await;
    buy(&ctx, &account, &a, "2024-02-10", 3, 200).await;

    ctx.exchange
        .record_share_exchange(&account, spin_off(&a, &b, 10, Some(50)))
        .await
        .expect("recorded");

    let lots_of = |asset: String| {
        let ctx = &ctx;
        let account = account.clone();
        async move {
            ctx.account_service
                .holding_lots(&account, &asset)
                .await
                .expect("lots")
                .lots
                .into_iter()
                .map(|lot| (lot.acquired_on.to_string(), lot.quantity, lot.cost))
                .collect::<Vec<_>>()
        }
    };
    assert_eq!(
        lots_of(a.clone()).await,
        vec![
            ("2024-01-10".to_string(), "2".to_string(), micro(100)),
            ("2024-02-10".to_string(), "3".to_string(), micro(300)),
        ],
        "every unit kept, half of each lot's cost given"
    );
    assert_eq!(
        lots_of(b.clone()).await,
        vec![
            ("2024-01-10".to_string(), "4".to_string(), micro(100)),
            ("2024-02-10".to_string(), "6".to_string(), micro(300)),
        ]
    );
}

// SHX-030A / SHX-030B / SHX-040A / SHX-052A — a spin-off is read with its percentage,
// corrected as one, never into an exchange that gives up shares, and cancelled as one.
#[tokio::test]
async fn shx_030a_a_spin_off_is_corrected_read_and_cancelled_as_one() {
    let ctx = build_ctx().await;
    let (account, a, b) = seed(&ctx).await;
    let parts = ctx
        .exchange
        .record_share_exchange(&account, spin_off(&a, &b, 4, Some(25)))
        .await
        .expect("recorded");
    let id = parts[0].share_exchange_id.clone().expect("linked");

    let view = ctx.exchange.get_share_exchange(&id).await.expect("read");
    assert_eq!(view.quantity_given, 0);
    assert_eq!(view.spin_off_percentage, Some(25_000_000));

    let spin_off_correction = |percentage: Option<i64>| ShareExchangeCorrection {
        spin_off: true,
        spin_off_percentage: percentage,
        quantity_given: 0,
        ..correction(1, 4)
    };
    ctx.exchange
        .correct_share_exchange(&id, spin_off_correction(Some(40_000_000)))
        .await
        .expect("corrected");
    assert_eq!(holding(&ctx, &account, &b).await.1, micro(200) / 4);

    let into_exchange = ctx
        .exchange
        .correct_share_exchange(&id, correction(10, 4))
        .await;
    assert!(
        matches!(
            into_exchange,
            Err(ShareExchangeError::Account(
                AccountError::ShareExchangeKindChanged
            ))
        ),
        "{into_exchange:?}"
    );

    ctx.account_service
        .cancel_share_exchange(&id)
        .await
        .expect("cancelled");
    assert_eq!(holding(&ctx, &account, &a).await, (units(10), micro(50), 0));
    assert_eq!(holding(&ctx, &account, &b).await.0, 0);
}

// SHX-010B — a quantity given to a spin-off, and a percentage given to an exchange that gives
// up shares, are each refused: the core never drops what it was sent.
#[tokio::test]
async fn shx_010b_inconsistent_figures_are_refused() {
    let ctx = build_ctx().await;
    let (account, a, b) = seed(&ctx).await;
    let with_quantity = ctx
        .exchange
        .record_share_exchange(
            &account,
            ShareExchangeRequest {
                quantity_given: units(5),
                ..spin_off(&a, &b, 4, Some(25))
            },
        )
        .await;
    assert!(
        matches!(
            with_quantity,
            Err(ShareExchangeError::Account(
                AccountError::SpinOffWithQuantityGiven
            ))
        ),
        "{with_quantity:?}"
    );
    let with_percentage = ctx
        .exchange
        .record_share_exchange(
            &account,
            ShareExchangeRequest {
                spin_off_percentage: Some(25_000_000),
                ..request(&a, &b, 10, 4)
            },
        )
        .await;
    assert!(
        matches!(
            with_percentage,
            Err(ShareExchangeError::Account(
                AccountError::SpinOffPercentageWithoutSpinOff
            ))
        ),
        "{with_percentage:?}"
    );
}

// SHX-030B — an exchange is not corrected into a spin-off, and a spin-off takes no cash part
// on correction; SHX-030A — removing the percentage leaves the shares received at no cost.
#[tokio::test]
async fn shx_030b_a_correction_keeps_the_kind_and_the_percentage_can_go() {
    let ctx = build_ctx().await;
    let (account, a, b) = seed(&ctx).await;
    let exchange = ctx
        .exchange
        .record_share_exchange(&account, request(&a, &b, 5, 2))
        .await
        .expect("an exchange");
    let exchange_id = exchange[0].share_exchange_id.clone().expect("linked");
    let into_spin_off = ctx
        .exchange
        .correct_share_exchange(
            &exchange_id,
            ShareExchangeCorrection {
                spin_off: true,
                quantity_given: 0,
                ..correction(5, 2)
            },
        )
        .await;
    assert!(
        matches!(
            into_spin_off,
            Err(ShareExchangeError::Account(
                AccountError::ShareExchangeKindChanged
            ))
        ),
        "{into_spin_off:?}"
    );

    let c = asset(&ctx, "CCC").await;
    let spun = ctx
        .exchange
        .record_share_exchange(&account, spin_off(&a, &c, 3, Some(20)))
        .await
        .expect("a spin-off");
    let spin_id = spun[0].share_exchange_id.clone().expect("linked");
    let with_cash = ctx
        .exchange
        .correct_share_exchange(
            &spin_id,
            ShareExchangeCorrection {
                spin_off: true,
                quantity_given: 0,
                cash_paid: Some(micro(5)),
                value_received: Some(micro(10)),
                ..correction(1, 3)
            },
        )
        .await;
    assert!(
        matches!(
            with_cash,
            Err(ShareExchangeError::Account(AccountError::SpinOffWithCash))
        ),
        "{with_cash:?}"
    );
    ctx.exchange
        .correct_share_exchange(
            &spin_id,
            ShareExchangeCorrection {
                spin_off: true,
                quantity_given: 0,
                spin_off_percentage: None,
                ..correction(1, 3)
            },
        )
        .await
        .expect("percentage removed");
    assert_eq!(holding(&ctx, &account, &c).await, (units(3), 0, 0));
}

// SHX-029A / SHX-025 — a purchase of the original backdated before a spin-off re-costs it:
// the shares received keep the percentage of the new cost.
#[tokio::test]
async fn shx_029a_a_spin_off_follows_the_original() {
    let ctx = build_ctx().await;
    let (account, a, b) = seed(&ctx).await;
    ctx.exchange
        .record_share_exchange(&account, spin_off(&a, &b, 4, Some(50)))
        .await
        .expect("recorded");
    assert_eq!(holding(&ctx, &account, &b).await.1, micro(250) / 4);

    buy(&ctx, &account, &a, "2024-02-01", 10, 70).await;

    // (500 + 700) × 50 % = 600 for 4.
    assert_eq!(holding(&ctx, &account, &b).await.1, micro(600) / 4);
}

// SHX-052A — a spin-off previews as one, its percentage carried and nothing written, and is
// refused as its recording would be.
#[tokio::test]
async fn shx_052a_a_spin_off_previews_as_one() {
    let ctx = build_ctx().await;
    let (account, a, b) = seed(&ctx).await;
    let view = ctx
        .exchange
        .preview_share_exchange_view(&account, spin_off(&a, &b, 4, Some(25)))
        .await
        .expect("previewed");
    assert!(view.spin_off);
    assert_eq!(view.quantity_given, 0);
    assert_eq!(view.spin_off_percentage, Some(25_000_000));
    assert_eq!(view.cost_received, micro(125));
    assert_eq!(holding(&ctx, &account, &b).await.0, 0, "nothing written");

    let before_held = ctx
        .exchange
        .preview_share_exchange_view(
            &account,
            ShareExchangeRequest {
                date: EntryDate::on_the_day(day("2024-01-10")),
                ..spin_off(&a, &b, 4, Some(25))
            },
        )
        .await;
    assert!(
        matches!(
            before_held,
            Err(ShareExchangeError::Account(AccountError::ClosedPosition))
        ),
        "{before_held:?}"
    );
}

// FRA-024 / FRA-024A / FRA-025 — an exchange with its Fraction: previewed, then recorded in
// one group; the shares received are those delivered and the fraction, sold at their cost.
#[tokio::test]
async fn fra_024_an_exchange_is_recorded_with_its_fraction() {
    let ctx = build_ctx().await;
    let (account, a, b) = seed(&ctx).await;
    let with_fraction = || {
        let mut merger = request(&a, &b, 10, 0);
        merger.quantity_received = units(9) / 2;
        merger.fraction = Some(FractionPart {
            quantity: units(1) / 2,
            cash: micro(40),
            date: None,
        });
        merger
    };

    // FRA-024C — a fraction of one share or more refuses the exchange too.
    let mut whole = with_fraction();
    if let Some(fraction) = whole.fraction.as_mut() {
        fraction.quantity = units(1);
    }
    let refused = ctx.exchange.record_share_exchange(&account, whole).await;
    assert!(
        matches!(
            refused,
            Err(ShareExchangeError::Account(
                AccountError::FractionNotBelowOneShare
            ))
        ),
        "{refused:?}"
    );
    assert_eq!(
        holding(&ctx, &account, &a).await.0,
        units(10),
        "nothing written"
    );

    let view = ctx
        .exchange
        .preview_share_exchange_view(&account, with_fraction())
        .await
        .expect("previewed");
    assert_eq!(
        view.quantity_received,
        units(5),
        "delivered and the fraction"
    );
    let fraction = view.fraction.expect("the fraction");
    assert_eq!(
        (fraction.cost, fraction.realized_pnl),
        (micro(50), -micro(10))
    );
    assert_eq!(fraction.held_after, "4.5");
    assert_eq!(fraction.brought_in.as_deref(), Some("5"));

    let mut rx = ctx.bus.subscribe();
    let lines = ctx
        .exchange
        .record_share_exchange(&account, with_fraction())
        .await
        .expect("recorded");
    assert_eq!(lines.len(), 3, "given, received, Fraction");
    let updated = rx
        .drain()
        .into_iter()
        .filter(|e| *e == Event::TransactionUpdated)
        .count();
    assert_eq!(updated, 1, "FRA-023 — announced once");
    assert!(lines.iter().all(|line| line.operation_group_id.is_some()
        && line.operation_group_id == lines[0].operation_group_id));
    assert_eq!(lines[2].transaction_type, TransactionType::Fraction);
    assert_eq!(
        holding(&ctx, &account, &b).await,
        (units(9) / 2, micro(100), -micro(10))
    );

    // FRA-031 — corrected, with a cash part added, every part keeps the group.
    let corrected = ctx
        .exchange
        .correct_share_exchange(
            lines[0].share_exchange_id.as_deref().expect("an exchange"),
            ShareExchangeCorrection {
                date: EntryDate::on_the_day(day("2024-06-01")),
                quantity_given: units(10),
                quantity_received: units(5),
                cash_paid: Some(micro(20)),
                cash_rate: None,
                value_received: Some(micro(100)),
                value_rate: None,
                note: None,
                spin_off: false,
                spin_off_percentage: None,
            },
        )
        .await
        .expect("corrected");
    assert_eq!(corrected.len(), 3, "given, received, cash");
    assert!(corrected
        .iter()
        .all(|part| part.operation_group_id == lines[0].operation_group_id));
}

// FRA-024A / FRA-024B — an exchange with its Fraction: none delivered, the fraction alone, is
// recorded; a Fraction paid before the exchange refuses it, nothing written.
#[tokio::test]
async fn fra_024b_an_exchange_s_fraction_on_its_bounds() {
    let ctx = build_ctx().await;
    let (account, a, b) = seed(&ctx).await;
    let mut before = request(&a, &b, 10, 0);
    before.quantity_received = units(1);
    before.fraction = Some(FractionPart {
        quantity: units(1) / 2,
        cash: micro(40),
        date: Some(EntryDate::on_the_day(day("2024-05-31"))),
    });
    let refused = ctx.exchange.record_share_exchange(&account, before).await;
    assert!(
        matches!(
            refused,
            Err(ShareExchangeError::Account(
                AccountError::FractionBeforeItsOperation
            ))
        ),
        "{refused:?}"
    );
    assert_eq!(
        holding(&ctx, &account, &a).await.0,
        units(10),
        "nothing written"
    );

    let mut only_cash = request(&a, &b, 10, 0);
    only_cash.fraction = Some(FractionPart {
        quantity: units(1) / 2,
        cash: micro(40),
        date: None,
    });
    let lines = ctx
        .exchange
        .record_share_exchange(&account, only_cash)
        .await
        .expect("recorded");
    assert_eq!(
        lines[1].quantity,
        units(1) / 2,
        "received: the fraction alone"
    );
    assert_eq!(holding(&ctx, &account, &b).await.0, 0, "sold at once");
}

// FRA-013A / FRA-013B — a Fraction recorded after a share exchange names it through its
// received side: every part of the exchange, the cash part included, and the Fraction take
// one new group. The given side is no operation a Fraction names.
#[tokio::test]
async fn fra_013b_a_fraction_gives_every_part_of_its_exchange_one_group() {
    let ctx = build_ctx().await;
    let (account, a, b) = seed(&ctx).await;
    let mut merger = request(&a, &b, 10, 5);
    merger.cash_paid = Some(micro(100));
    merger.value_received = Some(micro(800));
    let parts = ctx
        .exchange
        .record_share_exchange(&account, merger)
        .await
        .expect("recorded");
    assert_eq!(parts.len(), 3, "given, received, cash");
    assert!(parts.iter().all(|part| part.operation_group_id.is_none()));
    let id_of = |kind: TransactionType| {
        parts
            .iter()
            .find(|part| part.transaction_type == kind)
            .expect("the part")
            .id
            .clone()
    };
    let naming = |operation: String| FractionEntry {
        asset_id: b.clone(),
        date: EntryDate::on_the_day(day("2024-06-18")),
        quantity: units(1) / 2,
        cash: micro(40),
        operation_group_id: None,
        operation_id: Some(operation),
        note: None,
    };

    // FRA-013A — the list offers the received side for its asset, never the given side.
    let offered: Vec<String> = ctx
        .fractions
        .fraction_operations(&account, &b)
        .await
        .expect("listed")
        .into_iter()
        .map(|line| line.id)
        .collect();
    assert_eq!(offered, vec![id_of(TransactionType::ShareExchangeReceived)]);
    let of_the_given = ctx
        .fractions
        .fraction_operations(&account, &a)
        .await
        .expect("listed");
    assert!(of_the_given.is_empty(), "{of_the_given:?}");

    let given = ctx
        .fractions
        .record_fraction(&account, naming(id_of(TransactionType::ShareExchangeGiven)))
        .await;
    assert!(
        matches!(given, Err(AccountError::FractionOperationOfAnotherType)),
        "{given:?}"
    );

    let sold = ctx
        .fractions
        .record_fraction(
            &account,
            naming(id_of(TransactionType::ShareExchangeReceived)),
        )
        .await
        .expect("recorded");

    let group = sold.operation_group_id.expect("a group");
    let grouped = ctx
        .account_service
        .get_all_transactions_for_account(&account)
        .await
        .expect("lines")
        .into_iter()
        .filter(|line| line.operation_group_id.as_ref() == Some(&group))
        .count();
    assert_eq!(grouped, 4, "the three parts and the Fraction");
}
