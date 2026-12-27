//! Integration tests for the CSV import preview (IMP spec): a broker's export read through an
//! import mapper, each row matched to an asset and judged as manual entry would judge it.
//!
//! Exercises the full stack through the public `folioneer_lib` API:
//! `CsvImportUseCase` → `AccountImportService` / `AccountService` / `AssetService` → real
//! in-memory SQLite. No mocks — per test-rules.md Tier 3 constraint. The two fixtures are
//! invented data in the shape of a French broker's export and of an English one.

#[path = "common/day.rs"]
mod day;

use day::day;
use folioneer_lib::context::account::CorrectionTerms;
use folioneer_lib::context::account::EntryDate;
use folioneer_lib::context::account::TransferTerms;
use folioneer_lib::context::account::{
    AccountError, AccountService, CashTransferFigures, RecordingOp, RecordingStep,
    SqliteAccountRepository, SqliteHoldingRepository, SqliteTransactionRepository, TradeOp,
    WriteOffReason,
};
use folioneer_lib::context::account::{Transaction, TransactionType};
use folioneer_lib::context::account_import::{
    built_in_presets, AccountImportError, AccountImportService, AssetMatch, DateFormat,
    DecimalMark, Encoding, FsImportMapperStore, ImportMapperDraft, MappedColumns,
    MapperFileProblem, MapperInfo, OperationLabel, OperationType, ReadingChoices, RowRejection,
    Separator, SqliteMapperChoiceRepository,
};
use folioneer_lib::context::asset::{
    AssetClass, AssetService, CreateAssetDTO, SqliteAssetCategoryRepository,
    SqliteAssetPriceRepository, SqliteAssetRepository, SYSTEM_CATEGORY_ID,
};
use folioneer_lib::context::profile::{ProfileService, SqliteProfileRepository};
use folioneer_lib::core::cash::is_cash_asset;
use folioneer_lib::core::event_bus::Event;
use folioneer_lib::core::SideEffectEventBus;
use folioneer_lib::shared::infrastructure::container::ProfilesFromService;
use folioneer_lib::shared::infrastructure::uow::SqliteTransactionManager;
use folioneer_lib::use_cases::files::csv_import::{
    CsvImportError, CsvImportTask, CsvImportUseCase, ImportPreview, PreviewCounts, RowReason,
    RowStatus,
};
use folioneer_lib::use_cases::transaction::cash::CashUseCase;
use folioneer_lib::use_cases::transaction::correction::CorrectionUseCase;
use folioneer_lib::use_cases::transaction::trade::TradeFigures;
use folioneer_lib::use_cases::transaction::trade::TradeUseCase;
use std::io::Write;
use std::sync::Arc;
use tempfile::NamedTempFile;

fn micro(v: i64) -> i64 {
    v * 1_000_000
}

struct Ctx {
    import: CsvImportUseCase,
    mappers: Arc<AccountImportService>,
    mappers_dir: tempfile::TempDir,
    recording: CorrectionUseCase,
    trade: TradeUseCase,
    cash: CashUseCase,
    account_service: Arc<AccountService>,
    asset_service: Arc<AssetService>,
    bus: Arc<SideEffectEventBus>,
    pool: sqlx::SqlitePool,
    profiles: Arc<ProfileService>,
}

async fn build_ctx() -> Ctx {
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
    let profiles = Arc::new(ProfileService::new(Box::new(SqliteProfileRepository::new(
        pool.clone(),
    ))));
    let account_service = Arc::new(
        AccountService::new(
            Box::new(SqliteAccountRepository::new(pool.clone())),
            Box::new(SqliteHoldingRepository::new(pool.clone())),
            Box::new(SqliteTransactionRepository::new(pool.clone())),
        )
        .with_event_bus(Arc::clone(&bus))
        .with_profiles(Arc::new(ProfilesFromService(Arc::clone(&profiles)))),
    );
    let asset_service = Arc::new(
        AssetService::new(
            Box::new(SqliteAssetRepository::new(pool.clone())),
            Box::new(SqliteAssetCategoryRepository::new(pool.clone())),
            Box::new(SqliteAssetPriceRepository::new(pool.clone())),
        )
        .with_event_bus(Arc::clone(&bus)),
    );
    let mappers_dir = tempfile::tempdir().expect("mappers folder");
    let mappers = Arc::new(AccountImportService::new(
        Box::new(FsImportMapperStore::new(
            mappers_dir.path().join("import-mappers"),
        )),
        Box::new(SqliteMapperChoiceRepository::new(pool.clone())),
    ));
    Ctx {
        import: CsvImportUseCase::new(
            Arc::clone(&mappers),
            account_service.clone(),
            asset_service.clone(),
            Arc::new(SqliteTransactionManager::new(pool.clone())),
        ),
        mappers,
        profiles,
        mappers_dir,
        trade: TradeUseCase::new(account_service.clone(), asset_service.clone()),
        recording: CorrectionUseCase::new(account_service.clone(), asset_service.clone()),
        cash: CashUseCase::new(account_service.clone(), asset_service.clone()),
        account_service,
        asset_service,
        bus,
        pool,
    }
}

async fn asset(
    ctx: &Ctx,
    name: &str,
    reference: &str,
    isin: Option<&str>,
    currency: &str,
) -> String {
    ctx.asset_service
        .create_asset(CreateAssetDTO {
            kind: None,
            name: name.to_string(),
            reference: reference.to_string(),
            isin: isin.map(str::to_string),
            class: AssetClass::Stocks,
            currency: currency.to_string(),
            risk_level: 3,
            category_id: SYSTEM_CATEGORY_ID.to_string(),
            exchange: None,
            interest_bearing: false,
        })
        .await
        .expect("asset")
        .id
}

