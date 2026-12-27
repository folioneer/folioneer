//! Integration tests for the transfer (TRF spec): a holding moved from one account to
//! another at its cost, its fee in kind, its rate, and its correction and removal as one.
//!
//! Exercises the full stack through the public `folioneer_lib` API:
//! `TransferUseCase` → `AccountService` / `AssetService` / `CurrencyService` → real
//! in-memory SQLite. No mocks — per test-rules.md Tier 3 constraint.

#[path = "common/day.rs"]
mod day;

use day::day;
use folioneer_lib::context::account::EntryDate;
use folioneer_lib::context::account::{
    AccountError, AccountService, AmountPaid, Holding, PaidIn, PaymentTerms,
    SqliteAccountRepository, SqliteHoldingRepository, SqliteTransactionRepository, Transaction,
    TransactionType, WriteOffReason,
};
use folioneer_lib::context::asset::{
    AssetClass, AssetService, CreateAssetDTO, SqliteAssetCategoryRepository,
    SqliteAssetPriceRepository, SqliteAssetRepository, SYSTEM_CATEGORY_ID,
};
use folioneer_lib::context::currency::{
    CurrencyService, SqliteCurrencyPairRepository, SqliteCurrencyRateRepository,
};
use folioneer_lib::core::{Event, SideEffectEventBus};
use folioneer_lib::shared::infrastructure::uow::SqliteTransactionManager;
use folioneer_lib::use_cases::performance::global_performance::GlobalPerformanceUseCase;
use folioneer_lib::use_cases::portfolio::account_deletion::AccountDeletionUseCase;
use folioneer_lib::use_cases::transaction::cash::CashUseCase;
use folioneer_lib::use_cases::transaction::correction::CorrectionFields;
use folioneer_lib::use_cases::transaction::correction::CorrectionUseCase;
use folioneer_lib::use_cases::transaction::income::IncomeUseCase;
use folioneer_lib::use_cases::transaction::trade::TradeFigures;
use folioneer_lib::use_cases::transaction::trade::TradeUseCase;
use folioneer_lib::use_cases::transaction::transfer::{
    CashTransferEntry, TransferError, TransferFigures, TransferTask, TransferUseCase,
};
use std::sync::Arc;

fn micro(v: i64) -> i64 {
    v * 1_000_000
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
    transfer: TransferUseCase,
    deletion: AccountDeletionUseCase,
    recording: CorrectionUseCase,
    trade: TradeUseCase,
    income: IncomeUseCase,
    cash: CashUseCase,
    account_service: Arc<AccountService>,
    asset_service: Arc<AssetService>,
    currency_service: Arc<CurrencyService>,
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
    let services = folioneer_lib::shared::infrastructure::container::AppContainer::build(
        pool.clone(),
        None,
        None,
        None,
    );
    Ctx {
        transfer: TransferUseCase::new(
            account_service.clone(),
            asset_service.clone(),
            currency_service.clone(),
        ),
        trade: TradeUseCase::new(account_service.clone(), asset_service.clone()),
        recording: CorrectionUseCase::new(account_service.clone(), asset_service.clone()),
        income: IncomeUseCase::new(account_service.clone(), asset_service.clone()),
        cash: CashUseCase::new(account_service.clone(), asset_service.clone()),
        deletion: AccountDeletionUseCase::new(
            account_service.clone(),
            Arc::new(SqliteTransactionManager::new(pool.clone())),
            services.fee_schedules,
            services.holding_notes,
        ),
        account_service,
        asset_service,
        currency_service,
        bus,
    }
}

fn asset_dto(class: AssetClass) -> CreateAssetDTO {
    CreateAssetDTO {
        kind: None,
        name: "Bitcoin".to_string(),
        reference: "BTC".to_string(),
        isin: None,
        class,
        currency: "EUR".to_string(),
        risk_level: 5,
        category_id: SYSTEM_CATEGORY_ID.to_string(),
        exchange: None,
        interest_bearing: false,
    }
}

async fn account(ctx: &Ctx, name: &str, currency: &str) -> String {
    let account = ctx
        .account_service
        .create(name.to_string(), String::new(), currency.to_string(), false)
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
    account.id
}