/// An EUR account, funded with `cash` on 2024-01-01 when it is not zero.
async fn account(ctx: &Ctx, cash: i64) -> String {
    let account = ctx
        .account_service
        .create("PEA".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .expect("account");
    if cash > 0 {
        ctx.cash
            .record_deposit(
                &account.id,
                EntryDate::on_the_day(day("2024-01-01")),
                cash,
                None,
            )
            .await
            .expect("deposit");
    }
    account.id
}

fn labels(pairs: &[(&str, OperationType)]) -> Vec<OperationLabel> {
    pairs
        .iter()
        .map(|(label, transaction_type)| OperationLabel {
            label: (*label).to_string(),
            transaction_type: *transaction_type,
        })
        .collect()
}

fn header(name: &str) -> Option<String> {
    Some(name.to_string())
}

/// The French broker's mapper: `;`, Windows-1252, decimal dot, day/month/year, no ISIN.
/// "Vente Comptant" is a plausible sale label, not one read in a real export.
fn french_mapper() -> ImportMapperDraft {
    ImportMapperDraft {
        info: MapperInfo {
            provider: "Courtier".to_string(),
        },
        separator: Separator::Semicolon,
        decimal_mark: DecimalMark::Dot,
        date_format: DateFormat::DayMonthYear,
        encoding: Encoding::Windows1252,
        columns: MappedColumns {
            date: "Date".to_string(),
            operation: "Opération".to_string(),
            isin: None,
            reference: None,
            name: header("libellé"),
            quantity: header("Qté"),
            unit_price: header("Prix d'éxé"),
            gross_amount: header("Montant brut"),
            fees: header("Courtage/Prélèvement"),
            net_amount: header("Montant net"),
            currency: header("Devise"),
        },
        operation_types: labels(&[
            ("Achat Comptant", OperationType::Purchase),
            ("Vente Comptant", OperationType::Sale),
            (
                "Encaissement coupons intérêt/dividende",
                OperationType::Dividend,
            ),
            ("TAXE TRANSAC FINAN", OperationType::TradeTax),
            (
                "OST de création de coupons - Détachement coupon optionnel",
                OperationType::NotImported,
            ),
        ]),
        asset_matches: Vec::new(),
    }
}

/// The English broker's mapper: `,`, UTF-8, decimal dot, year-month-day, ISIN and ticker.
fn english_mapper() -> ImportMapperDraft {
    ImportMapperDraft {
        info: MapperInfo {
            provider: "Broker".to_string(),
        },
        separator: Separator::Comma,
        decimal_mark: DecimalMark::Dot,
        date_format: DateFormat::YearMonthDay,
        encoding: Encoding::Utf8,
        columns: MappedColumns {
            date: "Date".to_string(),
            operation: "Type".to_string(),
            isin: header("ISIN"),
            reference: header("Ticker"),
            name: header("Name"),
            quantity: header("Quantity"),
            unit_price: header("Price"),
            gross_amount: header("Amount"),
            fees: header("Commission"),
            net_amount: None,
            currency: header("Currency"),
        },
        operation_types: labels(&[
            ("Deposit", OperationType::Deposit),
            ("Withdrawal", OperationType::Withdrawal),
            ("Buy", OperationType::Purchase),
            ("Sell", OperationType::Sale),
            ("Dividend", OperationType::Dividend),
        ]),
        asset_matches: Vec::new(),
    }
}

fn fixture(name: &str) -> String {
    std::fs::read_to_string(format!(
        "{}/tests/fixtures/import/{name}",
        env!("CARGO_MANIFEST_DIR")
    ))
    .expect("fixture")
}

/// `text` written to a temporary file; with `latin`, as the French broker writes it: Latin-1,
/// each line ended by CRLF.
fn file_of(text: &str, latin: bool) -> NamedTempFile {
    let mut file = NamedTempFile::new().expect("temp file");
    let bytes: Vec<u8> = if latin {
        text.replace("\r\n", "\n")
            .replace('\n', "\r\n")
            .chars()
            .map(|c| u8::try_from(u32::from(c)).expect("latin-1"))
            .collect()
    } else {
        text.as_bytes().to_vec()
    };
    file.write_all(&bytes).expect("write");
    file
}

/// `text` in a temporary file, as `file_of` writes it, picked by the user.
async fn picked(ctx: &Ctx, text: &str, latin: bool) -> NamedTempFile {
    let file = file_of(text, latin);
    ctx.import.allow_file(file.path()).await.expect("picked");
    file
}

async fn preview(
    ctx: &Ctx,
    account_id: &str,
    file: &NamedTempFile,
    mapper: &ImportMapperDraft,
) -> ImportPreview {
    ctx.import
        .preview_import(account_id, path(file), None, mapper)
        .await
        .expect("preview")
}

fn path(file: &NamedTempFile) -> &str {
    file.path().to_str().expect("path")
}

fn status(preview: &ImportPreview, line: u32) -> &RowStatus {
    &preview
        .rows
        .iter()
        .find(|row| row.line == line)
        .expect("line")
        .status
}

/// The French fixture's portfolio: two assets named as the export names them, accents and
/// case aside.
async fn french_portfolio(ctx: &Ctx) -> (String, String, String) {
    let acme = asset(ctx, "Acme Monde", "ACM", None, "EUR").await;
    let beta = asset(ctx, "Bêta Énergie", "BET", None, "EUR").await;
    (account(ctx, micro(1_000)).await, acme, beta)
}

// IMP-010 / IMP-011 / IMP-030 / IMP-032 / IMP-034 — the French export, in Latin-1, read
// through its mapper: each row ready, joined, not imported or unknown, names matched with
// case and accents ignored, the trade tax in its purchase's fees.
#[tokio::test]
async fn imp_030_the_preview_judges_every_row_of_a_french_export() {
    let ctx = build_ctx().await;
    let (account_id, acme, beta) = french_portfolio(&ctx).await;
    let file = picked(&ctx, &fixture("french_broker.csv"), true).await;
    let read = ctx
        .import
        .read_import_file(&account_id, path(&file), &ReadingChoices::default())
        .await
        .expect("read");
    assert_eq!(read.encoding, Encoding::Windows1252);
    assert_eq!(read.separator, Separator::Semicolon);
    assert_eq!(read.decimal_mark, DecimalMark::Dot);
    assert_eq!(read.columns.first().map(String::as_str), Some("libellé"));
    let preview = preview(&ctx, &account_id, &file, &french_mapper()).await;
    assert!(matches!(
        status(&preview, 2),
        RowStatus::Ready { asset_id: Some(id), funding: None, operation }
            if *id == acme
                && matches!(operation.figures, folioneer_lib::context::account_import::RowFigures::Purchase { fees, .. } if fees == 2_330_000)
    ));
    assert!(matches!(
        status(&preview, 3),
        RowStatus::JoinedTradeTax { purchase_line: 2, operation } if operation.date == "2024-01-03"
    ));
    assert!(
        matches!(status(&preview, 4), RowStatus::Ready { asset_id: Some(id), .. } if *id == beta)
    );
    assert!(matches!(status(&preview, 5), RowStatus::Ready { .. }));
    assert!(matches!(status(&preview, 6), RowStatus::Ready { .. }));
    assert!(matches!(status(&preview, 7), RowStatus::NotImported { .. }));
    assert!(matches!(
        status(&preview, 8),
        RowStatus::UnknownAsset { asset, .. } if asset.name.as_deref() == Some("INCONNUE SA")
    ));
    assert_eq!(
        preview.counts,
        PreviewCounts {
            ready: 4,
            rejected: 0,
            unknown_asset: 1,
            already_recorded: 0,
            not_imported: 1,
        }
    );
    // IMP-030 — each row shows its total as manual entry computes it, or none without figures.
    let amount = |line: u32| {
        preview
            .rows
            .iter()
            .find(|row| row.line == line)
            .and_then(|row| row.amount)
    };
    assert_eq!(amount(2), Some(127_330_000), "125 + 1.95 + the joined 0.38");
    assert_eq!(amount(3), Some(380_000));
    assert_eq!(amount(5), Some(38_000_000), "39 less the 1 of fees");
    // IMP-067 — the unknown asset with its rows, the assets to match it to, no deposit needed.
    assert_eq!(preview.unknown_assets.len(), 1);
    assert_eq!(preview.unknown_assets[0].read, "INCONNUE SA");
    assert_eq!(preview.unknown_assets[0].lines, vec![8]);
    assert_eq!(
        preview.deposits.ready_without,
        preview.counts.ready - preview.deposits.count
    );
    assert!(!preview.all_recorded);
    let names: Vec<&str> = preview
        .matchable_assets
        .iter()
        .map(|asset| asset.name.as_str())
        .collect();
    assert!(names.contains(&"Acme Monde"), "{names:?}");
    assert_eq!(amount(7), None);
    assert!(
        amount(8).is_some(),
        "an unknown asset's row shows its amount"
    );
    assert!(matches!(
        status(&preview, 7),
        RowStatus::NotImported { date: Some(_), .. }
    ));
}

/// The English portfolio, its ten Acme sent to an account since archived, "Old".
async fn acme_gone_to_an_archived_account(ctx: &Ctx) -> String {
    let account_id = english_portfolio(ctx).await;
    let service = &ctx.account_service;
    let assets = ctx.asset_service.get_all_assets().await.expect("assets");
    let acme = assets
        .iter()
        .find(|asset| asset.reference == "ACM")
        .expect("Acme")
        .id
        .clone();
    let units = folioneer_lib::shared::domain::quantity::from_surface(micro(10));
    let old = service
        .create("Old".into(), String::new(), "EUR".into(), false)
        .await
        .expect("account")
        .id;
    service
        .open_holding(
            &account_id,
            acme.clone(),
            EntryDate::on_the_day(day("2024-01-02")),
            units,
            micro(500),
            1_000_000,
        )
        .await
        .expect("opening balance");
    service
        .record_transfer(
            &account_id,
            &old,
            acme.clone(),
            TransferTerms {
                date: EntryDate::on_the_day(day("2024-06-01")),
                quantity_sent: units,
                quantity_received: units,
                exchange_rate: micro(1),
                note: None,
            },
        )
        .await
        .expect("transfer");
    service
        .record_write_off(
            &old,
            acme,
            EntryDate::on_the_day(day("2024-06-02")),
            units,
            WriteOffReason::Other,
            None,
        )
        .await
        .expect("write-off");
    service.archive(&old).await.expect("archived");
    account_id
}

/// The lines refused by the account, each with its refusal.
fn refusals(preview: &ImportPreview) -> Vec<(u32, &AccountError)> {
    preview
        .rows
        .iter()
        .filter_map(|row| match &row.status {
            RowStatus::Rejected {
                reason: RowReason::ManualEntry { refusal },
                ..
            } => Some((row.line, refusal)),
            _ => None,
        })
        .collect()
}

// IMP-035 / ACC-061B — a purchase that would move the cost of shares gone to an account since
// archived is rejected alone, by the preview as by the import; the other rows are recorded.
#[tokio::test]
async fn imp_035_a_cost_moved_in_an_archived_account_rejects_its_row_alone() {
    let ctx = build_ctx().await;
    let account_id = acme_gone_to_an_archived_account(&ctx).await;
    let before = transactions(&ctx, &account_id).await.len();
    let text = format!(
        "{HEADER}2024-02-01,Deposit,,,,,,2000.00,,EUR\n\
         2024-03-01,Buy,FR0000000010,ACM,,10,90.00,900.00,,EUR\n\
         2024-03-01,Buy,FR0000000002,BTP,,1,50.00,50.00,,EUR\n\
         2024-03-02,Buy,FR0000000010,ACM,,1,90.00,90.00,,EUR\n\
         2024-07-01,Buy,FR0000000010,ACM,,2,80.00,160.00,,EUR\n"
    );
    let file = picked(&ctx, &text, false).await;
    let previewed = preview(&ctx, &account_id, &file, &english_mapper()).await;
    let confirmed = confirm(&ctx, &account_id, &file, &english_mapper(), true).await;
    for (step, answer) in [("preview", &previewed), ("import", &confirmed)] {
        let refused = refusals(answer);
        assert!(
            matches!(
                refused.as_slice(),
                [
                    (3, AccountError::ArchivedAccount { account_name: first, .. }),
                    (5, AccountError::ArchivedAccount { account_name: second, .. }),
                ] if first == "Old" && second == "Old"
            ),
            "{step}: {refused:?}"
        );
    }
    let recorded = transactions(&ctx, &account_id).await;
    assert_eq!(recorded.len(), before + 3);
    assert!(recorded
        .iter()
        .all(|tx| tx.date != day("2024-03-02") && tx.total_amount != micro(900)));
}

// IMP-035 / IMP-038 — a purchase the account can take only with a deposit, and that would then
// move an archived account's cost, leaves the preview usable: without the deposits it is
// refused for its cash.
#[tokio::test]
async fn imp_038_a_purchase_rejected_for_its_deposit_leaves_the_preview_usable() {
    let ctx = build_ctx().await;
    let account_id = acme_gone_to_an_archived_account(&ctx).await;
    let text = format!(
        "{HEADER}2024-03-01,Buy,FR0000000010,ACM,,10,90.00,900.00,,EUR\n\
         2024-03-02,Deposit,,,,,,20.00,,EUR\n"
    );
    let file = picked(&ctx, &text, false).await;
    let previewed = preview(&ctx, &account_id, &file, &english_mapper()).await;
    assert!(matches!(
        refusals(&previewed).as_slice(),
        [(2, AccountError::ArchivedAccount { .. })]
    ));
    assert_eq!(previewed.counts.ready, 1);
    let confirmed = confirm(&ctx, &account_id, &file, &english_mapper(), false).await;
    assert!(matches!(
        refusals(&confirmed).as_slice(),
        [(2, AccountError::InsufficientCash { .. })]
    ));
    assert_eq!(confirmed.counts.ready, 1);
}

// IMP-035A — a sale that funds, the same day, a purchase the account refuses is recorded: the
// purchase is the one rejected, its cost being what an archived account can't take.
#[tokio::test]
async fn imp_035a_a_sale_is_not_rejected_for_the_purchase_it_funds() {
    let ctx = build_ctx().await;
    let account_id = acme_gone_to_an_archived_account(&ctx).await;
    let beta = ctx.asset_service.get_all_assets().await.expect("assets");
    let beta = beta
        .iter()
        .find(|asset| asset.reference == "BTP")
        .expect("Beta");
    ctx.account_service
        .open_holding(
            &account_id,
            beta.id.clone(),
            EntryDate::on_the_day(day("2024-01-02")),
            folioneer_lib::shared::domain::quantity::from_surface(micro(10)),
            micro(500),
            1_000_000,
        )
        .await
        .expect("opening balance");
    let text = format!(
        "{HEADER}2024-03-01,Buy,FR0000000010,ACM,,10,90.00,900.00,,EUR\n\
         2024-03-01,Sell,FR0000000002,BTP,,10,100.00,1000.00,,EUR\n"
    );
    let file = picked(&ctx, &text, false).await;
    let confirmed = confirm(&ctx, &account_id, &file, &english_mapper(), false).await;
    let refused = refusals(&confirmed);
    assert!(
        matches!(
            refused.as_slice(),
            [(2, AccountError::ArchivedAccount { .. })]
        ),
        "{refused:?}"
    );
    assert_eq!(confirmed.counts.ready, 1);
}

// IMP-035 — a failed read is no row's fault: the recordings are refused whole.
#[tokio::test]
async fn imp_035_a_failed_read_refuses_the_recordings_whole() {
    let ctx = build_ctx().await;
    let account_id = acme_gone_to_an_archived_account(&ctx).await;
    let service = &ctx.account_service;
    let account = service
        .account_to_record_in(&account_id)
        .await
        .expect("account");
    let acme = account
        .transactions
        .first()
        .expect("the opening balance")
        .asset_id
        .clone();
    let purchase = RecordingStep {
        op: RecordingOp::Buy(TradeOp {
            asset_id: acme,
            date: EntryDate::on_the_day(day("2024-03-01")),
            quantity: folioneer_lib::shared::domain::quantity::from_surface(micro(10)),
            unit_price: micro(90),
            exchange_rate: micro(1),
            fees: 0,
            total_amount: None,
            note: None,
        }),
        needs_held: false,
    };
    ctx.pool.close().await;
    let answer = service.prepare_recordings(account, &[purchase], true).await;
    assert!(matches!(answer.err(), Some(AccountError::DatabaseError)));
}

// IMP-035 / TRX-020 — a sale that takes the holding's realized total past the largest amount is
// rejected alone, though each of its own figures is within it.
#[tokio::test]
async fn imp_035_a_figure_past_the_limit_rejects_its_row_alone() {
    let ctx = build_ctx().await;
    let account_id = english_portfolio(&ctx).await;
    let text = format!(
        "{HEADER}2024-02-01,Deposit,,,,,,100.00,,EUR\n\
         2024-02-02,Buy,FR0000000010,ACM,,10,1.00,10.00,,EUR\n\
         2024-02-03,Sell,FR0000000010,ACM,,1,900000000000.00,900000000000.00,,EUR\n\
         2024-02-05,Sell,FR0000000010,ACM,,1,900000000000.00,900000000000.00,,EUR\n\
         2024-02-06,Sell,FR0000000010,ACM,,1,5.00,5.00,,EUR\n"
    );
    let file = picked(&ctx, &text, false).await;
    let previewed = preview(&ctx, &account_id, &file, &english_mapper()).await;
    let confirmed = confirm(&ctx, &account_id, &file, &english_mapper(), true).await;
    for (step, answer) in [("preview", &previewed), ("import", &confirmed)] {
        let refused = refusals(answer);
        assert!(
            matches!(refused.as_slice(), [(5, AccountError::AmountOutOfRange)]),
            "{step}: {refused:?}"
        );
        assert_eq!(answer.counts.ready, 4, "{step}");
    }
    assert_eq!(transactions(&ctx, &account_id).await.len(), 4);
}

// IMP-S19 — a deposit whose quantity and price columns hold a dash is recorded.
#[tokio::test]
async fn imp_s19_a_dash_where_a_deposit_has_nothing_to_say() {
    let ctx = build_ctx().await;
    let bank = account(&ctx, micro(100)).await;
    let text = format!("{HEADER}2024-03-01,Deposit,,,,-,-,500.00,,EUR\n");
    let file = picked(&ctx, &text, false).await;
    let confirmed = confirm(&ctx, &bank, &file, &english_mapper(), false).await;
    assert!(matches!(status(&confirmed, 2), RowStatus::Ready { .. }));
    assert_eq!(cash_of(&ctx, &bank).await, micro(600));
}

// IMP-S20 — a purchase whose quantity does not read is rejected, naming its column.
#[tokio::test]
async fn imp_s20_a_purchase_whose_quantity_does_not_read() {
    let ctx = build_ctx().await;
    let account_id = english_portfolio(&ctx).await;
    let text = format!("{HEADER}2024-03-01,Buy,FR0000000010,ACM,,N/A,10.00,100.00,,EUR\n");
    let file = picked(&ctx, &text, false).await;
    let confirmed = confirm(&ctx, &account_id, &file, &english_mapper(), true).await;
    assert!(matches!(
        status(&confirmed, 2),
        RowStatus::Rejected {
            reason: RowReason::Unread {
                rejection: RowRejection::FigureUnreadable { column }
            },
            ..
        } if column == "Quantity"
    ));
    assert!(transactions(&ctx, &account_id).await.is_empty());
}

// IMP-S21 — a row whose label is not imported stays so, whatever its amount and its date hold.
#[tokio::test]
async fn imp_s21_a_line_left_to_record_by_hand() {
    let ctx = build_ctx().await;
    let account_id = english_portfolio(&ctx).await;
    let mut mapper = english_mapper();
    mapper
        .operation_types
        .extend(labels(&[("Merger", OperationType::NotImported)]));
    let text = format!("{HEADER}see notice,Merger,FR0000000010,ACM,,,,see notice,,EUR\n");
    let file = picked(&ctx, &text, false).await;
    let shown = preview(&ctx, &account_id, &file, &mapper).await;
    assert!(matches!(
        status(&shown, 2),
        RowStatus::NotImported { label, date: None, .. } if label == "Merger"
    ));
}

// IMP-037 — a trade tax in another currency than the account's is rejected as any other row,
// in the preview and in the import, and the purchase is recorded without it.
#[tokio::test]
async fn imp_037_a_trade_tax_in_another_currency_is_rejected() {
    let ctx = build_ctx().await;
    let (account_id, ..) = french_portfolio(&ctx).await;
    let text = concat!(
        "libellé;Opération;Date;Qté;Prix d'éxé;Montant brut;Courtage/Prélèvement;Montant net;Devise;\n",
        "ACME MONDE;Achat Comptant;03/01/2024;10;12.5;-125.0;1.95;-126.95;EUR;\n",
        "ACME MONDE;TAXE TRANSAC FINAN;03/01/2024;10;;;;-0.36;USD;\n",
    );
    let file = picked(&ctx, text, true).await;
    let mapper = french_mapper();
    let previewed = preview(&ctx, &account_id, &file, &mapper).await;
    let confirmed = confirm(&ctx, &account_id, &file, &mapper, false).await;
    for read in [&previewed, &confirmed] {
        assert!(matches!(
            status(read, 3),
            RowStatus::Rejected {
                reason: RowReason::OtherCurrency,
                ..
            }
        ));
    }
    let recorded = transactions(&ctx, &account_id).await;
    let fees: Vec<i64> = recorded
        .iter()
        .filter(|t| t.transaction_type == TransactionType::Purchase)
        .map(|t| t.fees)
        .collect();
    assert_eq!(fees, [1_950_000]);
}

// IMP-017 / IMP-036 — previewing writes nothing; a row the account already holds, its
// trade tax in its fees, is already recorded, and the rows after it are judged with it.
#[tokio::test]
async fn imp_036_a_row_already_recorded_is_shown_so() {
    let ctx = build_ctx().await;
    let (account_id, acme, _) = french_portfolio(&ctx).await;
    let file = picked(&ctx, &fixture("french_broker.csv"), true).await;
    let before = ctx
        .account_service
        .get_all_transactions_for_account(&account_id)
        .await
        .expect("transactions")
        .len();
    preview(&ctx, &account_id, &file, &french_mapper()).await;
    let after = ctx
        .account_service
        .get_all_transactions_for_account(&account_id)
        .await
        .expect("transactions")
        .len();
    assert_eq!(before, after, "IMP-017: the preview writes nothing");
    ctx.trade
        .buy_holding(
            &account_id,
            TradeFigures {
                asset_id: acme.clone(),
                date: EntryDate::on_the_day(day("2024-01-03")),
                quantity: folioneer_lib::shared::domain::quantity::from_surface(micro(10)),
                unit_price: 12_500_000,
                exchange_rate: Some(micro(1)),
                fees: 2_330_000,
                total_amount: None,
                note: None,
            },
        )
        .await
        .expect("buy");
    let preview = preview(&ctx, &account_id, &file, &french_mapper()).await;
    assert!(matches!(
        status(&preview, 2),
        RowStatus::AlreadyRecorded { .. }
    ));
    assert!(matches!(status(&preview, 5), RowStatus::Ready { .. }));
    assert_eq!(preview.counts.already_recorded, 1);
    assert_eq!(preview.counts.ready, 3);
}

// IMP-031 / IMP-035 / IMP-037 / IMP-038 — the English export: a sale above what is held, a
// withdrawal above the cash, another currency and a dividend of an asset not held are
// rejected; a purchase the cash cannot fund stays ready with the deposit it needs.
#[tokio::test]
async fn imp_035_rows_follow_the_rules_of_manual_entry() {
    let ctx = build_ctx().await;
    asset(&ctx, "Acme World", "ACM", Some("FR0000000010"), "EUR").await;
    asset(&ctx, "Beta Power", "BTP", Some("FR0000000002"), "EUR").await;
    let account_id = account(&ctx, 0).await;
    let file = picked(&ctx, &fixture("english_broker.csv"), false).await;
    let preview = preview(&ctx, &account_id, &file, &english_mapper()).await;
    assert!(matches!(
        status(&preview, 2),
        RowStatus::Ready { asset_id: None, .. }
    ));
    assert!(matches!(
        status(&preview, 3),
        RowStatus::Ready { funding: None, .. }
    ));
    assert!(
        matches!(
            status(&preview, 4),
            RowStatus::Rejected {
                reason: RowReason::ManualEntry {
                    refusal: AccountError::Oversell { .. }
                },
                operation: Some(_),
            }
        ),
        "SEL-021: {:?}",
        status(&preview, 4)
    );
    assert!(
        matches!(
            status(&preview, 5),
            RowStatus::Rejected {
                reason: RowReason::ManualEntry {
                    refusal: AccountError::InsufficientCash { .. }
                },
                ..
            }
        ),
        "CSH-031: {:?}",
        status(&preview, 5)
    );
    assert!(matches!(
        status(&preview, 6),
        RowStatus::Rejected {
            reason: RowReason::OtherCurrency,
            operation: Some(_),
        }
    ));
    assert!(matches!(
        status(&preview, 7),
        RowStatus::Rejected {
            reason: RowReason::AssetNotHeld,
            ..
        }
    ));
    assert!(
        matches!(status(&preview, 8), RowStatus::Ready { funding: Some(funding), .. } if *funding == micro(701)),
        "IMP-038: {:?}",
        status(&preview, 8)
    );
}

// IMP-032 — the ISIN is tried before the name; two assets of one name are no match; an
// archived asset is matched, and a sale of it is refused (SEL-037).
#[tokio::test]
async fn imp_032_each_row_is_matched_to_an_asset() {
    let ctx = build_ctx().await;
    let by_isin = asset(&ctx, "Acme Holding", "AH", Some("FR0000000010"), "EUR").await;
    asset(&ctx, "Acme World", "AW1", None, "EUR").await;
    asset(&ctx, "acme world", "AW2", None, "EUR").await;
    let account_id = account(&ctx, micro(10_000)).await;
    let rows = "Date,Type,ISIN,Ticker,Name,Quantity,Price,Amount,Commission,Currency\n\
                2024-02-02,Buy,FR0000000010,,Acme World,1,10,10,0,EUR\n\
                2024-02-02,Buy,,,Acme World,1,10,10,0,EUR\n\
                2024-02-03,Sell,FR0000000010,,,1,10,10,0,EUR\n";
    let file = picked(&ctx, rows, false).await;
    let preview_once = preview(&ctx, &account_id, &file, &english_mapper()).await;
    assert!(
        matches!(status(&preview_once, 2), RowStatus::Ready { asset_id: Some(id), .. } if *id == by_isin)
    );
    assert!(matches!(
        status(&preview_once, 3),
        RowStatus::UnknownAsset { .. }
    ));
    ctx.asset_service
        .archive_asset(&by_isin)
        .await
        .expect("archive");
    let archived = preview(&ctx, &account_id, &file, &english_mapper()).await;
    assert!(
        matches!(status(&archived, 2), RowStatus::Ready { .. }),
        "an archived asset is matched"
    );
    assert!(matches!(
        status(&archived, 4),
        RowStatus::Rejected {
            reason: RowReason::ManualEntry {
                refusal: AccountError::ArchivedAssetSell
            },
            ..
        }
    ));
}

// IMP-033 / IMP-033A — an unknown asset matched once takes its asset; a match made to an asset
// the portfolio lacks is refused, a saved one whose asset has not arrived is passed over.
#[tokio::test]
async fn imp_033_an_unknown_asset_is_matched_once() {
    let ctx = build_ctx().await;
    let (account_id, _, beta) = french_portfolio(&ctx).await;
    let file = picked(&ctx, &fixture("french_broker.csv"), true).await;
    let mut mapper = french_mapper();
    mapper.asset_matches = vec![AssetMatch {
        read: "inconnue sa".to_string(),
        asset_id: beta.clone(),
    }];
    let matched = preview(&ctx, &account_id, &file, &mapper).await;
    assert!(
        matches!(status(&matched, 8), RowStatus::Ready { asset_id: Some(id), .. } if *id == beta)
    );
    mapper.asset_matches = vec![AssetMatch {
        read: "INCONNUE SA".to_string(),
        asset_id: "not-an-asset".to_string(),
    }];
    let refused = ctx
        .import
        .preview_import(&account_id, path(&file), None, &mapper)
        .await;
    assert!(matches!(
        refused,
        Err(CsvImportError::UseCase(CsvImportTask::MatchedAssetNotFound { asset_id })) if asset_id == "not-an-asset"
    ));
    let saved = ctx
        .mappers
        .save_import_mapper(None, mapper.clone())
        .await
        .expect("saved");
    let waiting = ctx
        .import
        .preview_import(&account_id, path(&file), Some(&saved.id), &mapper)
        .await
        .expect("preview");
    assert!(matches!(
        status(&waiting, 8),
        RowStatus::UnknownAsset { .. }
    ));
}

// IMP-010 / IMP-020E / IMP-021 — an unknown account, a file that cannot be read or was not
// picked, a saved mapper no longer held and a mapper without its date column are refused.
#[tokio::test]
async fn imp_010_what_cannot_be_read_is_refused() {
    let ctx = build_ctx().await;
    let account_id = account(&ctx, 0).await;
    let file = picked(&ctx, &fixture("english_broker.csv"), false).await;
    let unknown = ctx
        .import
        .read_import_file("nope", path(&file), &ReadingChoices::default())
        .await;
    assert!(
        matches!(unknown, Err(CsvImportError::Account(AccountError::AccountNotFound { account_id })) if account_id == "nope")
    );
    let missing = ctx
        .import
        .read_import_file(&account_id, "/no/such/file.csv", &ReadingChoices::default())
        .await;
    assert!(matches!(
        missing,
        Err(CsvImportError::UseCase(CsvImportTask::FileUnreadable))
    ));
    let unpicked = file_of(&fixture("english_broker.csv"), false);
    let refused = ctx
        .import
        .read_import_file(&account_id, path(&unpicked), &ReadingChoices::default())
        .await;
    assert!(
        matches!(
            refused,
            Err(CsvImportError::UseCase(CsvImportTask::FileNotPicked))
        ),
        "IMP-010: only a file the user picked is read"
    );
    let gone = ctx
        .import
        .preview_import(&account_id, path(&file), Some("gone"), &english_mapper())
        .await;
    assert!(matches!(
        gone,
        Err(CsvImportError::AccountImport(
            AccountImportError::MapperNotFound { .. }
        ))
    ));
    let mut no_date = english_mapper();
    no_date.columns.date = " ".to_string();
    let refused = ctx
        .import
        .preview_import(&account_id, path(&file), None, &no_date)
        .await;
    assert!(matches!(
        refused,
        Err(CsvImportError::AccountImport(
            AccountImportError::MapperColumnMissing
        ))
    ));
    let mut absent = english_mapper();
    absent.columns.fees = header("Fees");
    let refused = ctx
        .import
        .preview_import(&account_id, path(&file), None, &absent)
        .await;
    assert!(
        matches!(refused, Err(CsvImportError::AccountImport(AccountImportError::MappedColumnsNotInFile { columns })) if columns == ["Fees"])
    );
    let mut untyped = english_mapper();
    untyped.operation_types.retain(|label| label.label != "Buy");
    let preview = preview(&ctx, &account_id, &file, &untyped).await;
    assert!(matches!(
        status(&preview, 3),
        RowStatus::Rejected { reason: RowReason::Unread { rejection: RowRejection::OperationTypeMissing { label } }, .. }
            if label == "Buy"
    ));
}

async fn transactions(ctx: &Ctx, account_id: &str) -> Vec<Transaction> {
    ctx.account_service
        .get_all_transactions_for_account(account_id)
        .await
        .expect("transactions")
}

fn deposits(transactions: &[Transaction]) -> Vec<&Transaction> {
    transactions
        .iter()
        .filter(|t| t.transaction_type == TransactionType::Deposit)
        .collect()
}

async fn confirm(
    ctx: &Ctx,
    account_id: &str,
    file: &NamedTempFile,
    mapper: &ImportMapperDraft,
    add_deposits: bool,
) -> ImportPreview {
    ctx.import
        .confirm_import(account_id, path(file), None, mapper, add_deposits)
        .await
        .expect("confirmed")
}

/// The English fixture's portfolio: its two assets and an account with no cash.
async fn english_portfolio(ctx: &Ctx) -> String {
    asset(ctx, "Acme World", "ACM", Some("FR0000000010"), "EUR").await;
    asset(ctx, "Beta Power", "BTP", Some("FR0000000002"), "EUR").await;
    account(ctx, 0).await
}

// IMP-050 / IMP-051 — the ready rows are recorded at once, in date order, raising one
// `TransactionUpdated`; the deposit a purchase needs is added before it, on its date, marked
// as added; the rows the preview rejects are left out.
#[tokio::test]
async fn imp_050_a_confirmed_import_records_every_ready_row_at_once() {
    let ctx = build_ctx().await;
    let account_id = english_portfolio(&ctx).await;
    let file = picked(&ctx, &fixture("english_broker.csv"), false).await;
    let mut events = ctx.bus.subscribe();
    let confirmed = confirm(&ctx, &account_id, &file, &english_mapper(), true).await;
    let raised = events.drain();
    let updated = raised
        .iter()
        .filter(|event| **event == Event::TransactionUpdated)
        .count();
    assert_eq!(
        updated, 1,
        "IMP-050A: one TransactionUpdated for the whole import"
    );
    assert!(
        raised.contains(&Event::AssetUpdated),
        "IMP-050A: the Cash Asset the deposit needs was created"
    );
    assert_eq!(confirmed.counts.ready, 3);
    assert!(matches!(status(&confirmed, 4), RowStatus::Rejected { .. }));
    let recorded = transactions(&ctx, &account_id).await;
    let kinds: Vec<(TransactionType, String, bool)> = recorded
        .iter()
        .map(|t| (t.transaction_type, t.date.to_string(), t.added_deposit))
        .collect();
    assert_eq!(
        kinds,
        vec![
            (TransactionType::Deposit, "2024-02-01".to_string(), false),
            (TransactionType::Purchase, "2024-02-02".to_string(), false),
            (TransactionType::Deposit, "2024-02-07".to_string(), true),
            (TransactionType::Purchase, "2024-02-07".to_string(), false),
        ],
        "IMP-050 / IMP-051: the ready rows in date order, the added deposit before its purchase"
    );
    let added = deposits(&recorded)
        .into_iter()
        .find(|t| t.added_deposit)
        .expect("added deposit");
    assert_eq!(
        added.total_amount,
        micro(701),
        "IMP-051: the deposit the preview showed"
    );
}

const HEADER: &str = "Date,Type,ISIN,Ticker,Name,Quantity,Price,Amount,Commission,Currency\n";

// IMP-035A / IMP-038 — within one day the inflows come first: a deposit written after the
// purchase it funds funds it, so no deposit is added and the cash is not counted twice.
#[tokio::test]
async fn imp_035a_a_days_own_deposit_funds_its_purchases() {
    let ctx = build_ctx().await;
    let account_id = english_portfolio(&ctx).await;
    let rows = format!(
        "{HEADER}2024-02-01,Buy,FR0000000010,ACM,Acme World,2,100.00,200.00,1.00,EUR\n\
         2024-02-01,Deposit,,,,,,201.00,,EUR\n"
    );
    let file = picked(&ctx, &rows, false).await;
    let previewed = preview(&ctx, &account_id, &file, &english_mapper()).await;
    assert!(
        matches!(
            status(&previewed, 2),
            RowStatus::Ready { funding: None, .. }
        ),
        "IMP-038: the day's own deposit funds the purchase"
    );
    confirm(&ctx, &account_id, &file, &english_mapper(), true).await;
    let recorded = transactions(&ctx, &account_id).await;
    let kinds: Vec<(TransactionType, bool)> = recorded
        .iter()
        .map(|t| (t.transaction_type, t.added_deposit))
        .collect();
    assert_eq!(
        kinds,
        vec![
            (TransactionType::Deposit, false),
            (TransactionType::Purchase, false),
        ],
        "IMP-035A: the deposit recorded first, none added"
    );
}

// IMP-036 / IMP-053 — a sale recorded before its asset was archived is already recorded when
// the file comes again, not refused as a new sale of an archived asset (SEL-037).
#[tokio::test]
async fn imp_036_a_recorded_sale_of_an_asset_since_archived_is_already_recorded() {
    let ctx = build_ctx().await;
    let acme = asset(&ctx, "Acme World", "ACM", Some("FR0000000010"), "EUR").await;
    let account_id = account(&ctx, micro(1000)).await;
    let rows = format!(
        "{HEADER}2024-02-01,Buy,FR0000000010,ACM,Acme World,2,100.00,200.00,0,EUR\n\
         2024-02-02,Sell,FR0000000010,ACM,Acme World,2,110.00,220.00,0,EUR\n"
    );
    let file = picked(&ctx, &rows, false).await;
    confirm(&ctx, &account_id, &file, &english_mapper(), true).await;
    ctx.asset_service
        .archive_asset(&acme)
        .await
        .expect("archived");
    let again = preview(&ctx, &account_id, &file, &english_mapper()).await;
    assert!(matches!(
        status(&again, 3),
        RowStatus::AlreadyRecorded { .. }
    ));
    let new_sale =
        format!("{HEADER}2024-02-03,Sell,FR0000000010,ACM,Acme World,1,110.00,110.00,0,EUR\n");
    let later = picked(&ctx, &new_sale, false).await;
    let refused = preview(&ctx, &account_id, &later, &english_mapper()).await;
    assert!(
        matches!(
            status(&refused, 2),
            RowStatus::Rejected {
                reason: RowReason::ManualEntry {
                    refusal: AccountError::ArchivedAssetSell
                },
                ..
            }
        ),
        "SEL-037: a new sale of an archived asset stays refused"
    );
}

// IMP-036 — two such rows match two such transactions, not one; a withdrawal too.
#[tokio::test]
async fn imp_036_each_transaction_matches_one_row() {
    let ctx = build_ctx().await;
    let account_id = english_portfolio(&ctx).await;
    let rows = format!(
        "{HEADER}2024-02-01,Deposit,,,,,,50.00,,EUR\n\
         2024-02-02,Withdrawal,,,,,,10.00,,EUR\n"
    );
    let first = picked(&ctx, &rows, false).await;
    confirm(&ctx, &account_id, &first, &english_mapper(), true).await;
    let twice = format!(
        "{HEADER}2024-02-01,Deposit,,,,,,50.00,,EUR\n\
         2024-02-01,Deposit,,,,,,50.00,,EUR\n\
         2024-02-02,Withdrawal,,,,,,10.00,,EUR\n"
    );
    let later = picked(&ctx, &twice, false).await;
    let previewed = preview(&ctx, &account_id, &later, &english_mapper()).await;
    assert!(matches!(
        status(&previewed, 2),
        RowStatus::AlreadyRecorded { .. }
    ));
    assert!(matches!(status(&previewed, 3), RowStatus::Ready { .. }));
    assert!(matches!(
        status(&previewed, 4),
        RowStatus::AlreadyRecorded { .. }
    ));
}

// IMP-035A — the order runs over dates whatever the file's, a purchase and a sale of one
// asset on one day keep the file's order, and a dividend on the day of a first purchase
// comes before it and is rejected (DIV-011).
#[tokio::test]
async fn imp_035a_the_order_of_a_days_rows() {
    let ctx = build_ctx().await;
    let account_id = english_portfolio(&ctx).await;
    let rows = format!(
        "{HEADER}2024-02-03,Buy,FR0000000010,ACM,Acme World,1,100.00,100.00,0,EUR\n\
         2024-02-03,Dividend,FR0000000002,,,,,3.00,,EUR\n\
         2024-02-01,Deposit,,,,,,100.00,,EUR\n\
         2024-02-02,Buy,FR0000000002,BTP,Beta Power,1,100.00,100.00,0,EUR\n\
         2024-02-02,Sell,FR0000000002,BTP,Beta Power,1,100.00,100.00,0,EUR\n\
         2024-02-04,Dividend,FR0000000010,,,,,1.00,,EUR\n\
         2024-02-05,Buy,FR0000000002,BTP,Beta Power,1,100.00,100.00,0,EUR\n\
         2024-02-03,Dividend,FR0000000010,,,,,1.00,,EUR\n"
    );
    let file = picked(&ctx, &rows, false).await;
    let previewed = preview(&ctx, &account_id, &file, &english_mapper()).await;
    assert!(
        matches!(
            status(&previewed, 2),
            RowStatus::Ready { funding: None, .. }
        ),
        "the sale of the day before funds it, the file's order aside"
    );
    assert!(
        matches!(
            status(&previewed, 5),
            RowStatus::Ready { funding: None, .. }
        ),
        "the day's first purchase, funded by the earlier deposit"
    );
    assert!(
        matches!(status(&previewed, 3), RowStatus::Ready { .. }),
        "DIV-011: a dividend paid after the whole position was sold the day before"
    );
    assert!(
        matches!(
            status(&previewed, 9),
            RowStatus::Rejected {
                reason: RowReason::AssetNotHeld,
                ..
            }
        ),
        "IMP-035A: the dividend comes before the day's first purchase of its asset"
    );
}

// IMP-035 / DIV-011 — a dividend is judged on what the account held on its date, the
// transactions it already holds included: one paid on a position sold since is ready, one
// dated before a purchase it already holds is rejected.
#[tokio::test]
async fn imp_035_a_dividend_counts_what_was_held_on_its_date() {
    let ctx = build_ctx().await;
    let acme = asset(&ctx, "Acme World", "ACM", Some("FR0000000010"), "EUR").await;
    let beta = asset(&ctx, "Beta Power", "BTP", Some("FR0000000002"), "EUR").await;
    let account_id = account(&ctx, micro(1_000)).await;
    let trade = |asset_id: &str, date: &str| {
        (
            asset_id.to_string(),
            date.to_string(),
            folioneer_lib::shared::domain::quantity::from_surface(micro(1)),
            micro(100),
        )
    };
    for (asset_id, date, quantity, price) in
        [trade(&acme, "2024-02-01"), trade(&beta, "2024-06-01")]
    {
        ctx.trade
            .buy_holding(
                &account_id,
                TradeFigures {
                    asset_id: asset_id.clone(),
                    date: EntryDate::on_the_day(day(&date)),
                    quantity,
                    unit_price: price,
                    exchange_rate: Some(micro(1)),
                    fees: 0,
                    total_amount: None,
                    note: None,
                },
            )
            .await
            .expect("buy");
    }
    let (asset_id, date, quantity, price) = trade(&acme, "2024-05-01");
    ctx.trade
        .sell_holding(
            &account_id,
            TradeFigures {
                asset_id: asset_id.clone(),
                date: EntryDate::on_the_day(day(&date)),
                quantity,
                unit_price: price,
                exchange_rate: Some(micro(1)),
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .expect("sell");
    let rows = format!(
        "{HEADER}2024-03-01,Dividend,FR0000000010,,,,,2.00,,EUR\n\
         2024-03-01,Dividend,FR0000000002,,,,,2.00,,EUR\n"
    );
    let file = picked(&ctx, &rows, false).await;
    let previewed = preview(&ctx, &account_id, &file, &english_mapper()).await;
    assert!(
        matches!(status(&previewed, 2), RowStatus::Ready { .. }),
        "held on its date, sold since: {:?}",
        status(&previewed, 2)
    );
    assert!(
        matches!(
            status(&previewed, 3),
            RowStatus::Rejected {
                reason: RowReason::AssetNotHeld,
                ..
            }
        ),
        "held today, bought after its date: {:?}",
        status(&previewed, 3)
    );
}

// IMP-038 — the rows after a funded purchase are judged as if its deposit were added, and a
// day's own deposit leaves only what it does not cover to add.
#[tokio::test]
async fn imp_038_each_funding_counts_what_came_before() {
    let ctx = build_ctx().await;
    let account_id = english_portfolio(&ctx).await;
    let rows = format!(
        "{HEADER}2024-02-01,Buy,FR0000000010,ACM,Acme World,2,100.00,200.00,0,EUR\n\
         2024-02-01,Deposit,,,,,,50.00,,EUR\n\
         2024-02-02,Buy,FR0000000010,ACM,Acme World,1,100.00,100.00,0,EUR\n"
    );
    let file = picked(&ctx, &rows, false).await;
    let previewed = preview(&ctx, &account_id, &file, &english_mapper()).await;
    let funding = |line| match status(&previewed, line) {
        RowStatus::Ready { funding, .. } => *funding,
        other => panic!("line {line}: {other:?}"),
    };
    assert_eq!(
        funding(2),
        Some(micro(150)),
        "what the day's deposit leaves"
    );
    assert_eq!(funding(4), Some(micro(100)), "nothing left of the first");
    let confirmed = confirm(&ctx, &account_id, &file, &english_mapper(), true).await;
    assert_eq!(confirmed.counts.ready, 3);
    let recorded = transactions(&ctx, &account_id).await;
    assert_eq!(deposits(&recorded).len(), 3, "the file's and the two added");
}

/// The funding a ready row shows; panics on any other status.
fn funding_of(preview: &ImportPreview, line: u32) -> Option<i64> {
    match status(preview, line) {
        RowStatus::Ready { funding, .. } => *funding,
        other => panic!("line {line}: {other:?}"),
    }
}

// IMP-035A / CSH-082 — a day's cash is judged apart from the file's order: a sale of the day
// funds a purchase written before it, the purchase of what that sale sells included, and no
// deposit is added.
#[tokio::test]
async fn imp_035a_a_days_sale_funds_a_purchase_written_before_it() {
    let ctx = build_ctx().await;
    let account_id = english_portfolio(&ctx).await;
    let rows = format!(
        "{HEADER}2024-02-01,Deposit,,,,,,100.00,,EUR
         2024-02-01,Buy,FR0000000002,BTP,Beta Power,1,100.00,100.00,0,EUR
         2024-02-02,Buy,FR0000000010,ACM,Acme World,1,100.00,100.00,0,EUR
         2024-02-02,Sell,FR0000000002,BTP,Beta Power,1,100.00,100.00,0,EUR
         2024-02-03,Buy,FR0000000002,BTP,Beta Power,1,100.00,100.00,0,EUR
         2024-02-03,Sell,FR0000000002,BTP,Beta Power,1,100.00,100.00,0,EUR
         2024-02-03,Sell,FR0000000010,ACM,Acme World,1,100.00,100.00,0,EUR
"
    );
    let file = picked(&ctx, &rows, false).await;
    let previewed = preview(&ctx, &account_id, &file, &english_mapper()).await;
    assert_eq!(funding_of(&previewed, 4), None, "funded by the day's sale");
    assert_eq!(
        funding_of(&previewed, 6),
        None,
        "funded by the day's sales, the sale of what it buys among them"
    );
    assert!(matches!(status(&previewed, 7), RowStatus::Ready { .. }));

    let confirmed = confirm(&ctx, &account_id, &file, &english_mapper(), true).await;
    assert_eq!(confirmed.counts.ready, 7);
    let recorded = transactions(&ctx, &account_id).await;
    assert_eq!(deposits(&recorded).len(), 1, "the file's only, none added");
    let cash = ctx
        .account_service
        .get_holdings_for_account(&account_id)
        .await
        .expect("holdings")
        .into_iter()
        .find(|holding| holding.asset_id == "system-cash-eur")
        .expect("the cash")
        .quantity;
    assert_eq!(cash, micro(100), "the last day's sale of the other asset");
}

// IMP-035A / IMP-038 — a deposit is added only for what the day's credits leave uncovered,
// and a withdrawal counts the day's sale wherever the file writes it.
#[tokio::test]
async fn imp_038_a_deposit_covers_only_what_the_days_credits_leave() {
    let ctx = build_ctx().await;
    let account_id = english_portfolio(&ctx).await;
    let rows = format!(
        "{HEADER}2024-02-01,Deposit,,,,,,100.00,,EUR
         2024-02-01,Buy,FR0000000002,BTP,Beta Power,1,100.00,100.00,0,EUR
         2024-02-02,Withdrawal,,,,,,40.00,,EUR
         2024-02-02,Buy,FR0000000010,ACM,Acme World,1,150.00,150.00,0,EUR
         2024-02-02,Sell,FR0000000002,BTP,Beta Power,1,100.00,100.00,0,EUR
         2024-02-03,Withdrawal,,,,,,5.00,,EUR
"
    );
    let file = picked(&ctx, &rows, false).await;
    let previewed = preview(&ctx, &account_id, &file, &english_mapper()).await;
    assert!(
        matches!(status(&previewed, 4), RowStatus::Ready { .. }),
        "the withdrawal counts the day's sale: {:?}",
        status(&previewed, 4)
    );
    assert_eq!(
        funding_of(&previewed, 5),
        Some(micro(90)),
        "what the sale leaves after the withdrawal before it"
    );
    assert!(
        matches!(
            status(&previewed, 7),
            RowStatus::Rejected {
                reason: RowReason::ManualEntry {
                    refusal: AccountError::InsufficientCash { .. }
                },
                ..
            }
        ),
        "CSH-031: nothing is left the day after: {:?}",
        status(&previewed, 7)
    );

    // Without the deposit the purchase is refused, the day's other rows standing.
    let confirmed = confirm(&ctx, &account_id, &file, &english_mapper(), false).await;
    assert!(matches!(
        status(&confirmed, 5),
        RowStatus::Rejected {
            reason: RowReason::ManualEntry {
                refusal: AccountError::InsufficientCash { .. }
            },
            ..
        }
    ));
    assert!(matches!(status(&confirmed, 4), RowStatus::Ready { .. }));
    assert!(matches!(status(&confirmed, 7), RowStatus::Ready { .. }));
}

// CSH-082 / TRX-012 — the case of #986: a deposit entered by hand after an imported purchase
// of its day funds it when the day's sale is removed, as an import of the same rows would.
#[tokio::test]
async fn csh_082_a_deposit_entered_after_an_imported_purchase_of_its_day_funds_it() {
    let ctx = build_ctx().await;
    let account_id = english_portfolio(&ctx).await;
    let rows = format!(
        "{HEADER}2024-02-01,Deposit,,,,,,100.00,,EUR
         2024-02-01,Buy,FR0000000002,BTP,Beta Power,1,100.00,100.00,0,EUR
         2024-02-02,Sell,FR0000000002,BTP,Beta Power,1,100.00,100.00,0,EUR
         2024-02-02,Buy,FR0000000010,ACM,Acme World,1,100.00,100.00,0,EUR
"
    );
    let file = picked(&ctx, &rows, false).await;
    confirm(&ctx, &account_id, &file, &english_mapper(), true).await;
    ctx.cash
        .record_deposit(
            &account_id,
            EntryDate::on_the_day(day("2024-02-02")),
            micro(100),
            None,
        )
        .await
        .expect("deposit");
    let sale = transactions(&ctx, &account_id)
        .await
        .into_iter()
        .find(|t| t.transaction_type == TransactionType::Sell)
        .expect("the sale");

    ctx.account_service
        .cancel_transaction(&account_id, &sale.id)
        .await
        .expect("the day's deposit funds the purchase");
}

// IMP-050A — the Cash Asset already there, no `AssetUpdated` is raised.
#[tokio::test]
async fn imp_050a_no_asset_event_when_the_cash_asset_exists() {
    let ctx = build_ctx().await;
    asset(&ctx, "Acme World", "ACM", Some("FR0000000010"), "EUR").await;
    let account_id = account(&ctx, micro(1000)).await;
    let rows =
        format!("{HEADER}2024-02-01,Buy,FR0000000010,ACM,Acme World,2,100.00,200.00,0,EUR\n");
    let file = picked(&ctx, &rows, false).await;
    let mut events = ctx.bus.subscribe();
    confirm(&ctx, &account_id, &file, &english_mapper(), true).await;
    assert!(!events.drain().contains(&Event::AssetUpdated));
}

/// The file a mapper from elsewhere arrives in.
fn mapper_file(text: &str) -> NamedTempFile {
    let mut file = NamedTempFile::new().expect("temp file");
    file.write_all(text.as_bytes()).expect("written");
    file
}

fn mappers_folder(ctx: &Ctx) -> std::path::PathBuf {
    ctx.mappers_dir.path().join("import-mappers")
}

// IMP-020 / IMP-020A / IMP-025 / IMP-040 — saving writes a JSON file holding what the mapper
// is; the list is what the folder holds, by provider; a change of provider keeps the file;
// deleted, it is gone.
#[tokio::test]
async fn imp_020_a_saved_mapper_is_a_file_of_the_folder() {
    let ctx = build_ctx().await;
    assert!(ctx
        .mappers
        .list_import_mappers()
        .await
        .expect("no folder")
        .is_empty());
    let saved = ctx
        .mappers
        .save_import_mapper(None, english_mapper())
        .await
        .expect("saved");
    assert_eq!(saved.id, "broker");
    let file = mappers_folder(&ctx).join("broker.json");
    let written: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&file).expect("the file")).expect("JSON");
    assert_eq!(written["info"]["provider"], "Broker");
    assert_eq!(written["separator"], "Comma");
    assert_eq!(written["columns"]["date"], "Date");
    assert!(written["operation_types"].is_array() && written["asset_matches"].is_array());
    assert!(
        written.get("id").is_none(),
        "its identity is its file's name"
    );

    let mut renamed = english_mapper();
    renamed.info.provider = "Another".to_string();
    let again = ctx
        .mappers
        .save_import_mapper(Some(saved.id.clone()), renamed)
        .await
        .expect("saved again");
    assert_eq!(again.id, "broker");
    ctx.mappers
        .save_import_mapper(None, french_mapper())
        .await
        .expect("second");
    let providers: Vec<String> = ctx
        .mappers
        .list_import_mappers()
        .await
        .expect("listed")
        .into_iter()
        .map(|mapper| mapper.info.provider)
        .collect();
    assert_eq!(providers, ["Another", "Courtier"]);

    ctx.mappers
        .delete_import_mapper("broker")
        .await
        .expect("deleted");
    assert!(!file.exists());
    assert!(matches!(
        ctx.mappers.delete_import_mapper("broker").await,
        Err(AccountImportError::MapperNotFound { .. })
    ));
    assert!(matches!(
        ctx.mappers
            .save_import_mapper(Some("broker".to_string()), english_mapper())
            .await,
        Err(AccountImportError::MapperNotFound { .. })
    ));
}

// IMP-024 / IMP-027 — a provider another mapper holds is refused when set; two files copied
// by hand with one provider are both listed, and either may be saved under it.
#[tokio::test]
async fn imp_024_a_provider_is_held_once_unless_files_were_copied_by_hand() {
    let ctx = build_ctx().await;
    let first = ctx
        .mappers
        .save_import_mapper(None, english_mapper())
        .await
        .expect("saved");
    let mut same = english_mapper();
    same.info.provider = " BROKER ".to_string();
    assert!(matches!(
        ctx.mappers.save_import_mapper(None, same).await,
        Err(AccountImportError::MapperProviderTaken { .. })
    ));
    std::fs::copy(
        mappers_folder(&ctx).join("broker.json"),
        mappers_folder(&ctx).join("copy.json"),
    )
    .expect("copied by hand");
    let listed = ctx.mappers.list_import_mappers().await.expect("listed");
    assert_eq!(listed.len(), 2);
    assert_eq!(listed[0].id, "broker", "same provider, by identity");
    ctx.mappers
        .save_import_mapper(Some(first.id), english_mapper())
        .await
        .expect("its own provider is no conflict");
}

// IMP-020A — what the folder holds that does not read as a mapper is left out and left there.
#[tokio::test]
async fn imp_020a_a_file_that_does_not_read_is_left_out_and_left_there() {
    let ctx = build_ctx().await;
    ctx.mappers
        .save_import_mapper(None, english_mapper())
        .await
        .expect("saved");
    std::fs::create_dir(mappers_folder(&ctx).join("folder.json")).expect("a subfolder");
    let bad = mappers_folder(&ctx).join("bad.json");
    std::fs::write(&bad, "not a mapper").expect("written");
    let big = mappers_folder(&ctx).join("big.json");
    std::fs::write(&big, " ".repeat(1_000_001)).expect("written");
    let listed = ctx.mappers.list_import_mappers().await.expect("listed");
    assert_eq!(listed.len(), 1);
    assert!(bad.exists() && big.exists());
}

// IMP-020B — a mapper's file from elsewhere joins the list under a name of its provider, and
// a later file of the same broker reads through it; what does not read is refused with why,
// nothing written.
#[tokio::test]
async fn imp_020b_a_mapper_from_elsewhere_is_added_from_its_file() {
    let ctx = build_ctx().await;
    let account_id = english_portfolio(&ctx).await;
    let shared = serde_json::to_string(&english_mapper()).expect("JSON");
    let added = ctx
        .mappers
        .add_import_mapper_from(mapper_file(&shared).path())
        .await
        .expect("added");
    assert_eq!(added.id, "broker");
    assert_eq!(added.info.provider, "Broker");
    let file = picked(&ctx, &fixture("english_broker.csv"), false).await;
    let previewed = ctx
        .import
        .preview_import(&account_id, path(&file), Some(&added.id), &english_mapper())
        .await
        .expect("previewed");
    assert!(!previewed.rows.is_empty());

    assert!(matches!(
        ctx.mappers
            .add_import_mapper_from(mapper_file(&shared).path())
            .await,
        Err(AccountImportError::MapperProviderTaken { .. })
    ));
    let mut with_extra: serde_json::Value = serde_json::from_str(&shared).expect("JSON");
    with_extra["extra"] = serde_json::json!(1);
    for (bad, expected) in [
        ("not json".to_string(), MapperFileProblem::NotJson),
        (with_extra.to_string(), MapperFileProblem::UnknownField),
        (
            r#"{"info":{"provider":"A"}}"#.to_string(),
            MapperFileProblem::MissingField,
        ),
    ] {
        match ctx
            .mappers
            .add_import_mapper_from(mapper_file(&bad).path())
            .await
        {
            Err(AccountImportError::MapperFileInvalid { problem, .. }) => {
                assert_eq!(problem, expected)
            }
            other => panic!("{expected:?}: {other:?}"),
        }
    }
    let mut no_column = english_mapper();
    no_column.info.provider = "Other".to_string();
    no_column.columns.date = String::new();
    assert!(matches!(
        ctx.mappers
            .add_import_mapper_from(
                mapper_file(&serde_json::to_string(&no_column).expect("JSON")).path()
            )
            .await,
        Err(AccountImportError::MapperColumnMissing)
    ));
    assert!(matches!(
        ctx.mappers
            .add_import_mapper_from(mapper_file(&" ".repeat(1_000_001)).path())
            .await,
        Err(AccountImportError::MapperFileTooLarge)
    ));
    assert!(matches!(
        ctx.mappers
            .add_import_mapper_from(&mappers_folder(&ctx).join("none.json"))
            .await,
        Err(AccountImportError::MapperFileUnreadable)
    ));
    assert_eq!(
        ctx.mappers
            .list_import_mappers()
            .await
            .expect("listed")
            .len(),
        1
    );
}

// IMP-020C / IMP-020D — a confirmation with a saved mapper remembers it for the file's folder,
// preselected for the next file there; another folder, or a mapper gone, preselects none;
// a preview remembers nothing (IMP-017), a later confirmation replaces it.
#[tokio::test]
async fn imp_020c_the_mapper_chosen_is_remembered_for_its_folder() {
    let ctx = build_ctx().await;
    let account_id = english_portfolio(&ctx).await;
    let saved = ctx
        .mappers
        .save_import_mapper(None, english_mapper())
        .await
        .expect("saved");
    let mut other = english_mapper();
    other.info.provider = "Other".to_string();
    let second = ctx
        .mappers
        .save_import_mapper(None, other)
        .await
        .expect("saved");

    let folder = tempfile::tempdir().expect("folder");
    let in_folder = |name: &str| {
        let file = folder.path().join(name);
        std::fs::write(&file, fixture("english_broker.csv")).expect("written");
        file
    };
    let first = in_folder("january.csv");
    let first_path = ctx.import.allow_file(&first).await.expect("picked");
    assert_eq!(
        ctx.import
            .remembered_import_mapper(&first_path)
            .await
            .expect("none"),
        None
    );
    ctx.import
        .preview_import(&account_id, &first_path, Some(&saved.id), &english_mapper())
        .await
        .expect("previewed");
    assert_eq!(
        ctx.import
            .remembered_import_mapper(&first_path)
            .await
            .expect("none"),
        None,
        "a preview writes nothing"
    );
    ctx.import
        .confirm_import(
            &account_id,
            &first_path,
            Some(&saved.id),
            &english_mapper(),
            true,
        )
        .await
        .expect("confirmed");

    let next = in_folder("february.csv");
    let next_path = ctx.import.allow_file(&next).await.expect("picked");
    assert_eq!(
        ctx.import
            .remembered_import_mapper(&next_path)
            .await
            .expect("read"),
        Some(saved.id.clone()),
        "another file of that folder"
    );
    ctx.import
        .confirm_import(
            &account_id,
            &next_path,
            Some(&second.id),
            &english_mapper(),
            true,
        )
        .await
        .expect("confirmed");
    assert_eq!(
        ctx.import
            .remembered_import_mapper(&next_path)
            .await
            .expect("read"),
        Some(second.id.clone()),
        "the later choice replaces it"
    );

    let elsewhere = picked(&ctx, &fixture("english_broker.csv"), false).await;
    assert_eq!(
        ctx.import
            .remembered_import_mapper(path(&elsewhere))
            .await
            .expect("read"),
        None,
        "another folder"
    );
    ctx.import.allow_file(&next).await.expect("picked");
    ctx.mappers
        .delete_import_mapper(&second.id)
        .await
        .expect("deleted");
    assert_eq!(
        ctx.import
            .remembered_import_mapper(&next_path)
            .await
            .expect("read"),
        None,
        "a mapper no longer held"
    );
    assert!(matches!(
        ctx.import.remembered_import_mapper(path(&elsewhere)).await,
        Err(CsvImportError::UseCase(CsvImportTask::FileNotPicked))
    ));
}

// IMP-020 / IMP-020B — a new mapper never takes another's file: one renamed keeps its file
// name, and a file of its old provider takes a name of its own. A provider is written trimmed.
#[tokio::test]
async fn imp_020_a_new_mapper_never_replaces_a_file() {
    let ctx = build_ctx().await;
    let saved = ctx
        .mappers
        .save_import_mapper(None, english_mapper())
        .await
        .expect("saved");
    let mut renamed = english_mapper();
    renamed.info.provider = "Another".to_string();
    ctx.mappers
        .save_import_mapper(Some(saved.id), renamed)
        .await
        .expect("renamed");

    let mut shared = english_mapper();
    shared.info.provider = "  Broker ".to_string();
    let added = ctx
        .mappers
        .add_import_mapper_from(mapper_file(&serde_json::to_string(&shared).expect("JSON")).path())
        .await
        .expect("added");
    assert_eq!(added.id, "broker-2");
    let read = |name: &str| -> serde_json::Value {
        serde_json::from_slice(&std::fs::read(mappers_folder(&ctx).join(name)).expect("file"))
            .expect("JSON")
    };
    assert_eq!(read("broker.json")["info"]["provider"], "Another");
    assert_eq!(read("broker-2.json")["info"]["provider"], "Broker");
}

// IMP-020 / IMP-020A / IMP-040 — a folder that cannot be read or written is told, not hidden.
#[tokio::test]
async fn imp_020_a_folder_that_fails_is_rejected() {
    let ctx = build_ctx().await;
    std::fs::write(mappers_folder(&ctx), "a file where the folder goes").expect("written");
    assert!(matches!(
        ctx.mappers.list_import_mappers().await,
        Err(AccountImportError::MapperFolderFailed)
    ));
    assert!(matches!(
        ctx.mappers.save_import_mapper(None, english_mapper()).await,
        Err(AccountImportError::MapperFolderFailed)
    ));
    assert!(matches!(
        ctx.mappers.delete_import_mapper("broker").await,
        Err(AccountImportError::MapperFolderFailed)
    ));
}

// IMP-020B — a folder is not a mapper's file.
#[tokio::test]
async fn imp_020b_a_folder_picked_is_refused() {
    let ctx = build_ctx().await;
    let dir = tempfile::tempdir().expect("dir");
    assert!(matches!(
        ctx.mappers.add_import_mapper_from(dir.path()).await,
        Err(AccountImportError::MapperFileUnreadable)
    ));
}

// IMP-020E / IMP-025 — a held file that no longer reads is refused when picked or saved over.
#[tokio::test]
async fn imp_020e_a_mapper_that_no_longer_reads_is_refused() {
    let ctx = build_ctx().await;
    let account_id = english_portfolio(&ctx).await;
    let saved = ctx
        .mappers
        .save_import_mapper(None, english_mapper())
        .await
        .expect("saved");
    std::fs::write(mappers_folder(&ctx).join("broker.json"), "broken").expect("written");
    let file = picked(&ctx, &fixture("english_broker.csv"), false).await;
    assert!(matches!(
        ctx.import
            .preview_import(&account_id, path(&file), Some(&saved.id), &english_mapper())
            .await,
        Err(CsvImportError::AccountImport(
            AccountImportError::MapperFileInvalid { .. }
        ))
    ));
    assert!(matches!(
        ctx.mappers
            .save_import_mapper(Some(saved.id), english_mapper())
            .await,
        Err(AccountImportError::MapperFileInvalid { .. })
    ));
}

// IMP-033A — of two matches for one text, the first whose asset is held applies.
#[tokio::test]
async fn imp_033a_the_first_match_whose_asset_is_held_applies() {
    let ctx = build_ctx().await;
    let (account_id, _, beta) = french_portfolio(&ctx).await;
    let file = picked(&ctx, &fixture("french_broker.csv"), true).await;
    let mut mapper = french_mapper();
    mapper.asset_matches = vec![
        AssetMatch {
            read: "inconnue sa".to_string(),
            asset_id: "not-an-asset".to_string(),
        },
        AssetMatch {
            read: "inconnue sa".to_string(),
            asset_id: beta.clone(),
        },
    ];
    let saved = ctx
        .mappers
        .save_import_mapper(None, mapper.clone())
        .await
        .expect("saved");
    let preview = ctx
        .import
        .preview_import(&account_id, path(&file), Some(&saved.id), &mapper)
        .await
        .expect("preview");
    assert!(
        matches!(status(&preview, 8), RowStatus::Ready { asset_id: Some(id), .. } if *id == beta)
    );
}

// IMP-022 — a mapper's file giving one label two types reads with the first.
#[tokio::test]
async fn imp_022_a_label_given_two_types_reads_with_the_first() {
    let ctx = build_ctx().await;
    let (account_id, _, _) = french_portfolio(&ctx).await;
    let file = picked(&ctx, &fixture("french_broker.csv"), true).await;
    let mut mapper = french_mapper();
    let before = preview(&ctx, &account_id, &file, &mapper).await;
    let mut first = mapper.operation_types[0].clone();
    first.transaction_type = OperationType::NotImported;
    mapper.operation_types.insert(0, first);
    let after = preview(&ctx, &account_id, &file, &mapper).await;
    assert!(after.counts.not_imported > before.counts.not_imported);
}

// IMP-020D — a memory that cannot be read preselects none.
#[tokio::test]
async fn imp_020d_a_memory_that_cannot_be_read_preselects_none() {
    let ctx = build_ctx().await;
    sqlx::query("DROP TABLE import_mapper_choices")
        .execute(&ctx.pool)
        .await
        .expect("dropped");
    let file = picked(&ctx, &fixture("english_broker.csv"), false).await;
    assert_eq!(
        ctx.import
            .remembered_import_mapper(path(&file))
            .await
            .expect("read"),
        None
    );
}

// IMP-021 — every column the file lacks is named, each once.
#[tokio::test]
async fn imp_021_every_column_the_file_lacks_is_named() {
    let ctx = build_ctx().await;
    let account_id = english_portfolio(&ctx).await;
    let file = picked(&ctx, &fixture("english_broker.csv"), false).await;
    let mut absent = english_mapper();
    absent.columns.fees = header("Charges");
    absent.columns.quantity = header("Qté");
    absent.columns.currency = header("Qté");
    let refused = ctx
        .import
        .preview_import(&account_id, path(&file), None, &absent)
        .await;
    assert!(
        matches!(refused, Err(CsvImportError::AccountImport(AccountImportError::MappedColumnsNotInFile { columns })) if columns == ["Qté", "Charges"])
    );
}

// IMP-020A — the list sorts by provider, case and accents ignored.
#[tokio::test]
async fn imp_020a_the_list_sorts_case_and_accents_ignored() {
    let ctx = build_ctx().await;
    for provider in ["zeta", "Élan", "alpha"] {
        let mut mapper = english_mapper();
        mapper.info.provider = provider.to_string();
        ctx.mappers
            .save_import_mapper(None, mapper)
            .await
            .expect("saved");
    }
    let providers: Vec<String> = ctx
        .mappers
        .list_import_mappers()
        .await
        .expect("listed")
        .into_iter()
        .map(|mapper| mapper.info.provider)
        .collect();
    assert_eq!(providers, ["alpha", "Élan", "zeta"]);
}

// IMP-020B / IMP-022 / IMP-033 — a file's operation types and asset matches are kept, whether
// or not the asset is held.
#[tokio::test]
async fn imp_020b_operation_types_and_matches_are_kept() {
    let ctx = build_ctx().await;
    let mut shared = english_mapper();
    shared.asset_matches = vec![AssetMatch {
        read: "Somewhere".to_string(),
        asset_id: "not-here".to_string(),
    }];
    assert!(!shared.operation_types.is_empty());
    let text = serde_json::to_string(&shared).expect("JSON");
    let added = ctx
        .mappers
        .add_import_mapper_from(mapper_file(&text).path())
        .await
        .expect("added");
    let read = ctx
        .mappers
        .get_import_mapper(&added.id)
        .await
        .expect("read");
    assert_eq!(read.asset_matches, shared.asset_matches);
    assert_eq!(read.operation_types, shared.operation_types);
}

// IMP-024 / IMP-025 — a change of provider onto one another mapper holds is refused, the file
// unchanged.
#[tokio::test]
async fn imp_025_a_provider_another_holds_is_refused() {
    let ctx = build_ctx().await;
    ctx.mappers
        .save_import_mapper(None, english_mapper())
        .await
        .expect("saved");
    let second = ctx
        .mappers
        .save_import_mapper(None, french_mapper())
        .await
        .expect("saved");
    let mut taken = french_mapper();
    taken.info.provider = "broker".to_string();
    assert!(matches!(
        ctx.mappers
            .save_import_mapper(Some(second.id.clone()), taken)
            .await,
        Err(AccountImportError::MapperProviderTaken { .. })
    ));
    let read = ctx
        .mappers
        .get_import_mapper(&second.id)
        .await
        .expect("read");
    assert_eq!(read.info.provider, french_mapper().info.provider);
}

// IMP-040 — deleting a mapper changes nothing already recorded.
#[tokio::test]
async fn imp_040_a_deleted_mapper_leaves_the_records() {
    let ctx = build_ctx().await;
    let account_id = english_portfolio(&ctx).await;
    let saved = ctx
        .mappers
        .save_import_mapper(None, english_mapper())
        .await
        .expect("saved");
    let file = picked(&ctx, &fixture("english_broker.csv"), false).await;
    confirm(&ctx, &account_id, &file, &english_mapper(), true).await;
    let before = transactions(&ctx, &account_id).await.len();
    assert!(before > 0);
    ctx.mappers
        .delete_import_mapper(&saved.id)
        .await
        .expect("deleted");
    assert_eq!(transactions(&ctx, &account_id).await.len(), before);
}

// IMP-020C — a confirmation with no saved mapper remembers nothing.
#[tokio::test]
async fn imp_020c_no_saved_mapper_nothing_remembered() {
    let ctx = build_ctx().await;
    let account_id = english_portfolio(&ctx).await;
    let file = picked(&ctx, &fixture("english_broker.csv"), false).await;
    confirm(&ctx, &account_id, &file, &english_mapper(), true).await;
    let remembered: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM import_mapper_choices")
        .fetch_one(&ctx.pool)
        .await
        .expect("counted");
    assert_eq!(remembered, 0);
}

// IMP-020D — a mappers folder that cannot be read preselects none.
#[tokio::test]
async fn imp_020d_a_mappers_folder_that_cannot_be_read_preselects_none() {
    let ctx = build_ctx().await;
    let account_id = english_portfolio(&ctx).await;
    let saved = ctx
        .mappers
        .save_import_mapper(None, english_mapper())
        .await
        .expect("saved");
    let file = picked(&ctx, &fixture("english_broker.csv"), false).await;
    ctx.import
        .confirm_import(
            &account_id,
            path(&file),
            Some(&saved.id),
            &english_mapper(),
            true,
        )
        .await
        .expect("confirmed");
    std::fs::remove_dir_all(mappers_folder(&ctx)).expect("removed");
    std::fs::write(mappers_folder(&ctx), "a file where the folder goes").expect("written");
    assert_eq!(
        ctx.import
            .remembered_import_mapper(path(&file))
            .await
            .expect("read"),
        None
    );
}

// IMP-020C — an import stands when remembering fails.
#[tokio::test]
async fn imp_020c_an_import_stands_when_remembering_fails() {
    let ctx = build_ctx().await;
    let account_id = english_portfolio(&ctx).await;
    let saved = ctx
        .mappers
        .save_import_mapper(None, english_mapper())
        .await
        .expect("saved");
    sqlx::query("DROP TABLE import_mapper_choices")
        .execute(&ctx.pool)
        .await
        .expect("dropped");
    let file = picked(&ctx, &fixture("english_broker.csv"), false).await;
    let preview = ctx
        .import
        .confirm_import(
            &account_id,
            path(&file),
            Some(&saved.id),
            &english_mapper(),
            true,
        )
        .await
        .expect("the import stands");
    assert!(preview.counts.ready > 0);
}

// IMP-020D — a remembered mapper whose file no longer reads, for any reason, preselects none.
#[tokio::test]
async fn imp_020d_a_mapper_that_no_longer_reads_preselects_none() {
    let ctx = build_ctx().await;
    let account_id = english_portfolio(&ctx).await;
    let saved = ctx
        .mappers
        .save_import_mapper(None, english_mapper())
        .await
        .expect("saved");
    let file = picked(&ctx, &fixture("english_broker.csv"), false).await;
    ctx.import
        .confirm_import(
            &account_id,
            path(&file),
            Some(&saved.id),
            &english_mapper(),
            true,
        )
        .await
        .expect("confirmed");
    let mut no_date = english_mapper();
    no_date.columns.date = String::new();
    for broken in [
        "not a mapper".to_string(),
        " ".repeat(1_000_001),
        serde_json::to_string(&no_date).expect("JSON"),
    ] {
        std::fs::write(mappers_folder(&ctx).join("broker.json"), broken).expect("written");
        assert_eq!(
            ctx.import
                .remembered_import_mapper(path(&file))
                .await
                .expect("read"),
            None
        );
    }
}

// IMP-010 — only the file last picked is read.
#[tokio::test]
async fn imp_010_only_the_file_last_picked_is_read() {
    let ctx = build_ctx().await;
    let account_id = english_portfolio(&ctx).await;
    let earlier = picked(&ctx, &fixture("english_broker.csv"), false).await;
    let _last = picked(&ctx, &fixture("english_broker.csv"), false).await;
    let refused = ctx
        .import
        .preview_import(&account_id, path(&earlier), None, &english_mapper())
        .await;
    assert!(matches!(
        refused,
        Err(CsvImportError::UseCase(CsvImportTask::FileNotPicked))
    ));
}

// IMP-010 / ACC-061 — nothing is read into an archived account: refused before the file is.
#[tokio::test]
async fn imp_010_no_file_is_imported_into_an_archived_account() {
    let ctx = build_ctx().await;
    let account_id = account(&ctx, 0).await;
    ctx.account_service
        .archive(&account_id)
        .await
        .expect("archived");
    let file = "/no/such/file.csv";
    let answers = [
        ctx.import
            .read_import_file(&account_id, file, &ReadingChoices::default())
            .await
            .err(),
        ctx.import
            .preview_import(&account_id, file, None, &english_mapper())
            .await
            .err(),
        ctx.import
            .confirm_import(&account_id, file, None, &english_mapper(), false)
            .await
            .err(),
    ];
    for answer in answers {
        assert!(
            matches!(
                answer,
                Some(CsvImportError::Account(
                    AccountError::ArchivedAccount { .. }
                ))
            ),
            "{answer:?}"
        );
    }
}

// IMP-035 / IMP-037 — a row is refused as manual entry would refuse it: a future date, a sale
// of nothing held, a sale leaving a later transaction short; an asset in another currency.
#[tokio::test]
async fn imp_035_a_row_is_judged_as_if_typed() {
    let ctx = build_ctx().await;
    asset(&ctx, "Dollar Fund", "USF", Some("US0378331005"), "USD").await;
    let account_id = english_portfolio(&ctx).await;
    let first = format!(
        "{HEADER}2024-03-01,Buy,FR0000000010,ACM,Acme World,2,100.00,200.00,0,EUR\n\
         2024-03-02,Sell,FR0000000010,ACM,Acme World,2,100.00,200.00,0,EUR\n"
    );
    let file = picked(&ctx, &first, false).await;
    confirm(&ctx, &account_id, &file, &english_mapper(), true).await;
    let rows = format!(
        "{HEADER}2099-01-01,Deposit,,,,,,10.00,,EUR\n\
         2024-02-01,Sell,FR0000000002,BTP,Beta Power,1,100.00,100.00,0,EUR\n\
         2024-03-01,Sell,FR0000000010,ACM,Acme World,1,100.00,100.00,0,EUR\n\
         2024-02-02,Buy,US0378331005,USF,Dollar Fund,1,100.00,100.00,0,EUR\n"
    );
    let later = picked(&ctx, &rows, false).await;
    let previewed = preview(&ctx, &account_id, &later, &english_mapper()).await;
    for (line, what) in [
        (2, "TRX-020: a future date"),
        (3, "SEL-012: nothing held"),
        (4, "SEL-032: a later sale left short"),
    ] {
        assert!(
            matches!(
                status(&previewed, line),
                RowStatus::Rejected {
                    reason: RowReason::ManualEntry { .. },
                    ..
                }
            ),
            "{what}: {:?}",
            status(&previewed, line)
        );
    }
    assert!(matches!(
        status(&previewed, 5),
        RowStatus::Rejected {
            reason: RowReason::OtherCurrency,
            ..
        }
    ));
}

// IMP-036A — a later file's deposit row of an added deposit's date and amount is already
// recorded, so the cash is not counted twice; the added mark stays.
#[tokio::test]
async fn imp_036a_a_later_files_deposit_row_matches_an_added_deposit() {
    let ctx = build_ctx().await;
    let account_id = english_portfolio(&ctx).await;
    let purchase =
        format!("{HEADER}2024-02-01,Buy,FR0000000010,ACM,Acme World,2,100.00,200.00,1.00,EUR\n");
    let first = picked(&ctx, &purchase, false).await;
    confirm(&ctx, &account_id, &first, &english_mapper(), true).await;
    let deposit = format!("{HEADER}2024-02-01,Deposit,,,,,,201.00,,EUR\n");
    let later = picked(&ctx, &deposit, false).await;
    let confirmed = confirm(&ctx, &account_id, &later, &english_mapper(), true).await;
    assert!(matches!(
        status(&confirmed, 2),
        RowStatus::AlreadyRecorded { .. }
    ));
    let recorded = transactions(&ctx, &account_id).await;
    let found = deposits(&recorded);
    assert_eq!(found.len(), 1, "IMP-036A: the cash is not counted twice");
    assert!(found[0].added_deposit, "IMP-036A: the added mark stays");
}

// IMP-050 — a write failing on the last row records none of them, and announces nothing.
#[tokio::test]
async fn imp_050_a_failed_write_records_nothing() {
    let ctx = build_ctx().await;
    let account_id = english_portfolio(&ctx).await;
    sqlx::query(
        "CREATE TRIGGER refuse_the_last_row BEFORE INSERT ON transactions \
         WHEN NEW.date = '2024-02-02' BEGIN SELECT RAISE(ABORT, 'refused'); END",
    )
    .execute(&ctx.pool)
    .await
    .expect("trigger");
    let rows = format!(
        "{HEADER}2024-02-01,Deposit,,,,,,500.00,,EUR\n\
         2024-02-02,Buy,FR0000000010,ACM,Acme World,2,100.00,200.00,1.00,EUR\n"
    );
    let file = picked(&ctx, &rows, false).await;
    let mut events = ctx.bus.subscribe();
    let failed = ctx
        .import
        .confirm_import(&account_id, path(&file), None, &english_mapper(), true)
        .await;
    assert!(failed.is_err(), "IMP-050: the failed write is told");
    assert!(
        transactions(&ctx, &account_id).await.is_empty(),
        "IMP-050: all of them or none"
    );
    assert!(
        events.drain().is_empty(),
        "IMP-050A: nothing recorded, nothing announced"
    );
}

// IMP-051B — left out by the user's choice, no deposit is added, and the purchase the cash
// cannot fund is rejected as manual entry rejects it (CSH-041).
#[tokio::test]
async fn imp_051b_the_added_deposits_can_be_left_out() {
    let ctx = build_ctx().await;
    let account_id = english_portfolio(&ctx).await;
    let file = picked(&ctx, &fixture("english_broker.csv"), false).await;
    let confirmed = confirm(&ctx, &account_id, &file, &english_mapper(), false).await;
    assert!(matches!(
        status(&confirmed, 8),
        RowStatus::Rejected {
            reason: RowReason::ManualEntry {
                refusal: AccountError::InsufficientCash { .. }
            },
            ..
        }
    ));
    let recorded = transactions(&ctx, &account_id).await;
    assert_eq!(recorded.len(), 2, "the deposit and the first purchase only");
    assert!(recorded.iter().all(|t| !t.added_deposit));
}

// IMP-053 — importing the same file twice records nothing new: every row the first import
// recorded is already recorded, and no event is raised.
#[tokio::test]
async fn imp_053_the_same_file_imported_twice_records_nothing_new() {
    let ctx = build_ctx().await;
    let account_id = english_portfolio(&ctx).await;
    let file = picked(&ctx, &fixture("english_broker.csv"), false).await;
    confirm(&ctx, &account_id, &file, &english_mapper(), true).await;
    let once = transactions(&ctx, &account_id).await;
    let mut events = ctx.bus.subscribe();
    let again = confirm(&ctx, &account_id, &file, &english_mapper(), true).await;
    assert_eq!(transactions(&ctx, &account_id).await.len(), once.len());
    assert_eq!(again.counts.ready, 0);
    assert_eq!(again.counts.already_recorded, 3);
    assert!(
        events.drain().is_empty(),
        "nothing recorded, nothing announced"
    );
    let french = build_ctx().await;
    let (account_id, _, _) = french_portfolio(&french).await;
    let file = picked(&french, &fixture("french_broker.csv"), true).await;
    let first = confirm(&french, &account_id, &file, &french_mapper(), true).await;
    let again = confirm(&french, &account_id, &file, &french_mapper(), true).await;
    assert_eq!(again.counts.ready, 0, "IMP-053: {:?}", again.rows);
    assert_eq!(again.counts.already_recorded, first.counts.ready);
}

// IMP-052 — an unknown asset created from its row before confirming takes its rows, which
// are then recorded.
#[tokio::test]
async fn imp_052_an_unknown_asset_created_from_its_row_is_recorded() {
    let ctx = build_ctx().await;
    let (account_id, _, _) = french_portfolio(&ctx).await;
    let file = picked(&ctx, &fixture("french_broker.csv"), true).await;
    let preview = preview(&ctx, &account_id, &file, &french_mapper()).await;
    let RowStatus::UnknownAsset { asset: read, .. } = status(&preview, 8) else {
        panic!("line 8 is unknown");
    };
    let name = read.name.clone().expect("the name read");
    let created = asset(&ctx, &name, "INC", None, "EUR").await;
    let confirmed = confirm(&ctx, &account_id, &file, &french_mapper(), true).await;
    assert!(
        matches!(status(&confirmed, 8), RowStatus::Ready { asset_id: Some(id), .. } if *id == created)
    );
    assert!(transactions(&ctx, &account_id)
        .await
        .iter()
        .any(|t| t.asset_id == created && t.transaction_type == TransactionType::Purchase));
}

// IMP-052A — a created asset takes its rows through a match, whatever its name; in another
// currency, they are rejected through that match.
#[tokio::test]
async fn imp_052a_a_created_asset_takes_its_rows_through_a_match() {
    let ctx = build_ctx().await;
    let (account_id, _, _) = french_portfolio(&ctx).await;
    let file = picked(&ctx, &fixture("french_broker.csv"), true).await;
    let mut mapper = french_mapper();
    let created = asset(&ctx, "Renamed by the user", "RNM", None, "EUR").await;
    mapper.asset_matches = vec![AssetMatch {
        read: "INCONNUE SA".to_string(),
        asset_id: created.clone(),
    }];
    let matched = preview(&ctx, &account_id, &file, &mapper).await;
    assert!(
        matches!(status(&matched, 8), RowStatus::Ready { asset_id: Some(id), .. } if *id == created)
    );
    assert!(matched.unknown_assets.is_empty());
    let dollars = asset(&ctx, "Other currency", "USDO", None, "USD").await;
    mapper.asset_matches = vec![AssetMatch {
        read: "INCONNUE SA".to_string(),
        asset_id: dollars,
    }];
    let rejected = preview(&ctx, &account_id, &file, &mapper).await;
    assert!(
        matches!(status(&rejected, 8), RowStatus::Rejected { .. }),
        "{:?}",
        status(&rejected, 8)
    );
}

const JUDGED: &str = "Date,Type,ISIN,Ticker,Name,Quantity,Price,Amount,Commission,Currency
2025-01-06,Deposit,,,,,,500,,EUR
2025-01-07,Buy,FR0000000010,ACM,Acme World,10,100,,0,EUR
2025-01-08,Dividend,FR0000000010,ACM,Acme World,,,25,,EUR
2025-01-09,Withdrawal,,,,,,10,,EUR
2025-01-10,Sell,FR0000000010,ACM,Acme World,99,10,,0,EUR
2025-01-11,Buy,FR0000000099,ZZZ,Societe Nouvelle,1,10,,0,EUR
2025-01-12,Buy,FR0000000099,,Another Name,1,10,,0,EUR
2025-01-13,Buy,,ZZZ2,Societe Nouvelle,1,10,,0,EUR
2025-01-14,Buy,,,societe nouvelle,1,10,,0,EUR
2025-01-15,Buy,,,SOCIÉTÉ NOUVELLE,1,10,,0,EUR
2025-01-16,Buy,,,,1,10,,0,EUR
";

// IMP-030 / IMP-038 / IMP-067 / IMP-068 — what the preview adds up for the window: each row's
// amount, the deposits needed, and the unknown assets each with its rows under its first read.
#[tokio::test]
async fn imp_067_the_preview_groups_unknown_assets_and_sums_the_deposits() {
    let ctx = build_ctx().await;
    let account_id = english_portfolio(&ctx).await;
    let file = picked(&ctx, JUDGED, false).await;
    let judged = preview(&ctx, &account_id, &file, &english_mapper()).await;
    let amount = |line: u32| {
        judged
            .rows
            .iter()
            .find(|row| row.line == line)
            .and_then(|row| row.amount)
    };
    assert_eq!(amount(2), Some(micro(500)), "a deposit");
    assert_eq!(amount(4), Some(micro(25)), "a dividend");
    assert_eq!(amount(5), Some(micro(10)), "a withdrawal");
    assert!(
        matches!(status(&judged, 6), RowStatus::Rejected { .. }),
        "{:?}",
        status(&judged, 6)
    );
    assert_eq!(
        amount(6),
        Some(micro(990)),
        "a rejected sale keeps its total"
    );

    assert_eq!(judged.deposits.count, 1, "{:?}", status(&judged, 3));
    assert_eq!(judged.deposits.total, micro(500));
    assert_eq!(
        judged.deposits.ready_without,
        judged.counts.ready - 1,
        "without the deposit, one row less"
    );

    let groups: Vec<(&str, &[u32])> = judged
        .unknown_assets
        .iter()
        .map(|group| (group.read.as_str(), group.lines.as_slice()))
        .collect();
    assert_eq!(
        groups,
        vec![
            ("FR0000000099", &[7, 8][..]),
            ("ZZZ2", &[9][..]),
            ("societe nouvelle", &[10, 11][..]),
        ],
        "the ISIN, else the reference, else the name, accents and case aside; no group for line 12"
    );

    // IMP-033 — a match is compared against what each row read, accents and case aside.
    let mut mapper = english_mapper();
    let acme = judged.matchable_assets[0].id.clone();
    mapper.asset_matches = vec![
        AssetMatch {
            read: "fr0000000099".to_string(),
            asset_id: acme.clone(),
        },
        AssetMatch {
            read: "zzz2".to_string(),
            asset_id: acme.clone(),
        },
        AssetMatch {
            read: "Société Nouvelle".to_string(),
            asset_id: acme,
        },
    ];
    let matched = preview(&ctx, &account_id, &file, &mapper).await;
    for line in [7, 8, 9, 10, 11] {
        assert!(
            !matches!(status(&matched, line), RowStatus::UnknownAsset { .. }),
            "line {line}"
        );
    }
}

// IMP-032 / IMP-067 — an unknown asset can be matched to an archived asset, never to a Cash
// Asset; the choices come by name.
#[tokio::test]
async fn imp_067_the_assets_to_match_hold_the_archived_and_no_cash() {
    let ctx = build_ctx().await;
    let beta = asset(&ctx, "beta", "BET", None, "EUR").await;
    asset(&ctx, "Alpha", "ALP", None, "EUR").await;
    ctx.asset_service
        .archive_asset(&beta)
        .await
        .expect("archived");
    let account_id = account(&ctx, micro(100)).await;
    let file = picked(&ctx, "Date,Type,ISIN,Ticker,Name,Quantity,Price,Amount,Commission,Currency\n2025-01-06,Deposit,,,,,,500,,EUR\n", false).await;
    let judged = preview(&ctx, &account_id, &file, &english_mapper()).await;
    let names: Vec<&str> = judged
        .matchable_assets
        .iter()
        .map(|asset| asset.name.as_str())
        .collect();
    assert_eq!(names, vec!["Alpha", "beta"]);
    assert!(
        ctx.asset_service
            .get_all_assets()
            .await
            .expect("assets")
            .iter()
            .any(|asset| asset.class == AssetClass::Cash),
        "the account's Cash Asset exists and is left out"
    );
}

// IMP-053 / IMP-066 — a file whose every row is recorded says so.
#[tokio::test]
async fn imp_066_a_file_recorded_whole_is_all_recorded() {
    let ctx = build_ctx().await;
    let account_id = english_portfolio(&ctx).await;
    let text = "Date,Type,ISIN,Ticker,Name,Quantity,Price,Amount,Commission,Currency\n2025-01-06,Deposit,,,,,,500,,EUR\n";
    let file = picked(&ctx, text, false).await;
    let first = preview(&ctx, &account_id, &file, &english_mapper()).await;
    assert!(!first.all_recorded);
    confirm(&ctx, &account_id, &file, &english_mapper(), true).await;
    let again = preview(&ctx, &account_id, &file, &english_mapper()).await;
    assert!(again.all_recorded, "{:?}", again.counts);
}

// IMP-051A — a corrected added deposit stays marked as added.
#[tokio::test]
async fn imp_051a_a_corrected_added_deposit_stays_added() {
    let ctx = build_ctx().await;
    let account_id = english_portfolio(&ctx).await;
    let file = picked(&ctx, &fixture("english_broker.csv"), false).await;
    confirm(&ctx, &account_id, &file, &english_mapper(), true).await;
    let added = deposits(&transactions(&ctx, &account_id).await)
        .into_iter()
        .find(|t| t.added_deposit)
        .cloned()
        .expect("added deposit");
    ctx.account_service
        .correct_transaction(&account_id, &added.id, CorrectionTerms { date: EntryDate::on_the_day(added.date), quantity: micro(800), unit_price: // a deposit's amount travels as its quantity
            added.unit_price, exchange_rate: added.exchange_rate, fees: 0, total_amount: None, note: Some("topped up".to_string()) })
        .await
        .expect("corrected");
    let corrected = transactions(&ctx, &account_id)
        .await
        .into_iter()
        .find(|t| t.id == added.id)
        .expect("still there");
    assert!(corrected.added_deposit);
    assert_eq!(corrected.total_amount, micro(800));
}

// PFL-051A — an import into an account outside the profile in use is refused.
#[tokio::test]
async fn pfl_051a_an_import_outside_the_profile_in_use_is_refused() {
    let ctx = build_ctx().await;
    let account_id = account(&ctx, 0).await;
    let parent = ctx.profiles.create("Parent").await.expect("created").id;
    ctx.profiles.choose(&parent).await.expect("chosen");
    let file = picked(&ctx, &fixture("english_broker.csv"), false).await;
    let refused = ctx
        .import
        .read_import_file(&account_id, path(&file), &ReadingChoices::default())
        .await;
    assert!(
        matches!(refused, Err(CsvImportError::Account(AccountError::AccountNotFound { account_id: refused_id })) if refused_id == account_id)
    );
}

/// The service and the use case over an empty mappers folder and the built-in presets.
async fn with_presets() -> (Ctx, Arc<AccountImportService>, tempfile::TempDir) {
    let ctx = build_ctx().await;
    let presets_dir = tempfile::tempdir().expect("mappers folder");
    let service = Arc::new(
        AccountImportService::new(
            Box::new(FsImportMapperStore::new(presets_dir.path().join("m"))),
            Box::new(SqliteMapperChoiceRepository::new(ctx.pool.clone())),
        )
        .with_built_in(built_in_presets()),
    );
    (ctx, service, presets_dir)
}

// #548 / IMP-020F — the built-in presets are listed beside the user's mappers, read-only:
// one is read by its identity, saving it saves a copy under a provider of its own, and it
// is never deleted.
#[tokio::test]
async fn imp_020f_the_built_in_presets_are_listed_and_never_written() {
    let (_ctx, service, _folder) = with_presets().await;
    let listed = service.list_import_mappers().await.expect("listed");
    let providers: Vec<&str> = listed.iter().map(|m| m.info.provider.as_str()).collect();
    assert_eq!(
        providers,
        [
            "Interactive Brokers — Cash",
            "Interactive Brokers — Trades",
            "Scalable Capital"
        ]
    );
    assert!(listed.iter().all(|mapper| mapper.built_in));
    let trades = listed[1].clone();
    assert_eq!(
        service.get_import_mapper(&trades.id).await.expect("read"),
        trades
    );

    let mut draft = ImportMapperDraft {
        info: trades.info.clone(),
        separator: trades.separator,
        decimal_mark: trades.decimal_mark,
        date_format: trades.date_format,
        encoding: trades.encoding,
        columns: trades.columns.clone(),
        operation_types: trades.operation_types.clone(),
        asset_matches: Vec::new(),
    };
    assert!(matches!(
        service
            .save_import_mapper(Some(trades.id.clone()), draft.clone())
            .await,
        Err(AccountImportError::MapperProviderTaken { .. })
    ));
    draft.info.provider = "My Interactive Brokers".to_string();
    let copy = service
        .save_import_mapper(Some(trades.id.clone()), draft)
        .await
        .expect("a copy");
    assert_ne!(copy.id, trades.id);
    assert!(!copy.built_in);
    assert_eq!(
        service.get_import_mapper(&trades.id).await.expect("kept"),
        trades
    );
    assert!(matches!(
        service.delete_import_mapper(&trades.id).await,
        Err(AccountImportError::MapperNotFound { .. })
    ));
}

/// The preset `provider` of `service`, as the window gives it to a preview.
async fn preset(service: &AccountImportService, provider: &str) -> (String, ImportMapperDraft) {
    let mapper = service
        .list_import_mappers()
        .await
        .expect("listed")
        .into_iter()
        .find(|mapper| mapper.info.provider == provider)
        .expect(provider);
    let draft = ImportMapperDraft {
        info: mapper.info,
        separator: mapper.separator,
        decimal_mark: mapper.decimal_mark,
        date_format: mapper.date_format,
        encoding: mapper.encoding,
        columns: mapper.columns,
        operation_types: mapper.operation_types,
        asset_matches: mapper.asset_matches,
    };
    (mapper.id, draft)
}

// #548 — the Interactive Brokers presets read a Flex Query's Trades and Cash Transactions
// sections, each exported alone as CSV: purchases and sales; deposits and withdrawals by
// their sign and dividends, a withholding tax not imported.
#[tokio::test]
async fn the_interactive_brokers_presets_read_a_flex_query() {
    let (ctx, service, _folder) = with_presets().await;
    let import = CsvImportUseCase::new(
        Arc::clone(&service),
        ctx.account_service.clone(),
        ctx.asset_service.clone(),
        Arc::new(SqliteTransactionManager::new(ctx.pool.clone())),
    );
    asset(&ctx, "Acme World", "ACME", Some("FR0000000010"), "EUR").await;
    asset(&ctx, "Beta Power", "BTP", Some("FR0000000002"), "EUR").await;
    let account_id = account(&ctx, 0).await;
    let read = |file: &NamedTempFile, (id, draft): (String, ImportMapperDraft)| {
        let path = path(file).to_string();
        let import = &import;
        let account_id = account_id.clone();
        async move {
            import
                .preview_import(&account_id, &path, Some(&id), &draft)
                .await
                .expect("preview")
        }
    };

    let cash_file = picked(&ctx, &fixture("interactive_brokers_cash.csv"), false).await;
    import.allow_file(cash_file.path()).await.expect("picked");
    let cash = read(
        &cash_file,
        preset(&service, "Interactive Brokers — Cash").await,
    )
    .await;
    assert!(
        matches!(status(&cash, 2), RowStatus::Ready { .. }),
        "deposit"
    );
    assert!(
        matches!(status(&cash, 4), RowStatus::NotImported { .. }),
        "tax"
    );
    assert!(
        matches!(status(&cash, 5), RowStatus::Ready { .. }),
        "withdrawal"
    );

    let trades_file = picked(&ctx, &fixture("interactive_brokers_trades.csv"), false).await;
    import.allow_file(trades_file.path()).await.expect("picked");
    let trades = read(
        &trades_file,
        preset(&service, "Interactive Brokers — Trades").await,
    )
    .await;
    for line in [2, 3, 4] {
        assert!(
            matches!(status(&trades, line), RowStatus::Ready { .. }),
            "line {line}: {:?}",
            status(&trades, line)
        );
    }

    // The guide's order: Cash, Trades, Cash again — the dividend now comes in, gross, and
    // what the first Cash import recorded shows as already recorded.
    import.allow_file(cash_file.path()).await.expect("picked");
    let (cash_id, cash_draft) = preset(&service, "Interactive Brokers — Cash").await;
    import
        .confirm_import(
            &account_id,
            path(&cash_file),
            Some(&cash_id),
            &cash_draft,
            false,
        )
        .await
        .expect("cash imported");
    import.allow_file(trades_file.path()).await.expect("picked");
    let (trades_id, trades_draft) = preset(&service, "Interactive Brokers — Trades").await;
    import
        .confirm_import(
            &account_id,
            path(&trades_file),
            Some(&trades_id),
            &trades_draft,
            false,
        )
        .await
        .expect("trades imported");
    import.allow_file(cash_file.path()).await.expect("picked");
    let again = read(
        &cash_file,
        preset(&service, "Interactive Brokers — Cash").await,
    )
    .await;
    assert!(
        matches!(status(&again, 3), RowStatus::Ready { .. }),
        "dividend: {:?}",
        status(&again, 3)
    );
    for line in [2, 5] {
        assert!(
            matches!(status(&again, line), RowStatus::AlreadyRecorded { .. }),
            "line {line}: {:?}",
            status(&again, line)
        );
    }

    // A file that does not match its preset is refused with the columns that differ.
    let other = picked(&ctx, "TradeDate,Buy/Sell,ISIN\n2024-01-02,BUY,X\n", false).await;
    import.allow_file(other.path()).await.expect("picked");
    let (id, draft) = preset(&service, "Interactive Brokers — Trades").await;
    let refused = import
        .preview_import(&account_id, path(&other), Some(&id), &draft)
        .await
        .expect_err("columns missing");
    assert!(
        matches!(&refused, CsvImportError::AccountImport(AccountImportError::MappedColumnsNotInFile { columns }) if columns.contains(&"TradePrice".to_string())),
        "{refused:?}"
    );
}

// #549 — the Scalable Capital preset reads the broker's transactions export: purchases and
// sales with their fees, figures with a decimal comma.
#[tokio::test]
async fn the_scalable_capital_preset_reads_its_transactions_export() {
    let (ctx, service, _folder) = with_presets().await;
    let import = CsvImportUseCase::new(
        Arc::clone(&service),
        ctx.account_service.clone(),
        ctx.asset_service.clone(),
        Arc::new(SqliteTransactionManager::new(ctx.pool.clone())),
    );
    asset(&ctx, "Acme World", "ACME", Some("FR0000000010"), "EUR").await;
    let account_id = account(&ctx, 1_000_000_000).await;
    let file = picked(&ctx, &fixture("scalable_capital.csv"), false).await;
    import.allow_file(file.path()).await.expect("picked");
    let (id, draft) = preset(&service, "Scalable Capital").await;
    let read = import
        .preview_import(&account_id, path(&file), Some(&id), &draft)
        .await
        .expect("preview");
    for line in [2, 3] {
        assert!(
            matches!(status(&read, line), RowStatus::Ready { .. }),
            "line {line}: {:?}",
            status(&read, line)
        );
    }
}

/// An account in `currency`, with no cash.
async fn named_account(ctx: &Ctx, name: &str, currency: &str) -> String {
    ctx.asset_service
        .seed_cash_asset(currency)
        .await
        .expect("cash asset");
    ctx.account_service
        .create(name.to_string(), String::new(), currency.to_string(), false)
        .await
        .expect("account")
        .id
}

/// A cash transfer of `amount` (micro-units) on `date`, at `exchange_rate`.
async fn transfer(ctx: &Ctx, from: &str, to: &str, date: &str, amount: i64, exchange_rate: i64) {
    let figures = CashTransferFigures {
        date: EntryDate::on_the_day(day(date)),
        amount,
        exchange_rate,
        note: None,
    };
    ctx.account_service
        .record_cash_transfer(from, to, figures)
        .await
        .expect("transfer");
}

/// Imports a file of `rows`, each its date, label, amount and currency, and confirms it.
async fn import_cash(ctx: &Ctx, account_id: &str, rows: &[&str]) -> ImportPreview {
    let lines: String = rows
        .iter()
        .map(|row| {
            let fields: Vec<&str> = row.split(' ').collect();
            format!(
                "{},{},,,,,,{},,{}\n",
                fields[0], fields[1], fields[2], fields[3]
            )
        })
        .collect();
    let file = picked(ctx, &format!("{HEADER}{lines}"), false).await;
    confirm(ctx, account_id, &file, &english_mapper(), true).await
}

/// The cash the account holds (micro-units).
async fn cash_of(ctx: &Ctx, account_id: &str) -> i64 {
    ctx.account_service
        .get_holdings_for_account(account_id)
        .await
        .expect("holdings")
        .iter()
        .find(|holding| is_cash_asset(&holding.asset_id))
        .map_or(0, |holding| holding.quantity)
}

/// Whether the row of `line` is already recorded, with the transfer's date it gives.
fn recorded_as(preview: &ImportPreview, line: u32) -> Option<Option<String>> {
    match status(preview, line) {
        RowStatus::AlreadyRecorded { transfer_date, .. } => {
            Some(transfer_date.map(|date| date.to_string()))
        }
        _ => None,
    }
}

const ONE: i64 = 1_000_000;

// IMP-S1 (IMP-036B) — a transfer already recorded.
#[tokio::test]
async fn imp_s1_a_transfer_already_recorded() {
    let ctx = build_ctx().await;
    let bank = account(&ctx, micro(1000)).await;
    let broker = named_account(&ctx, "Broker", "EUR").await;
    transfer(&ctx, &bank, &broker, "2024-03-03", micro(1000), ONE).await;
    let shown = import_cash(&ctx, &broker, &["2024-03-03 Deposit 1000.00 EUR"]).await;
    assert_eq!(recorded_as(&shown, 2), Some(None));
    assert_eq!(cash_of(&ctx, &broker).await, micro(1000));
}

// IMP-S2 (IMP-036B) — the account it left.
#[tokio::test]
async fn imp_s2_the_account_it_left() {
    let ctx = build_ctx().await;
    let bank = account(&ctx, micro(700)).await;
    let broker = named_account(&ctx, "Broker", "EUR").await;
    transfer(&ctx, &bank, &broker, "2024-06-10", micro(500), ONE).await;
    let shown = import_cash(&ctx, &bank, &["2024-06-10 Withdrawal 500.00 EUR"]).await;
    assert_eq!(recorded_as(&shown, 2), Some(None));
    assert_eq!(cash_of(&ctx, &bank).await, micro(200));
}

// IMP-S3 (IMP-036B, IMP-053) — a deposit made a transfer, then the file again.
#[tokio::test]
async fn imp_s3_a_deposit_made_a_transfer_then_the_file_again() {
    let ctx = build_ctx().await;
    let bank = account(&ctx, micro(800)).await;
    let broker = named_account(&ctx, "Broker", "EUR").await;
    let rows = ["2024-03-03 Deposit 800.00 EUR"];
    import_cash(&ctx, &broker, &rows).await;
    let recorded = transactions(&ctx, &broker).await;
    ctx.recording
        .cancel_transaction(&broker, &deposits(&recorded)[0].id)
        .await
        .expect("removed");
    transfer(&ctx, &bank, &broker, "2024-03-03", micro(800), ONE).await;
    let shown = import_cash(&ctx, &broker, &rows).await;
    assert!(shown.all_recorded, "IMP-053: nothing new is recorded");
    assert_eq!(cash_of(&ctx, &broker).await, micro(800));
}

// IMP-S4 (IMP-036B) — a transfer and a deposit alike.
#[tokio::test]
async fn imp_s4_a_transfer_and_a_deposit_alike() {
    let ctx = build_ctx().await;
    let bank = account(&ctx, micro(200)).await;
    let broker = named_account(&ctx, "Broker", "EUR").await;
    transfer(&ctx, &bank, &broker, "2024-05-05", micro(200), ONE).await;
    let row = "2024-05-05 Deposit 200.00 EUR";
    let shown = import_cash(&ctx, &broker, &[row, row]).await;
    assert_eq!(shown.counts.already_recorded, 1);
    assert_eq!(shown.counts.ready, 1);
    assert_eq!(cash_of(&ctx, &broker).await, micro(400));
}

// IMP-S5 (IMP-036B) — between two currencies.
#[tokio::test]
async fn imp_s5_between_two_currencies() {
    let ctx = build_ctx().await;
    let bank = account(&ctx, micro(400)).await;
    let dollars = named_account(&ctx, "Dollars", "USD").await;
    transfer(&ctx, &bank, &dollars, "2024-05-05", 333_330_000, 1_081_700).await;
    let arrived = cash_of(&ctx, &dollars).await;
    assert_eq!(arrived, 360_563_061, "a little over 360.56");
    let shown = import_cash(&ctx, &dollars, &["2024-05-05 Deposit 360.56 USD"]).await;
    assert_eq!(recorded_as(&shown, 2), Some(None));
    assert_eq!(cash_of(&ctx, &dollars).await, arrived);
}

// IMP-S6 (IMP-036B) — arrived a day later.
#[tokio::test]
async fn imp_s6_arrived_a_day_later() {
    let ctx = build_ctx().await;
    let bank = account(&ctx, micro(300)).await;
    let broker = named_account(&ctx, "Broker", "EUR").await;
    transfer(&ctx, &bank, &broker, "2024-04-07", micro(300), ONE).await;
    let shown = import_cash(&ctx, &broker, &["2024-04-08 Deposit 300.00 EUR"]).await;
    assert_eq!(recorded_as(&shown, 2), Some(Some("2024-04-07".to_string())));
    assert_eq!(cash_of(&ctx, &broker).await, micro(300));
}

// IMP-S7 (IMP-036B) — left a day later.
#[tokio::test]
async fn imp_s7_left_a_day_later() {
    let ctx = build_ctx().await;
    let bank = account(&ctx, micro(700)).await;
    let broker = named_account(&ctx, "Broker", "EUR").await;
    transfer(&ctx, &bank, &broker, "2024-06-08", micro(500), ONE).await;
    let shown = import_cash(&ctx, &bank, &["2024-06-10 Withdrawal 500.00 EUR"]).await;
    assert_eq!(recorded_as(&shown, 2), Some(Some("2024-06-08".to_string())));
    assert_eq!(cash_of(&ctx, &bank).await, micro(200));
}

// IMP-S8 (IMP-036B) — arrived too long after: 6 days later, it is another deposit.
#[tokio::test]
async fn imp_s8_arrived_too_long_after() {
    let ctx = build_ctx().await;
    let bank = account(&ctx, micro(300)).await;
    let broker = named_account(&ctx, "Broker", "EUR").await;
    transfer(&ctx, &bank, &broker, "2024-04-07", micro(300), ONE).await;
    let shown = import_cash(&ctx, &broker, &["2024-04-13 Deposit 300.00 EUR"]).await;
    assert_eq!(recorded_as(&shown, 2), None);
    assert_eq!(cash_of(&ctx, &broker).await, micro(600));
}

// IMP-S9 (IMP-036B) — another deposit taken for the transfer: the preview gives its date.
#[tokio::test]
async fn imp_s9_another_deposit_taken_for_the_transfer() {
    let ctx = build_ctx().await;
    let bank = account(&ctx, micro(100)).await;
    let broker = named_account(&ctx, "Broker", "EUR").await;
    transfer(&ctx, &bank, &broker, "2024-06-02", micro(100), ONE).await;
    let shown = import_cash(&ctx, &broker, &["2024-06-04 Deposit 100.00 EUR"]).await;
    assert_eq!(recorded_as(&shown, 2), Some(Some("2024-06-02".to_string())));
    assert_eq!(cash_of(&ctx, &broker).await, micro(100));
}