/// Two accounts of `to_currency` and EUR; the EUR one holds 10 units bought at 50 on
/// 2024-01-15 (cost 500). Returns (sending, receiving, asset).
async fn seed(ctx: &Ctx, to_currency: &str) -> (String, String, String) {
    let asset = ctx
        .asset_service
        .create_asset(asset_dto(AssetClass::DigitalAsset))
        .await
        .unwrap();
    let from = account(ctx, "Exchange", "EUR").await;
    let to = account(ctx, "Wallet", to_currency).await;
    ctx.trade
        .buy_holding(
            &from,
            TradeFigures {
                asset_id: asset.id.clone(),
                date: EntryDate::on_the_day(day("2024-01-15")),
                quantity: folioneer_lib::shared::domain::quantity::from_surface(micro(10)),
                unit_price: micro(50),
                exchange_rate: Some(micro(1)),
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .unwrap();
    (from, to, asset.id)
}

fn figures(sent: i64, received: i64, rate: Option<i64>) -> TransferFigures {
    TransferFigures {
        date: EntryDate::on_the_day(day("2024-03-01")),
        quantity_sent: folioneer_lib::shared::domain::quantity::from_surface(sent),
        quantity_received: folioneer_lib::shared::domain::quantity::from_surface(received),
        exchange_rate: rate,
        note: Some("to cold storage".to_string()),
    }
}

async fn holding(ctx: &Ctx, account_id: &str, asset_id: &str) -> Option<Holding> {
    ctx.account_service
        .get_holdings_for_account(account_id)
        .await
        .unwrap()
        .into_iter()
        .find(|h| h.asset_id == asset_id)
}

/// The account's cash: the quantity of its Cash Asset line.
async fn cash(ctx: &Ctx, account_id: &str) -> i64 {
    let mut total = 0;
    for h in ctx
        .account_service
        .get_holdings_for_account(account_id)
        .await
        .unwrap()
    {
        let asset = ctx
            .asset_service
            .get_asset_by_id(&h.asset_id)
            .await
            .unwrap();
        if asset.is_some_and(|a| a.class == AssetClass::Cash) {
            total += h.quantity;
        }
    }
    total
}

fn part(parts: &[Transaction], kind: TransactionType) -> &Transaction {
    parts
        .iter()
        .find(|t| t.transaction_type == kind)
        .unwrap_or_else(|| panic!("a {kind:?} part"))
}

// TRF-020, TRF-023 — the transfer moves the quantity and its cost, no cash and no realized
// result, on both sides.
#[tokio::test]
async fn trf_020_a_transfer_moves_quantity_and_cost_without_cash() {
    let ctx = build_ctx().await;
    let (from, to, asset) = seed(&ctx, "EUR").await;
    let cash_from = cash(&ctx, &from).await;
    let cash_to = cash(&ctx, &to).await;

    let parts = ctx
        .transfer
        .record_transfer(&from, &to, asset.clone(), figures(micro(4), micro(4), None))
        .await
        .unwrap();

    assert_eq!(parts.len(), 2, "no fee in kind when all is received");
    let out = part(&parts, TransactionType::TransferOut);
    let inn = part(&parts, TransactionType::TransferIn);
    assert_eq!(
        (out.quantity, out.total_amount),
        (
            folioneer_lib::shared::domain::quantity::from_surface(micro(4)),
            micro(200)
        )
    );
    assert_eq!(
        (inn.quantity, inn.total_amount),
        (
            folioneer_lib::shared::domain::quantity::from_surface(micro(4)),
            micro(200)
        )
    );
    assert_eq!(out.transfer_id, inn.transfer_id);
    assert!(out.transfer_id.is_some());
    assert_eq!(out.realized_pnl, None);

    let sending = holding(&ctx, &from, &asset).await.unwrap();
    assert_eq!(
        sending.quantity,
        folioneer_lib::shared::domain::quantity::from_surface(micro(6))
    );
    assert_eq!(
        sending.average_price,
        micro(50),
        "the sending average stays"
    );
    assert_eq!(sending.total_realized_pnl, 0, "TRF-023");
    let receiving = holding(&ctx, &to, &asset).await.unwrap();
    assert_eq!(
        receiving.quantity,
        folioneer_lib::shared::domain::quantity::from_surface(micro(4))
    );
    assert_eq!(receiving.average_price, micro(50));
    assert_eq!(receiving.total_realized_pnl, 0);
    assert_eq!(cash(&ctx, &from).await, cash_from, "no cash leaves");
    assert_eq!(cash(&ctx, &to).await, cash_to, "no cash arrives");
}

// TRF-024 — a transfer of everything held closes the sending position.
#[tokio::test]
async fn trf_024_a_transfer_of_everything_closes_the_sending_position() {
    let ctx = build_ctx().await;
    let (from, to, asset) = seed(&ctx, "EUR").await;
    ctx.transfer
        .record_transfer(
            &from,
            &to,
            asset.clone(),
            figures(micro(10), micro(10), None),
        )
        .await
        .unwrap();
    let sending = holding(&ctx, &from, &asset).await.unwrap();
    assert_eq!(sending.quantity, 0);
    assert_eq!(sending.last_sold_date, Some(day("2024-03-01")));
    assert_eq!(
        holding(&ctx, &to, &asset).await.unwrap().quantity,
        folioneer_lib::shared::domain::quantity::from_surface(micro(10))
    );
}

// ACD-043 — a transfer that leaves units gives the sending position no closing date.
#[tokio::test]
async fn acd_043_a_transfer_that_leaves_units_gives_no_closing_date() {
    let ctx = build_ctx().await;
    let (from, to, asset) = seed(&ctx, "EUR").await;
    ctx.transfer
        .record_transfer(&from, &to, asset.clone(), figures(micro(4), micro(4), None))
        .await
        .unwrap();
    let sending = holding(&ctx, &from, &asset).await.unwrap();
    assert_eq!(
        sending.quantity,
        folioneer_lib::shared::domain::quantity::from_surface(micro(6))
    );
    assert_eq!(sending.last_sold_date, None);
}

// TRF-021 — less received than sent: the difference leaves as a NetworkFee write-off of
// the transfer, at its cost, counted as a write-off.
#[tokio::test]
async fn trf_021_a_quantity_received_below_the_quantity_sent_is_a_fee_in_kind() {
    let ctx = build_ctx().await;
    let (from, to, asset) = seed(&ctx, "EUR").await;
    let parts = ctx
        .transfer
        .record_transfer(
            &from,
            &to,
            asset.clone(),
            figures(micro(4), 3_900_000, None),
        )
        .await
        .unwrap();

    let fee = part(&parts, TransactionType::WriteOff);
    let out = part(&parts, TransactionType::TransferOut);
    assert_eq!(
        fee.quantity,
        folioneer_lib::shared::domain::quantity::from_surface(100_000)
    );
    assert_eq!(fee.write_off_reason, Some(WriteOffReason::NetworkFee));
    assert_eq!(fee.transfer_id, out.transfer_id);
    assert_eq!(
        fee.realized_pnl,
        Some(-micro(5)),
        "the fee leaves at its cost"
    );
    assert_eq!(
        out.quantity,
        folioneer_lib::shared::domain::quantity::from_surface(3_900_000)
    );
    assert_eq!(out.total_amount, micro(195));

    let sending = holding(&ctx, &from, &asset).await.unwrap();
    assert_eq!(
        sending.quantity,
        folioneer_lib::shared::domain::quantity::from_surface(micro(6))
    );
    assert_eq!(
        sending.total_realized_pnl,
        -micro(5),
        "only the fee realizes"
    );
    let receiving = holding(&ctx, &to, &asset).await.unwrap();
    assert_eq!(
        receiving.quantity,
        folioneer_lib::shared::domain::quantity::from_surface(3_900_000)
    );
    assert_eq!(receiving.average_price, micro(50));
}

// TRF-022 — between currencies the cost converts at the stored rate of the date, recorded
// on the transfer in; a rate given wins; no rate stored is refused.
#[tokio::test]
async fn trf_022_between_currencies_the_cost_converts_at_the_dates_rate() {
    let ctx = build_ctx().await;
    let (from, to, asset) = seed(&ctx, "USD").await;

    let refused = ctx
        .transfer
        .record_transfer(&from, &to, asset.clone(), figures(micro(4), micro(4), None))
        .await
        .unwrap_err();
    assert!(matches!(
        refused,
        TransferError::Account(AccountError::TransferRateMissing { ref from_currency, ref to_currency })
            if from_currency == "EUR" && to_currency == "USD"
    ));
    assert!(
        holding(&ctx, &to, &asset).await.is_none(),
        "nothing persists"
    );

    ctx.currency_service
        .record_currency_rate(
            "EUR".to_string(),
            "USD".to_string(),
            day("2024-02-20"),
            1_100_000,
        )
        .await
        .unwrap();
    let parts = ctx
        .transfer
        .record_transfer(&from, &to, asset.clone(), figures(micro(4), micro(4), None))
        .await
        .unwrap();
    let inn = part(&parts, TransactionType::TransferIn);
    assert_eq!(
        inn.exchange_rate, 1_100_000,
        "the rate on or before the date"
    );
    assert_eq!(inn.total_amount, micro(220));
    assert_eq!(inn.unit_price, micro(55));
    assert_eq!(
        part(&parts, TransactionType::TransferOut).total_amount,
        micro(200)
    );
    assert_eq!(
        holding(&ctx, &to, &asset).await.unwrap().average_price,
        micro(55)
    );

    let given = ctx
        .transfer
        .record_transfer(
            &from,
            &to,
            asset.clone(),
            figures(micro(1), micro(1), Some(1_200_000)),
        )
        .await
        .unwrap();
    assert_eq!(
        part(&given, TransactionType::TransferIn).total_amount,
        micro(60)
    );
}

// TRF-022 — between accounts of one currency a rate other than one is refused.
#[tokio::test]
async fn trf_022_one_currency_takes_no_rate() {
    let ctx = build_ctx().await;
    let (from, to, asset) = seed(&ctx, "EUR").await;
    let refused = ctx
        .transfer
        .record_transfer(
            &from,
            &to,
            asset,
            figures(micro(1), micro(1), Some(1_100_000)),
        )
        .await
        .unwrap_err();
    assert!(matches!(
        refused,
        TransferError::Account(AccountError::TransferRateNotOne)
    ));
}

// TRF-010, TRF-011 — what cannot be transferred is refused, each with its error.
#[tokio::test]
async fn trf_010_what_cannot_be_transferred_is_refused() {
    let ctx = build_ctx().await;
    let (from, to, asset) = seed(&ctx, "EUR").await;

    let same = ctx
        .transfer
        .record_transfer(
            &from,
            &from,
            asset.clone(),
            figures(micro(1), micro(1), None),
        )
        .await
        .unwrap_err();
    assert!(matches!(
        same,
        TransferError::Account(AccountError::TransferToSameAccount)
    ));
    let above = ctx
        .transfer
        .record_transfer(&from, &to, asset.clone(), figures(micro(1), micro(2), None))
        .await
        .unwrap_err();
    assert!(matches!(
        above,
        TransferError::Account(AccountError::TransferReceivedAboveSent)
    ));
    let oversold = ctx
        .transfer
        .record_transfer(
            &from,
            &to,
            asset.clone(),
            figures(micro(11), micro(11), None),
        )
        .await
        .unwrap_err();
    assert!(matches!(
        oversold,
        TransferError::Account(AccountError::Oversell { .. })
    ));
    let unknown = ctx
        .transfer
        .record_transfer(
            &from,
            &to,
            "nope".to_string(),
            figures(micro(1), micro(1), None),
        )
        .await
        .unwrap_err();
    assert!(matches!(
        unknown,
        TransferError::UseCase(TransferTask::AssetNotFound)
    ));

    let cash_asset = ctx
        .account_service
        .get_holdings_for_account(&from)
        .await
        .unwrap()
        .into_iter()
        .find(|h| h.asset_id != asset)
        .unwrap()
        .asset_id;
    let cash = ctx
        .transfer
        .record_transfer(&from, &to, cash_asset, figures(micro(1), micro(1), None))
        .await
        .unwrap_err();
    assert!(matches!(
        cash,
        TransferError::UseCase(TransferTask::TransferOfCash)
    ));
    assert!(
        holding(&ctx, &to, &asset).await.is_none(),
        "nothing persists"
    );
}

// TRF-030 — a correction rewrites every part at once, keeping their ids; the fee in kind
// comes and goes with the quantities.
#[tokio::test]
async fn trf_030_a_transfer_is_corrected_together() {
    let ctx = build_ctx().await;
    let (from, to, asset) = seed(&ctx, "EUR").await;
    let parts = ctx
        .transfer
        .record_transfer(&from, &to, asset.clone(), figures(micro(4), micro(4), None))
        .await
        .unwrap();
    let transfer_id = parts[0].transfer_id.clone().unwrap();
    let out_id = part(&parts, TransactionType::TransferOut).id.clone();

    let corrected = ctx
        .transfer
        .correct_transfer(&transfer_id, figures(micro(6), 5_500_000, None))
        .await
        .unwrap();
    assert_eq!(corrected.len(), 3, "the fee in kind is added");
    assert_eq!(part(&corrected, TransactionType::TransferOut).id, out_id);
    assert_eq!(
        holding(&ctx, &from, &asset).await.unwrap().quantity,
        folioneer_lib::shared::domain::quantity::from_surface(micro(4))
    );
    assert_eq!(
        holding(&ctx, &to, &asset).await.unwrap().quantity,
        folioneer_lib::shared::domain::quantity::from_surface(5_500_000)
    );

    let back = ctx
        .transfer
        .correct_transfer(&transfer_id, figures(micro(2), micro(2), None))
        .await
        .unwrap();
    assert_eq!(back.len(), 2, "the fee in kind is removed");
    let fees = ctx
        .account_service
        .get_transactions(&from, &asset)
        .await
        .unwrap();
    assert!(fees
        .iter()
        .all(|t| t.transaction_type != TransactionType::WriteOff));
    assert_eq!(
        holding(&ctx, &from, &asset).await.unwrap().quantity,
        folioneer_lib::shared::domain::quantity::from_surface(micro(8))
    );
    assert_eq!(
        holding(&ctx, &to, &asset).await.unwrap().quantity,
        folioneer_lib::shared::domain::quantity::from_surface(micro(2))
    );

    let unknown = ctx
        .transfer
        .correct_transfer("nope", figures(micro(1), micro(1), None))
        .await
        .unwrap_err();
    assert!(matches!(
        unknown,
        TransferError::Account(AccountError::TransferNotFound)
    ));
}

// TRF-S3 — the transfer of an asset archived since is not corrected until the asset is
// unarchived (TRF-030, TRF-010).
#[tokio::test]
async fn trf_s3_an_archived_assets_transfer_is_corrected_once_it_is_unarchived() {
    let ctx = build_ctx().await;
    let (bank, broker, ardent) = seed(&ctx, "EUR").await;
    let parts = ctx
        .transfer
        .record_transfer(
            &bank,
            &broker,
            ardent.clone(),
            figures(micro(10), micro(10), None),
        )
        .await
        .unwrap();
    let transfer_id = parts[0].transfer_id.clone().unwrap();
    ctx.trade
        .sell_holding(
            &broker,
            TradeFigures {
                asset_id: ardent.clone(),
                date: EntryDate::on_the_day(day("2024-09-02")),
                quantity: folioneer_lib::shared::domain::quantity::from_surface(micro(10)),
                unit_price: micro(60),
                exchange_rate: Some(micro(1)),
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .unwrap();
    ctx.asset_service.archive_asset(&ardent).await.unwrap();
    let in_february = || TransferFigures {
        date: EntryDate::on_the_day(day("2024-02-01")),
        ..figures(micro(10), micro(10), None)
    };

    let refused = ctx
        .transfer
        .correct_transfer(&transfer_id, in_february())
        .await
        .unwrap_err();
    assert!(matches!(
        refused,
        TransferError::UseCase(TransferTask::ArchivedAsset)
    ));
    let kept = ctx.transfer.get_transfer(&transfer_id).await.unwrap();
    assert_eq!(kept.date, day("2024-03-01"), "nothing changes");

    ctx.asset_service.unarchive_asset(&ardent).await.unwrap();
    ctx.transfer
        .correct_transfer(&transfer_id, in_february())
        .await
        .unwrap();
    let corrected = ctx.transfer.get_transfer(&transfer_id).await.unwrap();
    assert_eq!(corrected.date, day("2024-02-01"));
}

// TRF-030, TRF-040 — the receiving account's later sale must stay covered: a correction or
// a removal that would leave it short is refused, the transfer left as it was.
#[tokio::test]
async fn trf_040_a_removal_leaving_the_receiving_account_short_is_refused() {
    let ctx = build_ctx().await;
    let (from, to, asset) = seed(&ctx, "EUR").await;
    let parts = ctx
        .transfer
        .record_transfer(&from, &to, asset.clone(), figures(micro(4), micro(4), None))
        .await
        .unwrap();
    let transfer_id = parts[0].transfer_id.clone().unwrap();
    ctx.trade
        .sell_holding(
            &to,
            TradeFigures {
                asset_id: asset.clone(),
                date: EntryDate::on_the_day(day("2024-04-01")),
                quantity: folioneer_lib::shared::domain::quantity::from_surface(micro(3)),
                unit_price: micro(60),
                exchange_rate: Some(micro(1)),
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .unwrap();

    let shrink = ctx
        .transfer
        .correct_transfer(&transfer_id, figures(micro(2), micro(2), None))
        .await
        .unwrap_err();
    assert!(matches!(
        shrink,
        TransferError::Account(AccountError::CascadingOversell)
    ));
    let removal = ctx
        .account_service
        .cancel_transfer(&transfer_id)
        .await
        .unwrap_err();
    assert!(matches!(removal, AccountError::CascadingOversell));
    assert_eq!(
        holding(&ctx, &from, &asset).await.unwrap().quantity,
        folioneer_lib::shared::domain::quantity::from_surface(micro(6))
    );
    assert_eq!(
        holding(&ctx, &to, &asset).await.unwrap().quantity,
        folioneer_lib::shared::domain::quantity::from_surface(micro(1))
    );
}

// TRF-040, TRX-034 — removing any part removes the whole transfer and restores both
// accounts exactly.
#[tokio::test]
async fn trf_040_a_transfer_is_cancelled_together() {
    let ctx = build_ctx().await;
    let (from, to, asset) = seed(&ctx, "EUR").await;
    let parts = ctx
        .transfer
        .record_transfer(
            &from,
            &to,
            asset.clone(),
            figures(micro(4), 3_900_000, None),
        )
        .await
        .unwrap();
    let inn = part(&parts, TransactionType::TransferIn).id.clone();

    ctx.account_service
        .cancel_transaction(&to, &inn)
        .await
        .unwrap();

    let sending = holding(&ctx, &from, &asset).await.unwrap();
    assert_eq!(
        sending.quantity,
        folioneer_lib::shared::domain::quantity::from_surface(micro(10))
    );
    assert_eq!(
        sending.total_realized_pnl, 0,
        "the fee in kind went with it"
    );
    assert_eq!(
        ctx.account_service
            .get_transactions(&from, &asset)
            .await
            .unwrap()
            .len(),
        1,
        "only the purchase is left"
    );
    assert!(ctx
        .account_service
        .get_transactions(&to, &asset)
        .await
        .unwrap()
        .is_empty());

    let gone = ctx
        .account_service
        .cancel_transfer(parts[0].transfer_id.as_deref().unwrap())
        .await
        .unwrap_err();
    assert!(matches!(gone, AccountError::TransferNotFound));
}

// TRF-031 — a part is not corrected alone, a fee in kind neither.
#[tokio::test]
async fn trf_031_a_part_is_not_corrected_alone() {
    let ctx = build_ctx().await;
    let (from, to, asset) = seed(&ctx, "EUR").await;
    let parts = ctx
        .transfer
        .record_transfer(
            &from,
            &to,
            asset.clone(),
            figures(micro(4), 3_900_000, None),
        )
        .await
        .unwrap();
    let out = part(&parts, TransactionType::TransferOut);
    let refused = ctx
        .recording
        .correct_transaction(
            &from,
            &out.id,
            CorrectionFields {
                date: EntryDate::on_the_day(out.date),
                quantity: folioneer_lib::shared::domain::quantity::from_surface(micro(1)),
                unit_price: micro(50),
                currency: None,
                exchange_rate: Some(micro(1)),
                fees: 0,
                total: None,
                note: None,
            },
        )
        .await
        .unwrap_err();
    assert!(matches!(refused, AccountError::PartOfTransfer));
    let fee = part(&parts, TransactionType::WriteOff);
    let refused = ctx
        .account_service
        .correct_write_off(
            &from,
            &fee.id,
            EntryDate::on_the_day(fee.date),
            folioneer_lib::shared::domain::quantity::from_surface(micro(1)),
            WriteOffReason::Dust,
            None,
        )
        .await
        .unwrap_err();
    assert!(matches!(refused, AccountError::PartOfTransfer));
}

// TRF-025 — a correction in the sending account that moves its average re-costs both
// sides, and a transfer onward follows in turn.
#[tokio::test]
async fn trf_025_the_receiving_cost_follows_the_sending_cost() {
    let ctx = build_ctx().await;
    let (from, to, asset) = seed(&ctx, "EUR").await;
    let third = account(&ctx, "Hardware", "EUR").await;
    ctx.transfer
        .record_transfer(&from, &to, asset.clone(), figures(micro(4), micro(4), None))
        .await
        .unwrap();
    ctx.transfer
        .record_transfer(
            &to,
            &third,
            asset.clone(),
            TransferFigures {
                date: EntryDate::on_the_day(day("2024-03-10")),
                ..figures(micro(2), micro(2), None)
            },
        )
        .await
        .unwrap();
    let purchase = ctx
        .account_service
        .get_transactions(&from, &asset)
        .await
        .unwrap()
        .into_iter()
        .find(|t| t.transaction_type == TransactionType::Purchase)
        .unwrap();

    ctx.recording
        .correct_transaction(
            &from,
            &purchase.id,
            CorrectionFields {
                date: EntryDate::on_the_day(purchase.date),
                quantity: folioneer_lib::shared::domain::quantity::from_surface(micro(10)),
                unit_price: micro(60),
                currency: None,
                exchange_rate: Some(micro(1)),
                fees: 0,
                total: None,
                note: None,
            },
        )
        .await
        .unwrap();

    let inn = ctx
        .account_service
        .get_transactions(&to, &asset)
        .await
        .unwrap()
        .into_iter()
        .find(|t| t.transaction_type == TransactionType::TransferIn)
        .unwrap();
    assert_eq!(inn.total_amount, micro(240), "4 units at the corrected 60");
    assert_eq!(
        holding(&ctx, &to, &asset).await.unwrap().average_price,
        micro(60)
    );
    assert_eq!(
        holding(&ctx, &third, &asset).await.unwrap().average_price,
        micro(60),
        "the transfer onward follows"
    );
}

// TRF-012 — a backdated transfer that would leave a later sale above what is held is
// refused, and a sale backdated before a transfer out is refused likewise.
#[tokio::test]
async fn trf_012_a_backdated_transfer_keeps_later_sales_covered() {
    let ctx = build_ctx().await;
    let (from, to, asset) = seed(&ctx, "EUR").await;
    ctx.trade
        .sell_holding(
            &from,
            TradeFigures {
                asset_id: asset.clone(),
                date: EntryDate::on_the_day(day("2024-04-01")),
                quantity: folioneer_lib::shared::domain::quantity::from_surface(micro(8)),
                unit_price: micro(60),
                exchange_rate: Some(micro(1)),
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .unwrap();
    let refused = ctx
        .transfer
        .record_transfer(&from, &to, asset.clone(), figures(micro(4), micro(4), None))
        .await
        .unwrap_err();
    assert!(matches!(
        refused,
        TransferError::Account(AccountError::CascadingOversell)
    ));
    assert!(
        holding(&ctx, &to, &asset).await.is_none(),
        "nothing persists"
    );

    ctx.transfer
        .record_transfer(&from, &to, asset.clone(), figures(micro(2), micro(2), None))
        .await
        .unwrap();
    let backdated = ctx
        .trade
        .sell_holding(
            &from,
            TradeFigures {
                asset_id: asset.clone(),
                date: EntryDate::on_the_day(day("2024-02-01")),
                quantity: folioneer_lib::shared::domain::quantity::from_surface(micro(1)),
                unit_price: micro(60),
                exchange_rate: Some(micro(1)),
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .unwrap_err();
    assert!(matches!(backdated, AccountError::CascadingOversell));
}

// TRF-025 — a backdated opening balance in the sending account re-costs the transfer.
#[tokio::test]
async fn trf_025_a_backdated_opening_balance_recosts_the_transfer() {
    let ctx = build_ctx().await;
    let (from, to, asset) = seed(&ctx, "EUR").await;
    ctx.transfer
        .record_transfer(&from, &to, asset.clone(), figures(micro(4), micro(4), None))
        .await
        .unwrap();
    ctx.trade
        .open_holding(
            &from,
            asset.clone(),
            EntryDate::on_the_day(day("2024-01-05")),
            folioneer_lib::shared::domain::quantity::from_surface(micro(10)),
            micro(1_500),
            Some(1_000_000),
        )
        .await
        .unwrap();
    let receiving = holding(&ctx, &to, &asset).await.unwrap();
    assert_eq!(
        receiving.average_price,
        micro(100),
        "(500 + 1500) / 20 units"
    );
}

// TRF-030 — a correction naming no rate takes the stored rate of its new date.
#[tokio::test]
async fn trf_030_a_correction_without_a_rate_reads_the_rate_of_its_date() {
    let ctx = build_ctx().await;
    let (from, to, asset) = seed(&ctx, "USD").await;
    for (date, rate) in [("2024-02-20", 1_100_000), ("2024-03-05", 1_200_000)] {
        ctx.currency_service
            .record_currency_rate("EUR".to_string(), "USD".to_string(), day(date), rate)
            .await
            .unwrap();
    }
    let parts = ctx
        .transfer
        .record_transfer(&from, &to, asset.clone(), figures(micro(4), micro(4), None))
        .await
        .unwrap();
    let transfer_id = parts[0].transfer_id.clone().unwrap();
    let corrected = ctx
        .transfer
        .correct_transfer(
            &transfer_id,
            TransferFigures {
                date: EntryDate::on_the_day(day("2024-03-10")),
                ..figures(micro(4), micro(4), None)
            },
        )
        .await
        .unwrap();
    let inn = part(&corrected, TransactionType::TransferIn);
    assert_eq!(inn.exchange_rate, 1_200_000);
    assert_eq!(inn.total_amount, micro(240));
}

// TRF-041, ACC-006 — deleting the sending account leaves the transfer in at its cost; it is
// no longer corrected, and removing it removes what is left of the transfer.
#[tokio::test]
async fn trf_041_a_removed_account_leaves_the_other_side() {
    let ctx = build_ctx().await;
    let (from, to, asset) = seed(&ctx, "EUR").await;
    let parts = ctx
        .transfer
        .record_transfer(&from, &to, asset.clone(), figures(micro(4), micro(4), None))
        .await
        .unwrap();
    let transfer_id = parts[0].transfer_id.clone().unwrap();
    ctx.deletion.delete_account(&from).await.unwrap();

    let receiving = holding(&ctx, &to, &asset).await.unwrap();
    assert_eq!(
        (receiving.quantity, receiving.average_price),
        (
            folioneer_lib::shared::domain::quantity::from_surface(micro(4)),
            micro(50)
        )
    );
    let refused = ctx
        .transfer
        .correct_transfer(&transfer_id, figures(micro(1), micro(1), None))
        .await
        .unwrap_err();
    assert!(matches!(
        refused,
        TransferError::Account(AccountError::TransferNotFound)
    ));
    let inn = part(&parts, TransactionType::TransferIn).id.clone();
    ctx.account_service
        .cancel_transaction(&to, &inn)
        .await
        .unwrap();
    assert!(ctx
        .account_service
        .get_transactions(&to, &asset)
        .await
        .unwrap()
        .is_empty());
}

// TRF-010, TRF-011 — the other refusals: an unknown account, an archived asset, nothing held
// on the date, a quantity not positive, a rate not positive.
#[tokio::test]
async fn trf_010_the_other_refusals() {
    let ctx = build_ctx().await;
    let (from, to, asset) = seed(&ctx, "USD").await;

    let unknown = ctx
        .transfer
        .record_transfer(
            &from,
            "nope",
            asset.clone(),
            figures(micro(1), micro(1), Some(micro(1))),
        )
        .await
        .unwrap_err();
    assert!(matches!(
        unknown,
        TransferError::Account(AccountError::AccountNotFound { .. })
    ));
    let before = ctx
        .transfer
        .record_transfer(
            &from,
            &to,
            asset.clone(),
            TransferFigures {
                date: EntryDate::on_the_day(day("2024-01-10")),
                ..figures(micro(1), micro(1), Some(micro(1)))
            },
        )
        .await
        .unwrap_err();
    assert!(matches!(
        before,
        TransferError::Account(AccountError::ClosedPosition)
    ));
    let zero = ctx
        .transfer
        .record_transfer(&from, &to, asset.clone(), figures(0, 0, Some(micro(1))))
        .await
        .unwrap_err();
    assert!(matches!(
        zero,
        TransferError::Account(AccountError::QuantityNotPositive)
    ));
    let no_rate = ctx
        .transfer
        .record_transfer(
            &from,
            &to,
            asset.clone(),
            figures(micro(1), micro(1), Some(0)),
        )
        .await
        .unwrap_err();
    assert!(matches!(
        no_rate,
        TransferError::Account(AccountError::ExchangeRateNotPositive)
    ));

    let other = ctx
        .asset_service
        .create_asset(CreateAssetDTO {
            reference: "ETH".to_string(),
            name: "Ether".to_string(),
            ..asset_dto(AssetClass::DigitalAsset)
        })
        .await
        .unwrap();
    ctx.asset_service.archive_asset(&other.id).await.unwrap();
    let archived = ctx
        .transfer
        .record_transfer(
            &from,
            &to,
            other.id,
            figures(micro(1), micro(1), Some(micro(1))),
        )
        .await
        .unwrap_err();
    assert!(matches!(
        archived,
        TransferError::UseCase(TransferTask::ArchivedAsset)
    ));
}

// TRF-060 — a transfer read as one: its quantity sent counts the fee in kind, the rest is the
// transfer in's; one left without a side, or unknown, is not found.
#[tokio::test]
async fn trf_060_a_transfer_is_read_as_one() {
    let ctx = build_ctx().await;
    let (from, to, asset) = seed(&ctx, "USD").await;
    let parts = ctx
        .transfer
        .record_transfer(
            &from,
            &to,
            asset.clone(),
            figures(micro(4), 3_500_000, Some(1_100_000)),
        )
        .await
        .unwrap();
    let transfer_id = parts[0].transfer_id.clone().unwrap();

    let view = ctx.transfer.get_transfer(&transfer_id).await.unwrap();
    let out = part(&parts, TransactionType::TransferOut);
    assert_eq!(
        (
            view.from_account_id.as_str(),
            view.to_account_id.as_str(),
            view.asset_id.as_str()
        ),
        (from.as_str(), to.as_str(), asset.as_str())
    );
    assert_eq!(
        (view.date, view.quantity_sent, view.quantity_received),
        (
            day("2024-03-01"),
            folioneer_lib::shared::domain::quantity::from_surface(micro(4)),
            350_000_000
        )
    );
    assert_eq!(
        (view.cost, view.exchange_rate, view.note.as_deref()),
        (out.total_amount, 1_100_000, Some("to cold storage"))
    );

    assert!(matches!(
        ctx.transfer.get_transfer("nope").await.unwrap_err(),
        TransferError::Account(AccountError::TransferNotFound)
    ));
    ctx.deletion.delete_account(&to).await.unwrap();
    assert!(matches!(
        ctx.transfer.get_transfer(&transfer_id).await.unwrap_err(),
        TransferError::Account(AccountError::TransferNotFound)
    ));
}

// TRF-061 — the rate a transfer would take: one within a currency, the stored rate on or before
// the date between two, none before any; an unknown account and a malformed date are refused.
#[tokio::test]
async fn trf_061_the_rate_a_transfer_would_take() {
    let ctx = build_ctx().await;
    let (from, to, _) = seed(&ctx, "USD").await;
    let same = account(&ctx, "Broker", "EUR").await;
    ctx.currency_service
        .record_currency_rate(
            "EUR".to_string(),
            "USD".to_string(),
            day("2024-02-20"),
            1_100_000,
        )
        .await
        .unwrap();

    let rate = |to: String, date: &'static str| {
        let (transfer, from) = (&ctx.transfer, from.clone());
        async move {
            transfer
                .transfer_rate(&from, &to, EntryDate::on_the_day(day(date)))
                .await
        }
    };
    assert_eq!(
        rate(same.clone(), "2024-01-01").await.unwrap(),
        Some(1_000_000)
    );
    assert_eq!(
        rate(to.clone(), "2024-03-01").await.unwrap(),
        Some(1_100_000)
    );
    assert_eq!(rate(to.clone(), "2024-02-19").await.unwrap(), None);
    assert!(matches!(
        rate("nope".to_string(), "2024-03-01").await.unwrap_err(),
        TransferError::Account(AccountError::AccountNotFound { .. })
    ));
}

// TRF-062 — each journal row of a part of a transfer carries the other account; any other row,
// and a part left alone, none.
#[tokio::test]
async fn trf_062_the_journal_names_the_other_account() {
    use folioneer_lib::context::account::JournalFilter;

    let ctx = build_ctx().await;
    let (from, to, asset) = seed(&ctx, "EUR").await;
    ctx.transfer
        .record_transfer(&from, &to, asset, figures(micro(4), micro(3), None))
        .await
        .unwrap();
    let others = |account_id: String| {
        let accounts = &ctx.account_service;
        async move {
            accounts
                .get_account_journal(&account_id, &JournalFilter::default())
                .await
                .unwrap()
                .rows
                .into_iter()
                .map(|row| (row.transaction.transaction_type, row.transfer_account_id))
                .collect::<Vec<_>>()
        }
    };

    let sending = others(from.clone()).await;
    assert!(sending.contains(&(TransactionType::TransferOut, Some(to.clone()))));
    assert!(sending.contains(&(TransactionType::WriteOff, Some(to.clone()))));
    assert!(sending.contains(&(TransactionType::Purchase, None)));
    assert!(others(to.clone())
        .await
        .contains(&(TransactionType::TransferIn, Some(from.clone()))));

    ctx.deletion.delete_account(&from).await.unwrap();
    assert!(others(to)
        .await
        .contains(&(TransactionType::TransferIn, None)));
}

// ROC-031 (TRF-030, TRF-040) — nor after a return of capital of that asset, nor cancelled
// while one is dated after it.
#[tokio::test]
async fn roc_031_a_transfer_never_leaves_a_return_of_capital_before_any_holding() {
    let ctx = build_ctx().await;
    let (from, to, asset) = seed(&ctx, "EUR").await;
    let parts = ctx
        .transfer
        .record_transfer(&from, &to, asset.clone(), figures(micro(4), micro(4), None))
        .await
        .unwrap();
    let transfer_id = parts[0].transfer_id.clone().unwrap();
    ctx.account_service
        .record_return_of_capital(
            &to,
            asset.clone(),
            PaymentTerms::new(
                EntryDate::on_the_day(day("2024-04-01")),
                micro(2),
                PaidIn::new("EUR", micro(1)),
                None,
            ),
        )
        .await
        .expect("held since the transfer");

    let later = TransferFigures {
        date: EntryDate::on_the_day(day("2024-05-01")),
        ..figures(micro(4), micro(4), None)
    };
    let moved = ctx
        .transfer
        .correct_transfer(&transfer_id, later)
        .await
        .unwrap_err();
    assert!(
        matches!(
            moved,
            TransferError::Account(AccountError::ReturnOfCapitalBeforeHolding)
        ),
        "{moved:?}"
    );
    let cancelled = ctx
        .account_service
        .cancel_transfer(&transfer_id)
        .await
        .unwrap_err();
    assert!(
        matches!(cancelled, AccountError::ReturnOfCapitalBeforeHolding),
        "{cancelled:?}"
    );
}

// DIV-045 (#774) — a transfer in that first brought an asset in is not moved after a dividend
// of that asset, nor cancelled while one is dated after it.
#[tokio::test]
async fn div_045_a_transfer_never_leaves_a_dividend_before_any_holding() {
    let ctx = build_ctx().await;
    let (from, to, asset) = seed(&ctx, "EUR").await;
    let parts = ctx
        .transfer
        .record_transfer(&from, &to, asset.clone(), figures(micro(4), micro(4), None))
        .await
        .unwrap();
    let transfer_id = parts[0].transfer_id.clone().unwrap();
    ctx.income
        .record_dividend(
            &to,
            asset.clone(),
            EntryDate::on_the_day(day("2024-04-01")),
            AmountPaid::new(micro(2), None, Some(micro(1))),
            None,
        )
        .await
        .expect("held since the transfer");

    let later = TransferFigures {
        date: EntryDate::on_the_day(day("2024-05-01")),
        ..figures(micro(4), micro(4), None)
    };
    let moved = ctx
        .transfer
        .correct_transfer(&transfer_id, later)
        .await
        .unwrap_err();
    assert!(
        matches!(
            moved,
            TransferError::Account(AccountError::DividendBeforeHolding)
        ),
        "{moved:?}"
    );
    let cancelled = ctx
        .account_service
        .cancel_transfer(&transfer_id)
        .await
        .unwrap_err();
    assert!(
        matches!(cancelled, AccountError::DividendBeforeHolding),
        "{cancelled:?}"
    );
    assert_eq!(
        holding(&ctx, &to, &asset).await.unwrap().quantity,
        folioneer_lib::shared::domain::quantity::from_surface(micro(4)),
        "nothing persists"
    );
}

// ---------------------------------------------------------------------------
// The cash transfer (TRF-070 to TRF-079)
// ---------------------------------------------------------------------------

fn cash_entry(date: &str, amount: i64, rate: Option<i64>) -> CashTransferEntry {
    CashTransferEntry {
        date: EntryDate::new(day(date), day("2026-01-01")),
        amount,
        exchange_rate: rate,
        note: Some("to the savings".to_string()),
    }
}

/// Two accounts holding 10,000 of cash each since 2024-01-01: an EUR one and one of
/// `to_currency`. Returns (sending, receiving).
async fn cash_accounts(ctx: &Ctx, to_currency: &str) -> (String, String) {
    (
        account(ctx, "Current", "EUR").await,
        account(ctx, "Savings", to_currency).await,
    )
}

async fn journal_of(ctx: &Ctx, account_id: &str) -> Vec<Transaction> {
    ctx.account_service
        .get_all_transactions_for_account(account_id)
        .await
        .unwrap()
}

// TRF-070, TRF-072 — a cash transfer debits the sending account's cash and credits the
// receiving account's on one day: two sides of one transfer, each of its account's Cash
// Asset at a unit price of one, the note on both; no other holding changes.
#[tokio::test]
async fn trf_072_a_cash_transfer_debits_one_account_and_credits_the_other() {
    let ctx = build_ctx().await;
    let (from, to) = cash_accounts(&ctx, "EUR").await;

    let sides = ctx
        .transfer
        .record_cash_transfer(&from, &to, cash_entry("2024-03-01", micro(300), None))
        .await
        .unwrap();

    assert_eq!(sides.len(), 2);
    let (out, inn) = (
        part(&sides, TransactionType::TransferOut),
        part(&sides, TransactionType::TransferIn),
    );
    assert_eq!(out.transfer_id, inn.transfer_id);
    assert!(out.transfer_id.is_some());
    for (side, account_id) in [(out, &from), (inn, &to)] {
        assert_eq!(&side.account_id, account_id);
        assert_eq!(side.asset_id, "system-cash-eur");
        assert_eq!(side.date, day("2024-03-01"));
        assert_eq!(
            (side.quantity, side.total_amount, side.unit_price, side.fees),
            (micro(300), micro(300), micro(1), 0)
        );
        assert_eq!(side.exchange_rate, micro(1));
        assert_eq!(side.note.as_deref(), Some("to the savings"));
        assert_eq!(side.realized_pnl, None);
    }
    assert_eq!(cash(&ctx, &from).await, micro(9_700));
    assert_eq!(cash(&ctx, &to).await, micro(10_300));
    for account_id in [&from, &to] {
        let holdings = ctx
            .account_service
            .get_holdings_for_account(account_id)
            .await
            .unwrap();
        assert_eq!(holdings.len(), 1, "the Cash Holding alone");
    }
}

// TRF-072 — between two currencies the receiving account gets the amount times the rate,
// rounded down; the rate is the one given, else the stored rate of the date, and with
// neither the transfer is refused and nothing persists. The rate used is on the transfer in.
#[tokio::test]
async fn trf_072_between_currencies_the_amount_converts_rounded_down() {
    let ctx = build_ctx().await;
    let (from, to) = cash_accounts(&ctx, "USD").await;

    let refused = ctx
        .transfer
        .record_cash_transfer(&from, &to, cash_entry("2024-03-01", micro(300), None))
        .await
        .unwrap_err();
    assert!(matches!(
        refused,
        TransferError::Account(AccountError::TransferRateMissing { ref from_currency, ref to_currency })
            if from_currency == "EUR" && to_currency == "USD"
    ));
    assert_eq!(cash(&ctx, &from).await, micro(10_000), "nothing persists");

    ctx.currency_service
        .record_currency_rate(
            "EUR".to_string(),
            "USD".to_string(),
            day("2024-02-20"),
            1_100_000,
        )
        .await
        .unwrap();
    let stored = ctx
        .transfer
        .record_cash_transfer(&from, &to, cash_entry("2024-03-01", micro(300), None))
        .await
        .unwrap();
    let inn = part(&stored, TransactionType::TransferIn);
    assert_eq!(inn.asset_id, "system-cash-usd");
    assert_eq!(inn.exchange_rate, 1_100_000, "the stored rate of the date");
    assert_eq!((inn.quantity, inn.total_amount), (micro(330), micro(330)));
    assert_eq!(
        part(&stored, TransactionType::TransferOut).exchange_rate,
        micro(1)
    );

    // 0.000007 at 1.5 is 0.0000105: the receiving account gets 0.000010.
    let given = ctx
        .transfer
        .record_cash_transfer(&from, &to, cash_entry("2024-03-02", 7, Some(1_500_000)))
        .await
        .unwrap();
    assert_eq!(part(&given, TransactionType::TransferIn).quantity, 10);
    assert_eq!(cash(&ctx, &from).await, micro(9_700) - 7);
    assert_eq!(cash(&ctx, &to).await, micro(10_330) + 10);
}

// TRF-072 — between accounts of one currency a rate given other than one is refused.
#[tokio::test]
async fn trf_072_one_currency_takes_no_other_rate() {
    let ctx = build_ctx().await;
    let (from, to) = cash_accounts(&ctx, "EUR").await;

    let refused = ctx
        .transfer
        .record_cash_transfer(
            &from,
            &to,
            cash_entry("2024-03-01", micro(300), Some(1_100_000)),
        )
        .await
        .unwrap_err();

    assert!(matches!(
        refused,
        TransferError::Account(AccountError::TransferRateNotOne)
    ));
    ctx.transfer
        .record_cash_transfer(
            &from,
            &to,
            cash_entry("2024-03-01", micro(300), Some(micro(1))),
        )
        .await
        .expect("a rate of one");
}

// TRF-071 — what a cash transfer takes: each refusal has its error, and nothing persists.
#[tokio::test]
async fn trf_071_what_a_cash_transfer_refuses() {
    let ctx = build_ctx().await;
    let (from, to) = cash_accounts(&ctx, "USD").await;
    let refused = |from: String, to: String, entry: CashTransferEntry| {
        let transfer = &ctx.transfer;
        async move {
            transfer
                .record_cash_transfer(&from, &to, entry)
                .await
                .unwrap_err()
        }
    };
    let rate = Some(1_100_000);

    assert!(matches!(
        refused(
            "nowhere".into(),
            to.clone(),
            cash_entry("2024-03-01", micro(1), rate)
        )
        .await,
        TransferError::Account(AccountError::AccountNotFound { .. })
    ));
    assert!(matches!(
        refused(
            from.clone(),
            "nowhere".into(),
            cash_entry("2024-03-01", micro(1), rate)
        )
        .await,
        TransferError::Account(AccountError::AccountNotFound { .. })
    ));
    assert!(matches!(
        refused(
            from.clone(),
            from.clone(),
            cash_entry("2024-03-01", micro(1), None)
        )
        .await,
        TransferError::Account(AccountError::TransferToSameAccount)
    ));
    for amount in [0, -micro(1)] {
        assert!(matches!(
            refused(
                from.clone(),
                to.clone(),
                cash_entry("2024-03-01", amount, rate)
            )
            .await,
            TransferError::Account(AccountError::AmountNotPositive)
        ));
    }
    // What the receiving account gets is strictly positive too: 0.000001 at 0.5 is nothing.
    assert!(matches!(
        refused(
            from.clone(),
            to.clone(),
            cash_entry("2024-03-01", 1, Some(500_000))
        )
        .await,
        TransferError::Account(AccountError::AmountNotPositive)
    ));
    // TRX-024C — past the largest quantity of a Cash Asset, sent or received.
    let largest = folioneer_lib::shared::domain::quantity::LARGEST_QUANTITY;
    assert!(matches!(
        refused(
            from.clone(),
            to.clone(),
            cash_entry("2024-03-01", largest + 1, rate)
        )
        .await,
        TransferError::Account(AccountError::QuantityOutOfRange)
    ));
    assert!(matches!(
        refused(
            from.clone(),
            to.clone(),
            cash_entry("2024-03-01", largest, rate)
        )
        .await,
        TransferError::Account(AccountError::QuantityOutOfRange)
    ));
    for bad in [0, -1] {
        assert!(matches!(
            refused(
                from.clone(),
                to.clone(),
                cash_entry("2024-03-01", micro(1), Some(bad))
            )
            .await,
            TransferError::Account(AccountError::ExchangeRateNotPositive)
        ));
    }
    assert!(matches!(
        refused(
            from.clone(),
            to.clone(),
            cash_entry(
                "2024-03-01",
                micro(1),
                Some(folioneer_lib::shared::domain::amount::LARGEST_AMOUNT + 1)
            )
        )
        .await,
        TransferError::Account(AccountError::AmountOutOfRange)
    ));
    assert!(matches!(
        refused(
            from.clone(),
            to.clone(),
            cash_entry("2999-01-01", micro(1), rate)
        )
        .await,
        TransferError::Account(AccountError::DateInFuture)
    ));
    assert!(matches!(
        refused(
            from.clone(),
            to.clone(),
            cash_entry("1899-12-31", micro(1), rate)
        )
        .await,
        TransferError::Account(AccountError::DateTooOld)
    ));
    // TRF-073 — within the sending account's cash, as the guard judges it on its date.
    assert!(matches!(
        refused(from.clone(), to.clone(), cash_entry("2024-03-01", micro(10_001), rate)).await,
        TransferError::Account(AccountError::InsufficientCash { current_balance_micros, .. })
            if current_balance_micros == micro(10_000)
    ));
    assert!(matches!(
        refused(
            from.clone(),
            to.clone(),
            cash_entry("2023-12-31", micro(1), rate)
        )
        .await,
        TransferError::Account(AccountError::InsufficientCash {
            current_balance_micros: 0,
            ..
        })
    ));

    assert_eq!(journal_of(&ctx, &from).await.len(), 1, "nothing persists");
    assert_eq!(journal_of(&ctx, &to).await.len(), 1, "nothing persists");
}

// TRF-072A — recording, correcting and removing a cash transfer each publish
// `TransactionUpdated` once.
#[tokio::test]
async fn trf_072a_a_cash_transfer_is_announced_once() {
    let ctx = build_ctx().await;
    let (from, to) = cash_accounts(&ctx, "EUR").await;
    let mut events = ctx.bus.subscribe();
    let updates = |events: Vec<Event>| {
        events
            .iter()
            .filter(|event| **event == Event::TransactionUpdated)
            .count()
    };

    let sides = ctx
        .transfer
        .record_cash_transfer(&from, &to, cash_entry("2024-03-01", micro(300), None))
        .await
        .unwrap();
    assert_eq!(updates(events.drain()), 1);

    let transfer_id = sides[0].transfer_id.clone().unwrap();
    ctx.transfer
        .correct_cash_transfer(&transfer_id, cash_entry("2024-03-02", micro(200), None))
        .await
        .unwrap();
    assert_eq!(updates(events.drain()), 1);

    ctx.account_service
        .cancel_transfer(&transfer_id)
        .await
        .unwrap();
    assert_eq!(updates(events.drain()), 1);
}

// TRF-073 / CSH-082 — in each account's cash guard the transfer out is a debit and the
// transfer in a credit of their day: the cash received funds a withdrawal of its day
// entered before it, and a transfer dated back cannot leave a later day short.
#[tokio::test]
async fn trf_073_each_side_is_in_its_accounts_cash_guard() {
    let ctx = build_ctx().await;
    let (from, to) = cash_accounts(&ctx, "EUR").await;
    ctx.cash
        .record_withdrawal(
            &to,
            EntryDate::on_the_day(day("2024-03-01")),
            micro(10_000),
            None,
        )
        .await
        .unwrap();
    ctx.transfer
        .record_cash_transfer(&from, &to, cash_entry("2024-03-10", micro(500), None))
        .await
        .unwrap();
    ctx.cash
        .record_withdrawal(
            &to,
            EntryDate::on_the_day(day("2024-03-10")),
            micro(500),
            None,
        )
        .await
        .expect("the cash received funds the withdrawal");
    assert_eq!(cash(&ctx, &to).await, 0);
    // The credit of the day comes before its debit, whichever was entered first: a
    // withdrawal a deposit funded stays funded by a transfer in entered after it.
    let deposit = ctx
        .cash
        .record_deposit(
            &to,
            EntryDate::on_the_day(day("2024-03-12")),
            micro(300),
            None,
        )
        .await
        .unwrap();
    ctx.cash
        .record_withdrawal(
            &to,
            EntryDate::on_the_day(day("2024-03-12")),
            micro(300),
            None,
        )
        .await
        .unwrap();
    ctx.transfer
        .record_cash_transfer(&from, &to, cash_entry("2024-03-12", micro(300), None))
        .await
        .unwrap();
    ctx.account_service
        .cancel_transaction(&to, &deposit.id)
        .await
        .expect("the transfer in, entered last, funds the withdrawal of its day");
    assert_eq!(cash(&ctx, &to).await, 0);

    ctx.cash
        .record_withdrawal(
            &from,
            EntryDate::on_the_day(day("2024-03-20")),
            micro(9_100),
            None,
        )
        .await
        .unwrap();
    let refused = ctx
        .transfer
        .record_cash_transfer(&from, &to, cash_entry("2024-03-05", micro(200), None))
        .await
        .unwrap_err();
    assert!(matches!(
        refused,
        TransferError::Account(AccountError::InsufficientCash { current_balance_micros, .. })
            if current_balance_micros == micro(9_000)
    ));
    assert_eq!(cash(&ctx, &from).await, micro(100));
}

// TRF-074 — a cash transfer's date, amount, rate and note are corrected as one, its sides
// and its accounts kept; a correction that names no rate takes the stored rate of its date
// again; one that would leave an account short is refused and the transfer left as it was.
#[tokio::test]
async fn trf_074_a_cash_transfer_is_corrected_as_one() {
    let ctx = build_ctx().await;
    let (from, to) = cash_accounts(&ctx, "USD").await;
    for (date, rate) in [("2024-02-20", 1_100_000), ("2024-03-05", 1_200_000)] {
        ctx.currency_service
            .record_currency_rate("EUR".to_string(), "USD".to_string(), day(date), rate)
            .await
            .unwrap();
    }
    let recorded = ctx
        .transfer
        .record_cash_transfer(&from, &to, cash_entry("2024-03-01", micro(300), None))
        .await
        .unwrap();
    let transfer_id = recorded[0].transfer_id.clone().unwrap();

    let corrected = ctx
        .transfer
        .correct_cash_transfer(
            &transfer_id,
            CashTransferEntry {
                date: EntryDate::on_the_day(day("2024-03-10")),
                amount: micro(500),
                exchange_rate: None,
                note: None,
            },
        )
        .await
        .unwrap();

    for kind in [TransactionType::TransferOut, TransactionType::TransferIn] {
        let (before, after) = (part(&recorded, kind), part(&corrected, kind));
        assert_eq!(after.id, before.id, "the side keeps its identity");
        assert_eq!(after.account_id, before.account_id);
        assert_eq!(after.date, day("2024-03-10"));
        assert_eq!(after.note, None);
    }
    let inn = part(&corrected, TransactionType::TransferIn);
    assert_eq!(
        inn.exchange_rate, 1_200_000,
        "the stored rate of the new date"
    );
    assert_eq!(inn.total_amount, micro(600));
    assert_eq!(cash(&ctx, &from).await, micro(9_500));
    assert_eq!(cash(&ctx, &to).await, micro(10_600));
    assert_eq!(journal_of(&ctx, &from).await.len(), 2);
    assert_eq!(journal_of(&ctx, &to).await.len(), 2);

    // The receiving account spends what it got; a smaller transfer would leave it short.
    ctx.cash
        .record_withdrawal(
            &to,
            EntryDate::on_the_day(day("2024-03-15")),
            micro(10_600),
            None,
        )
        .await
        .unwrap();
    let refused = ctx
        .transfer
        .correct_cash_transfer(
            &transfer_id,
            cash_entry("2024-03-10", micro(400), Some(1_200_000)),
        )
        .await
        .unwrap_err();
    assert!(matches!(
        refused,
        TransferError::Account(AccountError::InsufficientCash { .. })
    ));
    // The sending account never held that much on the date.
    let refused = ctx
        .transfer
        .correct_cash_transfer(
            &transfer_id,
            cash_entry("2024-03-10", micro(10_001), Some(1_200_000)),
        )
        .await
        .unwrap_err();
    assert!(matches!(
        refused,
        TransferError::Account(AccountError::InsufficientCash { current_balance_micros, .. })
            if current_balance_micros == micro(10_000)
    ));
    assert_eq!(cash(&ctx, &from).await, micro(9_500), "left as it was");
    assert_eq!(cash(&ctx, &to).await, 0);

    let unknown = ctx
        .transfer
        .correct_cash_transfer("nothing", cash_entry("2024-03-10", micro(1), None))
        .await
        .unwrap_err();
    assert!(matches!(
        unknown,
        TransferError::Account(AccountError::TransferNotFound)
    ));
}

// TRF-074 / TRF-031 — a cash transfer is corrected by its own correction only: not as a
// transfer of an asset, not side by side; and a transfer of an asset is not a cash transfer.
#[tokio::test]
async fn trf_074_a_cash_transfer_is_corrected_by_its_own_correction() {
    let ctx = build_ctx().await;
    let (from, to, asset) = seed(&ctx, "EUR").await;
    let sides = ctx
        .transfer
        .record_cash_transfer(&from, &to, cash_entry("2024-03-01", micro(300), None))
        .await
        .unwrap();
    let transfer_id = sides[0].transfer_id.clone().unwrap();

    let refused = ctx
        .transfer
        .correct_transfer(&transfer_id, figures(micro(1), micro(1), None))
        .await
        .unwrap_err();
    assert!(matches!(
        refused,
        TransferError::UseCase(TransferTask::TransferOfCash)
    ));
    let out = part(&sides, TransactionType::TransferOut);
    let refused = ctx
        .recording
        .correct_transaction(
            &from,
            &out.id,
            CorrectionFields {
                date: EntryDate::on_the_day(out.date),
                quantity: micro(1),
                unit_price: micro(1),
                currency: None,
                exchange_rate: Some(micro(1)),
                fees: 0,
                total: None,
                note: None,
            },
        )
        .await
        .unwrap_err();
    assert!(matches!(refused, AccountError::PartOfTransfer));

    let of_an_asset = ctx
        .transfer
        .record_transfer(&from, &to, asset, figures(micro(4), micro(4), None))
        .await
        .unwrap();
    let refused = ctx
        .transfer
        .correct_cash_transfer(
            of_an_asset[0].transfer_id.as_deref().unwrap(),
            cash_entry("2024-03-01", micro(1), None),
        )
        .await
        .unwrap_err();
    assert!(matches!(
        refused,
        TransferError::Account(AccountError::TransferNotFound)
    ));
    assert_eq!(
        cash(&ctx, &from).await,
        micro(9_200),
        "500 bought, 300 sent"
    );
}

// TRF-075 — removing either side removes both, through the transfer's cancellation or a
// side's deletion; the removal is refused, and nothing removed, when the receiving account
// would be short on any day.
#[tokio::test]
async fn trf_075_a_cash_transfer_is_removed_as_one() {
    let ctx = build_ctx().await;
    let (from, to) = cash_accounts(&ctx, "EUR").await;
    let first = ctx
        .transfer
        .record_cash_transfer(&from, &to, cash_entry("2024-03-01", micro(300), None))
        .await
        .unwrap();
    ctx.account_service
        .cancel_transfer(first[0].transfer_id.as_deref().unwrap())
        .await
        .unwrap();
    assert_eq!(cash(&ctx, &from).await, micro(10_000));
    assert_eq!(cash(&ctx, &to).await, micro(10_000));
    assert_eq!(journal_of(&ctx, &from).await.len(), 1);
    assert_eq!(journal_of(&ctx, &to).await.len(), 1);

    let second = ctx
        .transfer
        .record_cash_transfer(&from, &to, cash_entry("2024-03-01", micro(300), None))
        .await
        .unwrap();
    let inn = part(&second, TransactionType::TransferIn);
    ctx.cash
        .record_withdrawal(
            &to,
            EntryDate::on_the_day(day("2024-03-02")),
            micro(10_200),
            None,
        )
        .await
        .unwrap();
    for (account_id, side) in [
        (&from, part(&second, TransactionType::TransferOut)),
        (&to, inn),
    ] {
        let refused = ctx
            .account_service
            .cancel_transaction(account_id, &side.id)
            .await
            .unwrap_err();
        assert!(
            matches!(
                refused,
                AccountError::InsufficientCash { current_balance_micros, .. }
                    if current_balance_micros == micro(10_000)
            ),
            "{refused:?}"
        );
    }
    assert_eq!(cash(&ctx, &from).await, micro(9_700), "nothing is removed");
    assert_eq!(cash(&ctx, &to).await, micro(100));

    ctx.cash
        .record_deposit(
            &to,
            EntryDate::on_the_day(day("2024-03-02")),
            micro(200),
            None,
        )
        .await
        .unwrap();
    ctx.account_service
        .cancel_transaction(&to, &inn.id)
        .await
        .expect("a side's deletion removes both");
    assert_eq!(cash(&ctx, &from).await, micro(10_000));
    assert_eq!(cash(&ctx, &to).await, 0);
    assert!(matches!(
        ctx.account_service
            .cancel_transfer(second[0].transfer_id.as_deref().unwrap())
            .await,
        Err(AccountError::TransferNotFound)
    ));
}

// TRF-075A — deleting an account removes its side; the side left stays with its figures
// and its type, is no longer corrected nor read as a transfer, carries no other account,
// is no flow of the portfolio (TRF-076B), and its removal removes it alone.
#[tokio::test]
async fn trf_075a_an_account_removed_leaves_the_other_side() {
    use folioneer_lib::context::account::JournalFilter;

    let ctx = build_ctx().await;
    let (from, to) = cash_accounts(&ctx, "EUR").await;
    let sides = ctx
        .transfer
        .record_cash_transfer(&from, &to, cash_entry("2024-03-01", micro(300), None))
        .await
        .unwrap();
    let transfer_id = sides[0].transfer_id.clone().unwrap();
    ctx.deletion.delete_account(&from).await.unwrap();

    let left = journal_of(&ctx, &to).await;
    let inn = part(&left, TransactionType::TransferIn);
    assert_eq!((inn.quantity, inn.total_amount), (micro(300), micro(300)));
    assert_eq!(cash(&ctx, &to).await, micro(10_300));
    assert!(matches!(
        ctx.transfer
            .correct_cash_transfer(&transfer_id, cash_entry("2024-03-01", micro(1), None))
            .await,
        Err(TransferError::Account(AccountError::TransferNotFound))
    ));
    assert!(matches!(
        ctx.transfer.get_transfer(&transfer_id).await,
        Err(TransferError::Account(AccountError::TransferNotFound))
    ));
    let journal = ctx
        .account_service
        .get_account_journal(&to, &JournalFilter::default())
        .await
        .unwrap();
    assert!(journal
        .rows
        .iter()
        .all(|row| row.transfer_account_id.is_none()));

    // TRF-076B — the side left alone is no flow of the portfolio: the account's own
    // deposit is its only money in.
    let performance = GlobalPerformanceUseCase::new(
        ctx.account_service.clone(),
        ctx.asset_service.clone(),
        ctx.currency_service.clone(),
    )
    .get_global_performance(None, None)
    .await
    .unwrap();
    let year = performance
        .yearly
        .iter()
        .find(|row| row.year == 2024)
        .expect("2024 row");
    assert_eq!((year.cash_flow, year.asset_flow), (micro(10_000), 0));
    assert_eq!(year.end_value, micro(10_300));

    ctx.account_service
        .cancel_transaction(&to, &inn.id)
        .await
        .expect("removed alone");
    assert_eq!(cash(&ctx, &to).await, micro(10_000));
}

/// The row of March or April 2024 in the performance of `account`, or of the portfolio.
async fn month_of(
    ctx: &Ctx,
    account: Option<&str>,
    month: u8,
) -> folioneer_lib::use_cases::shared::performance::PerformancePeriod {
    GlobalPerformanceUseCase::new(
        ctx.account_service.clone(),
        ctx.asset_service.clone(),
        ctx.currency_service.clone(),
    )
    .get_global_performance(account, None)
    .await
    .unwrap()
    .monthly
    .into_iter()
    .find(|row| row.year == 2024 && row.month == Some(month))
    .expect("the month's row")
}

// TRF-S1 (TRF-070, TRF-072, TRF-076B, AFE-020, AFE-050) — the bank charges the transfer: the
// fee is an Account Fee of the sending account, a cost of the portfolio and no money taken out.
#[tokio::test]
async fn trf_s1_the_banks_fee_on_a_cash_transfer_is_a_cost_and_no_money_taken_out() {
    let ctx = build_ctx().await;
    let (bank, broker) = cash_accounts(&ctx, "EUR").await;

    ctx.transfer
        .record_cash_transfer(&bank, &broker, cash_entry("2024-03-11", micro(1_000), None))
        .await
        .unwrap();
    ctx.account_service
        .record_account_fee(
            &bank,
            EntryDate::on_the_day(day("2024-03-11")),
            micro(3),
            None,
        )
        .await
        .unwrap();

    assert_eq!(cash(&ctx, &bank).await, micro(10_000 - 1_003));
    assert_eq!(cash(&ctx, &broker).await, micro(10_000 + 1_000));
    let march = month_of(&ctx, None, 3).await;
    assert_eq!(march.pnl, -micro(3));
    assert_eq!((march.cash_flow, march.asset_flow), (0, 0));
}

// TRF-S2 (TRF-070, TRF-072, AFE-020, AFE-050) — less arrives than was sent: the transfer is
// recorded at what arrived, and what was kept on the way is an Account Fee of the sending
// account, a cost of its month.
#[tokio::test]
async fn trf_s2_what_a_cash_transfer_lost_on_the_way_is_a_cost_of_the_sending_account() {
    let ctx = build_ctx().await;
    let (bank, broker) = cash_accounts(&ctx, "EUR").await;

    ctx.transfer
        .record_cash_transfer(&bank, &broker, cash_entry("2024-04-08", micro(997), None))
        .await
        .unwrap();
    ctx.account_service
        .record_account_fee(
            &bank,
            EntryDate::on_the_day(day("2024-04-08")),
            micro(3),
            None,
        )
        .await
        .unwrap();

    assert_eq!(cash(&ctx, &bank).await, micro(10_000 - 1_000));
    assert_eq!(cash(&ctx, &broker).await, micro(10_000 + 997));
    let april = month_of(&ctx, Some(&bank), 4).await;
    assert_eq!(april.pnl, -micro(3));
}

// TRF-077 — a cash transfer is read as a transfer: its accounts, the sending side's Cash
// Asset, the cash sent — its quantity and its cost —, the cash received, its date, rate and
// note; in the journals each side names the other account and moves its cash (TXL-060).
#[tokio::test]
async fn trf_077_a_cash_transfer_is_read_as_a_transfer() {
    use folioneer_lib::context::account::JournalFilter;

    let ctx = build_ctx().await;
    let (from, to) = cash_accounts(&ctx, "USD").await;
    let sides = ctx
        .transfer
        .record_cash_transfer(
            &from,
            &to,
            cash_entry("2024-03-01", micro(300), Some(1_100_000)),
        )
        .await
        .unwrap();
    let transfer_id = sides[0].transfer_id.clone().unwrap();

    let read = ctx.transfer.get_transfer(&transfer_id).await.unwrap();

    assert_eq!(
        (read.from_account_id.as_str(), read.to_account_id.as_str()),
        (from.as_str(), to.as_str())
    );
    assert_eq!(read.asset_id, "system-cash-eur");
    assert_eq!(read.date, day("2024-03-01"));
    assert_eq!(
        (read.quantity_sent, read.cost, read.quantity_received),
        (micro(300), micro(300), micro(330))
    );
    assert_eq!(read.exchange_rate, 1_100_000);
    assert_eq!(read.note.as_deref(), Some("to the savings"));
    assert!(matches!(
        ctx.transfer.get_transfer("nothing").await,
        Err(TransferError::Account(AccountError::TransferNotFound))
    ));

    let row_of = |account_id: String, kind: TransactionType| {
        let accounts = &ctx.account_service;
        async move {
            accounts
                .get_account_journal(&account_id, &JournalFilter::default())
                .await
                .unwrap()
                .rows
                .into_iter()
                .find(|row| row.transaction.transaction_type == kind)
                .expect("the side's row")
        }
    };
    let out = row_of(from.clone(), TransactionType::TransferOut).await;
    assert_eq!(out.transfer_account_id.as_deref(), Some(to.as_str()));
    assert_eq!(
        (out.cash_out, out.cash_in, out.cash_balance),
        (Some(micro(300)), None, micro(9_700))
    );
    let inn = row_of(to.clone(), TransactionType::TransferIn).await;
    assert_eq!(inn.transfer_account_id.as_deref(), Some(from.as_str()));
    assert_eq!(
        (inn.cash_out, inn.cash_in, inn.cash_balance),
        (None, Some(micro(330)), micro(10_330))
    );
}

// TRF-072B — the preview answers what the receiving account would get and the rate used,
// is refused as recording would be, and writes and publishes nothing.
#[tokio::test]
async fn trf_072b_a_cash_transfer_is_previewed_and_nothing_written() {
    let ctx = build_ctx().await;
    let (from, to) = cash_accounts(&ctx, "USD").await;
    let missing = ctx
        .transfer
        .preview_cash_transfer(&from, &to, cash_entry("2024-03-01", micro(300), None))
        .await
        .unwrap_err();
    assert!(matches!(
        missing,
        TransferError::Account(AccountError::TransferRateMissing { .. })
    ));
    ctx.currency_service
        .record_currency_rate(
            "EUR".to_string(),
            "USD".to_string(),
            day("2024-02-20"),
            1_100_000,
        )
        .await
        .unwrap();
    let mut events = ctx.bus.subscribe();

    let stored = ctx
        .transfer
        .preview_cash_transfer(&from, &to, cash_entry("2024-03-01", micro(300), None))
        .await
        .unwrap();
    assert_eq!(
        (stored.amount_received_micros, stored.exchange_rate),
        (micro(330), 1_100_000)
    );
    let given = ctx
        .transfer
        .preview_cash_transfer(&from, &to, cash_entry("2024-03-01", 7, Some(1_500_000)))
        .await
        .unwrap();
    assert_eq!(
        (given.amount_received_micros, given.exchange_rate),
        (10, 1_500_000),
        "rounded down"
    );

    let short = ctx
        .transfer
        .preview_cash_transfer(&from, &to, cash_entry("2024-03-01", micro(10_001), None))
        .await
        .unwrap_err();
    assert!(matches!(
        short,
        TransferError::Account(AccountError::InsufficientCash { current_balance_micros, .. })
            if current_balance_micros == micro(10_000)
    ));
    let same = ctx
        .transfer
        .preview_cash_transfer(&from, &from, cash_entry("2024-03-01", micro(1), None))
        .await
        .unwrap_err();
    assert!(matches!(
        same,
        TransferError::Account(AccountError::TransferToSameAccount)
    ));
    assert!(events.drain().is_empty(), "nothing is published");
    assert_eq!(journal_of(&ctx, &from).await.len(), 1, "nothing is written");
    assert_eq!(journal_of(&ctx, &to).await.len(), 1, "nothing is written");
}

// TRF-072B / TRF-074 — a correction is previewed on the history without the transfer, and
// is refused as correcting would be; the transfer stays as it was.
#[tokio::test]
async fn trf_072b_a_correction_is_previewed_on_the_history_without_it() {
    let ctx = build_ctx().await;
    let (from, to, asset) = seed(&ctx, "EUR").await;
    let sides = ctx
        .transfer
        .record_cash_transfer(&from, &to, cash_entry("2024-03-01", micro(300), None))
        .await
        .unwrap();
    let transfer_id = sides[0].transfer_id.clone().unwrap();
    let of_an_asset = ctx
        .transfer
        .record_transfer(&from, &to, asset, figures(micro(4), micro(4), None))
        .await
        .unwrap();
    let mut events = ctx.bus.subscribe();

    // 500 bought, 300 sent: 9 200 left, and 9 500 once the transfer is set aside.
    let whole = ctx
        .transfer
        .preview_cash_transfer_correction(
            &transfer_id,
            cash_entry("2024-03-01", micro(9_500), None),
        )
        .await
        .unwrap();
    assert_eq!(
        (whole.amount_received_micros, whole.exchange_rate),
        (micro(9_500), micro(1))
    );
    let as_new = ctx
        .transfer
        .preview_cash_transfer(&from, &to, cash_entry("2024-03-01", micro(9_500), None))
        .await
        .unwrap_err();
    assert!(matches!(
        as_new,
        TransferError::Account(AccountError::InsufficientCash { .. })
    ));
    let short = ctx
        .transfer
        .preview_cash_transfer_correction(
            &transfer_id,
            cash_entry("2024-03-01", micro(9_501), None),
        )
        .await
        .unwrap_err();
    assert!(matches!(
        short,
        TransferError::Account(AccountError::InsufficientCash { current_balance_micros, .. })
            if current_balance_micros == micro(9_500)
    ));
    assert!(events.drain().is_empty(), "nothing is published");
    // The receiving account spends what it received: a lower amount would leave it short.
    ctx.cash
        .record_withdrawal(
            &to,
            EntryDate::on_the_day(day("2024-03-02")),
            micro(10_200),
            None,
        )
        .await
        .unwrap();
    let mut events = ctx.bus.subscribe();
    let lowered = ctx
        .transfer
        .preview_cash_transfer_correction(&transfer_id, cash_entry("2024-03-01", micro(100), None))
        .await
        .unwrap_err();
    assert!(matches!(
        lowered,
        TransferError::Account(AccountError::InsufficientCash { current_balance_micros, .. })
            if current_balance_micros == micro(10_100)
    ));
    let unknown = ctx
        .transfer
        .preview_cash_transfer_correction("nothing", cash_entry("2024-03-01", micro(1), None))
        .await
        .unwrap_err();
    assert!(matches!(
        unknown,
        TransferError::Account(AccountError::TransferNotFound)
    ));
    let refused = ctx
        .transfer
        .preview_cash_transfer_correction(
            of_an_asset[0].transfer_id.as_deref().unwrap(),
            cash_entry("2024-03-01", micro(1), None),
        )
        .await
        .unwrap_err();
    assert!(matches!(
        refused,
        TransferError::Account(AccountError::TransferNotFound)
    ));

    assert!(events.drain().is_empty(), "nothing is published");
    let read = ctx.transfer.get_transfer(&transfer_id).await.unwrap();
    assert_eq!(
        read.quantity_sent,
        micro(300),
        "the transfer stays as it was"
    );
    assert_eq!(cash(&ctx, &from).await, micro(9_200));
}

// TRF-070 — a cash transfer moves no cost: a later write in the sending account re-costs
// its transfers of assets (TRF-025), never a cash transfer's sides.
#[tokio::test]
async fn trf_070_a_later_write_leaves_a_cash_transfers_sides_as_they_are() {
    let ctx = build_ctx().await;
    let (from, to, asset) = seed(&ctx, "EUR").await;
    let sides = ctx
        .transfer
        .record_cash_transfer(&from, &to, cash_entry("2024-03-01", micro(300), None))
        .await
        .unwrap();

    ctx.transfer
        .record_transfer(&from, &to, asset.clone(), figures(micro(4), micro(4), None))
        .await
        .unwrap();
    ctx.trade
        .buy_holding(
            &from,
            TradeFigures {
                asset_id: asset.clone(),
                date: EntryDate::on_the_day(day("2024-01-20")),
                quantity: folioneer_lib::shared::domain::quantity::from_surface(micro(10)),
                unit_price: micro(70),
                exchange_rate: Some(micro(1)),
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .unwrap();

    for (account_id, kind) in [
        (&from, TransactionType::TransferOut),
        (&to, TransactionType::TransferIn),
    ] {
        let stored = journal_of(&ctx, account_id).await;
        let side = stored
            .iter()
            .find(|t| t.transaction_type == kind && t.asset_id == "system-cash-eur")
            .expect("the cash side");
        let recorded = part(&sides, kind);
        assert_eq!(
            (side.quantity, side.total_amount, side.unit_price),
            (
                recorded.quantity,
                recorded.total_amount,
                recorded.unit_price
            )
        );
        assert!(side.carried_lots.is_empty());
    }
}
