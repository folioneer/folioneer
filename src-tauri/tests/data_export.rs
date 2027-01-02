//! Integration tests for the data export (EXP spec): a portfolio written as CSV or JSON, and
//! an account's file read back through the account import into an empty portfolio.
//!
//! Exercises the full stack through the public `folioneer_lib` API — `DataExportUseCase`,
//! `CsvImportUseCase`, the account and asset services — over real in-memory SQLite. No mocks
//! (test-rules.md Tier 3). The portfolio is invented data.

#[path = "common/day.rs"]
mod day;

use day::day;
use folioneer_lib::context::account::AccountEntry;
use folioneer_lib::context::account::EntryDate;
use folioneer_lib::context::account::{
    AccountService, AmountPaid, FractionEntry, SqliteAccountRepository, SqliteHoldingRepository,
    SqliteTransactionRepository,
};
use folioneer_lib::context::account_import::{
    AccountImportService, FsImportMapperStore, ImportMapperDraft, SqliteMapperChoiceRepository,
};
use folioneer_lib::context::asset::{
    AssetClass, AssetKind, AssetService, CreateAssetDTO, SqliteAssetPriceRepository,
    SqliteAssetRepository,
};
use folioneer_lib::context::currency::{
    CurrencyService, SqliteCurrencyPairRepository, SqliteCurrencyRateRepository,
};
use folioneer_lib::core::cash::is_cash_asset;
use folioneer_lib::core::SideEffectEventBus;
use folioneer_lib::shared::domain::quantity::from_surface;
use folioneer_lib::shared::infrastructure::uow::SqliteTransactionManager;
use folioneer_lib::use_cases::files::csv_import::CsvImportUseCase;
use folioneer_lib::use_cases::files::data_export::{
    DataExportError, DataExportUseCase, ExportFormat,
};
use folioneer_lib::use_cases::transaction::cash::CashUseCase;
use folioneer_lib::use_cases::transaction::fraction::FractionUseCase;
use folioneer_lib::use_cases::transaction::income::IncomeUseCase;
use folioneer_lib::use_cases::transaction::split::SplitUseCase;
use folioneer_lib::use_cases::transaction::trade::TradeFigures;
use folioneer_lib::use_cases::transaction::trade::TradeUseCase;
use folioneer_lib::use_cases::transaction::write_off::WriteOffUseCase;
use std::path::Path;
use std::sync::Arc;

fn micro(v: i64) -> i64 {
    v * 1_000_000
}

/// One portfolio over its own in-memory database.
struct Portfolio {
    accounts: Arc<AccountService>,
    assets: Arc<AssetService>,
    trade: TradeUseCase,
    fractions: FractionUseCase,
    splits: SplitUseCase,
    income: IncomeUseCase,
    write_off: WriteOffUseCase,
    cash: CashUseCase,
    import: CsvImportUseCase,
    export: DataExportUseCase,
    currencies: Arc<CurrencyService>,
    pool: sqlx::SqlitePool,
    _mappers: tempfile::TempDir,
}

async fn portfolio() -> Portfolio {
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
    let accounts = Arc::new(
        AccountService::new(
            Box::new(SqliteAccountRepository::new(pool.clone())),
            Box::new(SqliteHoldingRepository::new(pool.clone())),
            Box::new(SqliteTransactionRepository::new(pool.clone())),
        )
        .with_event_bus(Arc::clone(&bus)),
    );
    let assets = Arc::new(
        AssetService::new(
            Box::new(SqliteAssetRepository::new(pool.clone())),
            Box::new(SqliteAssetPriceRepository::new(pool.clone())),
        )
        .with_event_bus(Arc::clone(&bus)),
    );
    let mappers_dir = tempfile::tempdir().expect("mappers folder");
    let mappers = Arc::new(AccountImportService::new(
        Box::new(FsImportMapperStore::new(mappers_dir.path().join("m"))),
        Box::new(SqliteMapperChoiceRepository::new(pool.clone())),
    ));
    let currencies = Arc::new(CurrencyService::new(
        Box::new(SqliteCurrencyPairRepository::new(pool.clone())),
        Box::new(SqliteCurrencyRateRepository::new(pool.clone())),
    ));
    Portfolio {
        trade: TradeUseCase::new(accounts.clone(), assets.clone()),
        fractions: FractionUseCase::new(accounts.clone(), assets.clone()),
        splits: SplitUseCase::new(accounts.clone(), assets.clone()),
        income: IncomeUseCase::new(accounts.clone(), assets.clone()),
        write_off: WriteOffUseCase::new(accounts.clone(), assets.clone()),
        cash: CashUseCase::new(accounts.clone(), assets.clone()),
        import: CsvImportUseCase::new(
            mappers,
            accounts.clone(),
            assets.clone(),
            Arc::new(SqliteTransactionManager::new(pool.clone())),
        ),
        export: DataExportUseCase::new(accounts.clone(), assets.clone(), currencies.clone()),
        currencies,
        accounts,
        assets,
        pool,
        _mappers: mappers_dir,
    }
}

async fn asset(p: &Portfolio, name: &str, reference: &str, isin: &str) -> String {
    p.assets
        .create_asset(CreateAssetDTO {
            kind: None,
            name: name.to_string(),
            reference: reference.to_string(),
            isin: Some(isin.to_string()),
            class: AssetClass::Stocks,
            currency: "EUR".to_string(),
            risk_level: 3,
            exchange: None,
            interest_bearing: false,
        })
        .await
        .expect("asset")
        .id
}

async fn account(p: &Portfolio, name: &str) -> String {
    p.accounts
        .create(name.to_string(), String::new(), "EUR".to_string(), false)
        .await
        .expect("account")
        .id
}

async fn buy(
    p: &Portfolio,
    account: &str,
    asset: &str,
    date: &str,
    quantity: i64,
    price: i64,
    fees: i64,
) {
    p.trade
        .buy_holding(
            account,
            TradeFigures {
                asset_id: asset.to_string(),
                date: EntryDate::on_the_day(day(date)),
                quantity: from_surface(micro(quantity)),
                unit_price: micro(price),
                exchange_rate: Some(micro(1)),
                fees,
                total_amount: None,
                note: None,
            },
        )
        .await
        .expect("buy");
}

/// The source portfolio: two accounts, their transactions of types the import reads, and a price.
async fn source() -> (Portfolio, String, String, String) {
    let p = portfolio().await;
    let acme = asset(&p, "Acme World", "ACM", "FR0000000010").await;
    let beta = asset(&p, "Beta Power", "BTP", "FR0000000002").await;
    let pea = account(&p, "PEA").await;
    let cto = account(&p, "CTO").await;
    let r = &p.trade;
    p.cash
        .record_deposit(
            &pea,
            EntryDate::on_the_day(day("2024-01-02")),
            micro(10_000),
            Some("first, \"main\"\nsecond line".into()),
        )
        .await
        .expect("deposit");
    buy(&p, &pea, &acme, "2024-02-01", 10, 100, 2_500_000).await;
    buy(&p, &pea, &beta, "2024-02-15", 5, 50, 0).await;
    r.sell_holding(
        &pea,
        TradeFigures {
            asset_id: acme.clone(),
            date: EntryDate::on_the_day(day("2024-03-01")),
            quantity: from_surface(micro(4)),
            unit_price: micro(120),
            exchange_rate: Some(micro(1)),
            fees: 1_000_000,
            total_amount: None,
            note: None,
        },
    )
    .await
    .expect("sell");
    p.income
        .record_dividend(
            &pea,
            acme.clone(),
            EntryDate::on_the_day(day("2024-04-01")),
            AmountPaid::new(micro(30), None, Some(micro(1))),
            None,
        )
        .await
        .expect("dividend");
    p.cash
        .record_withdrawal(
            &pea,
            EntryDate::on_the_day(day("2024-05-01")),
            micro(500),
            None,
        )
        .await
        .expect("withdrawal");
    p.cash
        .record_deposit(
            &cto,
            EntryDate::on_the_day(day("2024-01-05")),
            micro(1_000),
            None,
        )
        .await
        .expect("deposit");
    buy(&p, &cto, &beta, "2024-01-10", 3, 40, 0).await;
    p.assets
        .record_asset_price(&acme, day("2024-03-01"), 120.0)
        .await
        .expect("price");
    (p, pea, acme, beta)
}

/// What an account holds: each holding's quantity, average price and realized P&L, by
/// asset reference, the cash included.
async fn figures(p: &Portfolio, account_id: &str) -> Vec<(String, i64, i64, i64)> {
    let mut rows = Vec::new();
    for holding in p
        .accounts
        .get_holdings_for_account(account_id)
        .await
        .expect("holdings")
    {
        let reference = if is_cash_asset(&holding.asset_id) {
            "cash".to_string()
        } else {
            p.assets
                .get_asset_by_id(&holding.asset_id)
                .await
                .expect("asset")
                .expect("held asset")
                .reference
        };
        rows.push((
            reference,
            holding.quantity,
            holding.average_price,
            holding.total_realized_pnl,
        ));
    }
    rows.sort();
    rows
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).expect("file")
}

// EXP-011 / EXP-050 / EXP-051 — the CSV folder holds the four tables, its format, one file
// per account and the mapper; an account's file, read through that mapper into an empty
// portfolio holding the same assets, gives the same holdings, cash and realized P&L.
#[tokio::test]
async fn exp_050_an_account_comes_back_through_the_import() {
    let (original, pea, _, _) = source().await;
    let out = tempfile::tempdir().expect("folder");
    let report = original
        .export
        .export(ExportFormat::Csv, out.path())
        .await
        .expect("exported");
    assert_eq!(
        (
            report.accounts,
            report.assets,
            report.transactions,
            report.prices
        ),
        (2, 2, 8, 1)
    );
    let folder = Path::new(&report.written_to);
    let today = jiff::ZonedDateTime::now().date();
    assert!(
        report
            .written_to
            .ends_with(&format!("folioneer-export-{today}")),
        "{}",
        report.written_to
    );
    for file in [
        "accounts.csv",
        "assets.csv",
        "transactions.csv",
        "prices.csv",
        "format.json",
        "transactions-PEA.csv",
        "transactions-CTO.csv",
        "import-mapper.json",
    ] {
        assert!(folder.join(file).is_file(), "{file}");
    }
    // EXP-030 — the note keeps its comma, its quotes and its line break, quoted as the
    // standard writes it; the import reads its row whole (IMP-012B, #782).
    assert!(read(&folder.join("transactions.csv")).contains("\"first, \"\"main\"\"\nsecond line\""));

    let restored = portfolio().await;
    asset(&restored, "Acme World", "ACM", "FR0000000010").await;
    asset(&restored, "Beta Power", "BTP", "FR0000000002").await;
    let target = account(&restored, "PEA").await;
    let mapper = ImportMapperDraft::from_file(read(&folder.join("import-mapper.json")).as_bytes())
        .expect("mapper");
    let shown = restored
        .import
        .allow_file(&folder.join("transactions-PEA.csv"))
        .await
        .expect("picked");
    restored
        .import
        .confirm_import(&target, &shown, None, &mapper, false)
        .await
        .expect("imported");

    assert_eq!(
        figures(&restored, &target).await,
        figures(&original, &pea).await
    );
}

// IMP-S22 — an account of an export made when assets had categories (its version 10) comes
// back whole: the import reads no category.
#[tokio::test]
async fn imp_s22_an_export_made_when_assets_had_categories_is_imported() {
    let export = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/export-version-10");
    let restored = portfolio().await;
    asset(&restored, "Ardent", "ARD", "FR0000000010").await;
    let target = account(&restored, "Broker again").await;
    let mapper = ImportMapperDraft::from_file(read(&export.join("import-mapper.json")).as_bytes())
        .expect("mapper");
    let shown = restored
        .import
        .allow_file(&export.join("transactions-Broker.csv"))
        .await
        .expect("picked");
    restored
        .import
        .confirm_import(&target, &shown, None, &mapper, false)
        .await
        .expect("imported");

    let held: Vec<_> = figures(&restored, &target)
        .await
        .into_iter()
        .map(|(reference, quantity, _, _)| (reference, quantity))
        .collect();
    assert_eq!(
        held,
        [
            ("ARD".to_string(), from_surface(micro(5))),
            ("cash".to_string(), micro(800))
        ]
    );
}

// EXP-012 / EXP-032 — the JSON file holds the four tables, its header first, a figure as
// text, a flag as a boolean.
#[tokio::test]
async fn exp_032_the_json_file_holds_every_table() {
    let (original, _, _, _) = source().await;
    let out = tempfile::tempdir().expect("folder");
    let report = original
        .export
        .export(ExportFormat::Json, out.path())
        .await
        .expect("exported");
    assert!(report.written_to.ends_with(".json"));
    let value: serde_json::Value =
        serde_json::from_str(&read(Path::new(&report.written_to))).expect("JSON");
    assert_eq!(value["format"], "folioneer-export");
    assert_eq!(value["version"], 11);
    assert_eq!(value["accounts"].as_array().map(Vec::len), Some(2));
    assert_eq!(value["transactions"].as_array().map(Vec::len), Some(8));
    let deposit = &value["transactions"][0];
    assert_eq!(deposit["account_name"], "CTO");
    assert_eq!(deposit["type"], "Deposit");
    assert_eq!(deposit["total_amount"], "1000");
    assert_eq!(deposit["asset_id"], serde_json::Value::Null);
    assert_eq!(deposit["added_deposit"], false);
}

// EXP-021 / EXP-031 — the export holds its six tables and no other, and of an asset nothing
// but the columns the rule lists.
#[tokio::test]
async fn exp_021_the_export_holds_its_tables_and_no_other() {
    let (original, _, _, _) = source().await;
    let out = tempfile::tempdir().expect("folder");
    let report = original
        .export
        .export(ExportFormat::Json, out.path())
        .await
        .expect("exported");
    let value: serde_json::Value =
        serde_json::from_str(&read(Path::new(&report.written_to))).expect("JSON");
    let names = |object: &serde_json::Value| -> std::collections::BTreeSet<String> {
        object
            .as_object()
            .expect("object")
            .keys()
            .cloned()
            .collect()
    };
    let listed = |names: &str| names.split(' ').map(str::to_string).collect();
    assert_eq!(
        names(&value),
        listed("format version exported_at accounts assets transactions prices lots rates")
    );
    assert_eq!(
        names(&value["assets"][0]),
        listed(
            "id name reference isin kind class currency risk_level exchange interest_bearing \
             price_typed_by_hand archived"
        )
    );
}

// EXP-014 — a second export of the day takes " (2)": nothing is overwritten.
#[tokio::test]
async fn exp_014_a_second_export_takes_the_next_name() {
    let (original, _, _, _) = source().await;
    let out = tempfile::tempdir().expect("folder");
    let first = original
        .export
        .export(ExportFormat::Json, out.path())
        .await
        .expect("first");
    let second = original
        .export
        .export(ExportFormat::Json, out.path())
        .await
        .expect("second");
    assert_ne!(first.written_to, second.written_to);
    assert!(
        second.written_to.ends_with(" (2).json"),
        "{}",
        second.written_to
    );
}

// EXP-015 — a folder that is not there is refused; one that cannot be written leaves nothing.
#[tokio::test]
async fn exp_015_a_failed_export_leaves_nothing() {
    let (original, _, _, _) = source().await;
    let out = tempfile::tempdir().expect("folder");
    let missing = original
        .export
        .export(ExportFormat::Csv, &out.path().join("missing"))
        .await
        .unwrap_err();
    assert_eq!(missing, DataExportError::FolderUnavailable);

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(out.path(), std::fs::Permissions::from_mode(0o555))
            .expect("read only");
        let refused = original.export.export(ExportFormat::Csv, out.path()).await;
        std::fs::set_permissions(out.path(), std::fs::Permissions::from_mode(0o755))
            .expect("writable again");
        assert!(matches!(refused, Err(DataExportError::WriteFailed)));
        assert_eq!(std::fs::read_dir(out.path()).expect("listed").count(), 0);
    }
}

// EXP-015 — an account that cannot be read refuses the export with the database error, and
// nothing is written.
#[tokio::test]
async fn exp_015_an_unreadable_portfolio_is_refused_and_nothing_written() {
    let (original, _, _, _) = source().await;
    sqlx::query("ALTER TABLE accounts RENAME TO accounts_gone")
        .execute(&original.pool)
        .await
        .expect("the accounts are unreadable");
    let out = tempfile::tempdir().expect("folder");
    let refused = original.export.export(ExportFormat::Json, out.path()).await;
    assert!(matches!(refused, Err(DataExportError::DatabaseError)));
    let written = std::fs::read_dir(out.path()).expect("listed").count();
    assert_eq!(written, 0);
}

// EXP-013 / EXP-020 / EXP-031 — each type fills its own figures as written in the file; a
// dividend names the currency it was entered in; an archived asset and its price are in it;
// the CSV headers are the documented columns; the name carries today's date.
#[tokio::test]
async fn exp_031_each_type_writes_its_own_figures() {
    use folioneer_lib::context::account::WriteOffReason;
    let p = portfolio().await;
    let acme = asset(&p, "Acme World", "ACM", "FR0000000010").await;
    let globex = p
        .assets
        .create_asset(CreateAssetDTO {
            kind: None,
            name: "Globex".into(),
            reference: "GBX".into(),
            isin: Some("US0378331005".into()),
            class: AssetClass::Stocks,
            currency: "USD".into(),
            risk_level: 3,
            exchange: None,
            interest_bearing: false,
        })
        .await
        .expect("asset")
        .id;
    let old = asset(&p, "Old Co", "OLD", "FR0000120073").await;
    p.assets
        .record_asset_price(&old, day("2024-01-02"), 5.0)
        .await
        .expect("price");
    p.assets.archive_asset(&old).await.expect("archived");
    let main = account(&p, "Main").await;
    let r = &p.trade;
    p.cash
        .record_deposit(
            &main,
            EntryDate::on_the_day(day("2024-01-02")),
            micro(10_000),
            None,
        )
        .await
        .expect("deposit");
    r.open_holding(
        &main,
        acme.clone(),
        EntryDate::on_the_day(day("2024-01-03")),
        from_surface(micro(10)),
        micro(1_000),
        Some(1_000_000),
    )
    .await
    .expect("opening balance");
    p.splits
        .record_split(
            &main,
            acme.clone(),
            EntryDate::on_the_day(day("2024-02-01")),
            micro(2),
            None,
        )
        .await
        .expect("split");
    p.write_off
        .record_write_off(
            &main,
            acme.clone(),
            EntryDate::on_the_day(day("2024-03-01")),
            from_surface(micro(1)),
            WriteOffReason::NetworkFee,
            None,
        )
        .await
        .expect("write-off");
    r.buy_holding(
        &main,
        TradeFigures {
            asset_id: globex.clone(),
            date: EntryDate::on_the_day(day("2024-04-01")),
            quantity: from_surface(micro(2)),
            unit_price: micro(100),
            exchange_rate: Some(900_000),
            fees: 0,
            total_amount: None,
            note: None,
        },
    )
    .await
    .expect("buy");
    p.income
        .record_dividend(
            &main,
            globex.clone(),
            EntryDate::on_the_day(day("2024-05-01")),
            AmountPaid::new(micro(10), Some("USD".to_string()), Some(900_000)),
            None,
        )
        .await
        .expect("dividend in the asset's currency");
    p.income
        .record_dividend(
            &main,
            globex.clone(),
            EntryDate::on_the_day(day("2024-06-01")),
            AmountPaid::new(micro(9), Some("EUR".to_string()), None),
            None,
        )
        .await
        .expect("dividend in the account's currency");
    // DIV-S2 (DIV-030) — the day the rate is one, a dividend in dollars is exported in dollars.
    p.income
        .record_dividend(
            &main,
            globex.clone(),
            EntryDate::on_the_day(day("2024-07-01")),
            AmountPaid::new(micro(80), Some("USD".to_string()), Some(micro(1))),
            None,
        )
        .await
        .expect("dividend in the asset's currency at a rate of one");

    let out = tempfile::tempdir().expect("folder");
    let report = p
        .export
        .export(ExportFormat::Json, out.path())
        .await
        .expect("exported");
    let today = jiff::ZonedDateTime::now().date().to_string();
    assert!(report
        .written_to
        .ends_with(&format!("folioneer-export-{today}.json")));
    let value: serde_json::Value =
        serde_json::from_str(&read(Path::new(&report.written_to))).expect("JSON");
    let rows = value["transactions"].as_array().expect("rows");
    let of = |kind: &str| {
        rows.iter()
            .filter(|row| row["type"] == kind)
            .collect::<Vec<_>>()
    };
    let opening = of("OpeningBalance")[0];
    assert_eq!(
        (
            &opening["quantity"],
            &opening["unit_price"],
            &opening["total_amount"],
            &opening["fees"]
        ),
        (
            &"10".into(),
            &"100".into(),
            &"1000".into(),
            &serde_json::Value::Null
        )
    );
    let split = of("Split")[0];
    assert_eq!(
        (&split["quantity"], &split["split_factor"]),
        (&"0".into(), &"2".into())
    );
    let write_off = of("WriteOff")[0];
    assert_eq!(write_off["write_off_reason"], "NetworkFee");
    assert!(write_off["realized_pnl"].is_string());
    // A write-off has no proceeds: its cost is minus its realized P&L, not a total.
    assert!(write_off["total_amount"].is_null());
    let dividends = of("Dividend");
    assert_eq!(
        (
            &dividends[0]["dividend_currency"],
            &dividends[0]["dividend_amount"]
        ),
        (&"USD".into(), &"10".into())
    );
    assert_eq!(dividends[1]["dividend_currency"], "EUR");
    assert_eq!(dividends[2]["dividend_currency"], "USD");
    assert_eq!(dividends[2]["dividend_amount"], "80");
    let assets = value["assets"].as_array().expect("assets");
    let archived = assets
        .iter()
        .find(|a| a["reference"] == "OLD")
        .expect("archived asset");
    assert_eq!(archived["archived"], true);
    assert_eq!(archived["risk_level"], 3);
    assert!(value["prices"]
        .as_array()
        .expect("prices")
        .iter()
        .any(|price| price["asset_reference"] == "OLD" && price["price"] == "5"));

    let csv = p
        .export
        .export(ExportFormat::Csv, out.path())
        .await
        .expect("exported");
    let header = |file: &str| {
        read(&Path::new(&csv.written_to).join(file))
            .lines()
            .next()
            .unwrap_or_default()
            .to_string()
    };
    assert_eq!(
        header("accounts.csv"),
        "id,name,bank,currency,country,wrapper,holder,management_fees_enabled,cost_basis_method,archived"
    );
    assert_eq!(
        header("prices.csv"),
        "asset_id,asset_reference,date,price,currency,source"
    );
    assert!(header("transactions.csv")
        .starts_with("id,account_id,account_name,account_currency,date,type,"));
}

// TRF-079 / EXP-024, EXP-031 — a cash transfer's sides are among the transactions, each
// filling the columns of a transfer's side, its unit price of one included, the asset
// columns empty as for any other transaction of the Cash Holding.
#[tokio::test]
async fn trf_079_a_cash_transfer_is_exported_as_a_transfer() {
    use folioneer_lib::context::account::CashTransferFigures;

    let p = portfolio().await;
    let from = account(&p, "Current").await;
    let to = account(&p, "Savings").await;
    p.cash
        .record_deposit(
            &from,
            EntryDate::on_the_day(day("2024-01-02")),
            micro(1_000),
            None,
        )
        .await
        .expect("deposit");
    let sides = p
        .accounts
        .record_cash_transfer(
            &from,
            &to,
            CashTransferFigures {
                date: EntryDate::on_the_day(day("2024-03-01")),
                amount: micro(300),
                exchange_rate: micro(1),
                note: None,
            },
        )
        .await
        .expect("cash transfer");
    let transfer_id = sides[0].transfer_id.clone().expect("linked");

    let out = tempfile::tempdir().expect("folder");
    let report = p
        .export
        .export(ExportFormat::Json, out.path())
        .await
        .expect("exported");
    let value: serde_json::Value =
        serde_json::from_str(&read(Path::new(&report.written_to))).expect("JSON");
    let rows = value["transactions"].as_array().expect("rows");

    for (kind, account_id) in [("TransferOut", &from), ("TransferIn", &to)] {
        let side = rows
            .iter()
            .find(|row| row["type"] == kind)
            .unwrap_or_else(|| panic!("the {kind} row"));
        assert_eq!(side["account_id"], account_id.as_str());
        assert_eq!(side["transfer_id"], transfer_id.as_str());
        assert_eq!(side["date"], "2024-03-01");
        for filled in ["quantity", "total_amount"] {
            assert_eq!(side[filled], "300", "{kind} {filled}");
        }
        for one in ["unit_price", "exchange_rate"] {
            assert_eq!(side[one], "1", "{kind} {one}");
        }
        for empty in [
            "asset_id",
            "asset_name",
            "asset_reference",
            "isin",
            "fees",
            "realized_pnl",
        ] {
            assert!(side[empty].is_null(), "{kind} {empty}: {}", side[empty]);
        }
    }
}

// #819 / EXP-031 / EXP-032 — an account's holder is exported, after its wrapper: as recorded
// (ACC-050), an empty field in CSV and `null` in JSON when it has none; the format is
// version 3.
#[tokio::test]
async fn exp_031_an_account_s_holder_is_exported_in_both_formats() {
    let p = portfolio().await;
    let held = account(&p, "Joint").await;
    account(&p, "Mine").await;
    p.accounts
        .set_holder(&held, Some("Alice, Bob".to_string()))
        .await
        .expect("holder");
    let out = tempfile::tempdir().expect("folder");

    let json = p
        .export
        .export(ExportFormat::Json, out.path())
        .await
        .expect("exported");
    let written = read(Path::new(&json.written_to));
    let value: serde_json::Value = serde_json::from_str(&written).expect("JSON");
    assert_eq!(value["version"], 11);
    assert_eq!(value["accounts"][0]["name"], "Joint");
    assert_eq!(value["accounts"][0]["holder"], "Alice, Bob");
    assert_eq!(value["accounts"][1]["holder"], serde_json::Value::Null);
    // The keys in the order written: `holder` right after `wrapper`.
    let keys: Vec<&str> = written
        .split('"')
        .filter(|part| ["wrapper", "holder", "management_fees_enabled"].contains(part))
        .take(3)
        .collect();
    assert_eq!(keys, ["wrapper", "holder", "management_fees_enabled"]);

    let csv = p
        .export
        .export(ExportFormat::Csv, out.path())
        .await
        .expect("exported");
    let accounts = read(&Path::new(&csv.written_to).join("accounts.csv"));
    let rows: Vec<&str> = accounts.lines().collect();
    assert!(rows[1].contains(",\"Alice, Bob\",false,"), "{}", rows[1]);
    assert!(
        rows[2].ends_with(",,,,false,WeightedAverage,false"),
        "{}",
        rows[2]
    );
}

// EXP-031 / ACC-060 — an export says which accounts are archived, in both formats.
#[tokio::test]
async fn exp_031_an_archived_account_says_so_in_both_formats() {
    let p = portfolio().await;
    let old = account(&p, "A Old Broker").await;
    account(&p, "Bank").await;
    p.accounts.archive(&old).await.expect("archived");
    let out = tempfile::tempdir().expect("folder");

    let json = p
        .export
        .export(ExportFormat::Json, out.path())
        .await
        .expect("exported");
    let value: serde_json::Value =
        serde_json::from_str(&read(Path::new(&json.written_to))).expect("JSON");
    assert_eq!(value["accounts"][0]["archived"], true);
    assert_eq!(value["accounts"][1]["archived"], false);

    let csv = p
        .export
        .export(ExportFormat::Csv, out.path())
        .await
        .expect("exported");
    let accounts = read(&Path::new(&csv.written_to).join("accounts.csv"));
    let ends: Vec<bool> = accounts
        .lines()
        .skip(1)
        .map(|row| row.ends_with(",true"))
        .collect();
    assert_eq!(ends, [true, false]);
}

// EXP-031 / FXR-043 — an opening balance's rate is exported; one kept without a rate between
// two currencies has none.
#[tokio::test]
async fn exp_031_an_opening_balance_is_exported_with_its_rate() {
    let p = portfolio().await;
    let broker = account(&p, "Broker").await;
    let local = asset(&p, "Local", "LOC", "FR0000120073").await;
    let ardent = p
        .assets
        .create_asset(CreateAssetDTO {
            kind: Some(AssetKind::Custom),
            name: "Ardent".to_string(),
            reference: "ARD".to_string(),
            isin: None,
            class: AssetClass::Stocks,
            currency: "USD".to_string(),
            risk_level: 3,
            exchange: None,
            interest_bearing: false,
        })
        .await
        .expect("asset")
        .id;
    for (held, date, rate) in [
        (&ardent, "2024-01-01", 900_000),
        (&ardent, "2024-01-02", micro(1)),
        (&local, "2024-01-03", micro(1)),
    ] {
        p.accounts
            .open_holding(
                &broker,
                held.clone(),
                EntryDate::on_the_day(day(date)),
                from_surface(micro(10)),
                micro(800),
                rate,
            )
            .await
            .expect("opened");
    }
    let out = tempfile::tempdir().expect("folder");
    let report = p.export.export(ExportFormat::Json, out.path()).await;
    let written = read(Path::new(&report.expect("exported").written_to));
    let value: serde_json::Value = serde_json::from_str(&written).expect("JSON");
    let mut rates: Vec<(&str, &serde_json::Value)> = value["transactions"]
        .as_array()
        .expect("rows")
        .iter()
        .map(|row| (row["date"].as_str().expect("date"), &row["exchange_rate"]))
        .collect();
    rates.sort_by_key(|(date, _)| *date);
    let rates: Vec<&serde_json::Value> = rates.into_iter().map(|(_, rate)| rate).collect();
    assert_eq!(
        rates,
        ["0.9", "null", "1"]
            .map(|rate| match rate {
                "null" => serde_json::Value::Null,
                given => given.into(),
            })
            .iter()
            .collect::<Vec<_>>()
    );
}

// EXP-027 / EXP-033 — every recorded exchange rate is in the export, by its currencies then
// date, with its source.
#[tokio::test]
async fn exp_027_the_exchange_rates_are_exported() {
    let p = portfolio().await;
    for (from, date, rate) in [
        ("USD", "2024-02-01", 900_000),
        ("USD", "2024-01-01", 910_000),
        ("GBP", "2024-01-01", 1_150_000),
    ] {
        p.currencies
            .record_currency_rate(from.into(), "EUR".into(), day(date), rate)
            .await
            .expect("rate");
    }
    let out = tempfile::tempdir().expect("folder");
    let report = p
        .export
        .export(ExportFormat::Json, out.path())
        .await
        .expect("exported");
    let value: serde_json::Value =
        serde_json::from_str(&read(Path::new(&report.written_to))).expect("JSON");
    assert_eq!(value["version"], 11);
    let rates: Vec<(String, String, String, String)> = value["rates"]
        .as_array()
        .expect("rates")
        .iter()
        .map(|r| {
            (
                r["from_currency"].as_str().unwrap_or_default().to_string(),
                r["date"].as_str().unwrap_or_default().to_string(),
                r["rate"].as_str().unwrap_or_default().to_string(),
                r["source"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect();
    assert_eq!(
        rates,
        [
            (
                "GBP".into(),
                "2024-01-01".into(),
                "1.15".into(),
                "Manual".into()
            ),
            (
                "USD".into(),
                "2024-01-01".into(),
                "0.91".into(),
                "Manual".into()
            ),
            (
                "USD".into(),
                "2024-02-01".into(),
                "0.9".into(),
                "Manual".into()
            ),
        ]
    );
    let csv = p
        .export
        .export(ExportFormat::Csv, out.path())
        .await
        .expect("exported");
    let header = read(&Path::new(&csv.written_to).join("rates.csv"))
        .lines()
        .next()
        .unwrap_or_default()
        .to_string();
    assert_eq!(header, "from_currency,to_currency,date,rate,source");
}

// EXP-026 / EXP-033 — a sale of an account under FIFO names the lots it took, oldest first:
// one taken whole, one in part; an account under the weighted average has none.
#[tokio::test]
async fn exp_026_the_lots_each_sale_took_are_exported() {
    let p = portfolio().await;
    let acme = asset(&p, "Acme World", "ACM", "FR0000000010").await;
    let fifo = p
        .accounts
        .create_classified(AccountEntry {
            name: "Depot".into(),
            bank_name: String::new(),
            currency: "EUR".into(),
            management_fees_enabled: false,
            country: Some("DE".into()),
            wrapper: None,
        })
        .await
        .expect("account")
        .id;
    let average = account(&p, "Compte").await;
    let r = &p.trade;
    for id in [&fifo, &average] {
        p.cash
            .record_deposit(
                id,
                EntryDate::on_the_day(day("2024-01-02")),
                micro(100_000),
                None,
            )
            .await
            .expect("deposit");
        for (date, price) in [("2024-02-01", 100), ("2024-03-01", 200)] {
            r.buy_holding(
                id,
                TradeFigures {
                    asset_id: acme.clone(),
                    date: EntryDate::on_the_day(day(date)),
                    quantity: from_surface(micro(10)),
                    unit_price: micro(price),
                    exchange_rate: Some(micro(1)),
                    fees: 0,
                    total_amount: None,
                    note: None,
                },
            )
            .await
            .expect("buy");
        }
        r.sell_holding(
            id,
            TradeFigures {
                asset_id: acme.clone(),
                date: EntryDate::on_the_day(day("2024-04-01")),
                quantity: from_surface(micro(15)),
                unit_price: micro(200),
                exchange_rate: Some(micro(1)),
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .expect("sale");
    }
    let out = tempfile::tempdir().expect("folder");
    let report = p
        .export
        .export(ExportFormat::Json, out.path())
        .await
        .expect("exported");
    let value: serde_json::Value =
        serde_json::from_str(&read(Path::new(&report.written_to))).expect("JSON");
    let lots: Vec<(String, String, String, String, bool)> = value["lots"]
        .as_array()
        .expect("lots")
        .iter()
        .map(|lot| {
            (
                lot["account_id"].as_str().unwrap_or_default().to_string(),
                lot["acquired_on"].as_str().unwrap_or_default().to_string(),
                lot["quantity_taken"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
                lot["cost_taken"].as_str().unwrap_or_default().to_string(),
                lot["free"].as_bool().unwrap_or(true),
            )
        })
        .collect();
    assert_eq!(
        lots,
        [
            (
                fifo.clone(),
                "2024-02-01".into(),
                "10".into(),
                "1000".into(),
                false
            ),
            (
                fifo.clone(),
                "2024-03-01".into(),
                "5".into(),
                "1000".into(),
                false
            ),
        ]
    );
    let sale = value["transactions"]
        .as_array()
        .expect("transactions")
        .iter()
        .find(|t| t["type"] == "Sell" && t["account_id"] == fifo.as_str())
        .expect("sale");
    assert_eq!(value["lots"][0]["transaction_id"], sale["id"]);
}

// SHX-050 / EXP-031 / EXP-022 / EXP-026 / EXP-026A — a share exchange's parts are exported
// together with their raw values: their link, the value of the shares received and its rate,
// the cash part's cash and realized result; under FIFO the lots its given side took, and a
// later sale of the asset received takes lots dated as the shares given up were bought.
#[tokio::test]
async fn exp_031_a_share_exchange_is_exported_with_its_raw_values() {
    use folioneer_lib::use_cases::transaction::share_exchange::{
        ShareExchangeRequest, ShareExchangeUseCase,
    };
    let p = portfolio().await;
    let old = asset(&p, "Old Co", "OLD", "FR0000120073").await;
    let new = p
        .assets
        .create_asset(CreateAssetDTO {
            kind: None,
            name: "New Co".to_string(),
            reference: "NEW".to_string(),
            isin: Some("US0378331005".to_string()),
            class: AssetClass::Stocks,
            currency: "USD".to_string(),
            risk_level: 3,
            exchange: None,
            interest_bearing: false,
        })
        .await
        .expect("asset")
        .id;
    let depot = p
        .accounts
        .create_classified(AccountEntry {
            name: "Depot".into(),
            bank_name: String::new(),
            currency: "EUR".into(),
            management_fees_enabled: false,
            country: Some("DE".into()),
            wrapper: None,
        })
        .await
        .expect("account")
        .id;
    p.cash
        .record_deposit(
            &depot,
            EntryDate::on_the_day(day("2024-01-02")),
            micro(10_000),
            None,
        )
        .await
        .expect("deposit");
    buy(&p, &depot, &old, "2024-02-01", 10, 50, 0).await;
    let exchange =
        ShareExchangeUseCase::new(p.accounts.clone(), p.assets.clone(), p.currencies.clone());
    let parts = exchange
        .record_share_exchange(
            &depot,
            ShareExchangeRequest {
                asset_given_id: old,
                asset_received_id: new.clone(),
                date: EntryDate::on_the_day(day("2024-06-01")),
                quantity_given: from_surface(micro(10)),
                quantity_received: from_surface(micro(4)),
                cash_paid: Some(micro(100)),
                cash_rate: None,
                value_received: Some(micro(250)),
                value_rate: Some(800_000),
                note: None,
                spin_off: false,
                spin_off_percentage: None,
                fraction: None,
            },
        )
        .await
        .expect("exchanged");
    let id = parts[0].share_exchange_id.clone().expect("linked");
    p.trade
        .sell_holding(
            &depot,
            TradeFigures {
                asset_id: new.clone(),
                date: EntryDate::on_the_day(day("2024-07-01")),
                quantity: from_surface(micro(1)),
                unit_price: micro(250),
                exchange_rate: Some(800_000),
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .expect("sold");
    let out = tempfile::tempdir().expect("folder");

    let report = p
        .export
        .export(ExportFormat::Json, out.path())
        .await
        .expect("exported");
    let value: serde_json::Value =
        serde_json::from_str(&read(Path::new(&report.written_to))).expect("JSON");
    let transactions = value["transactions"].as_array().expect("transactions");
    let of = |kind: &str| {
        transactions
            .iter()
            .find(|t| t["type"] == kind)
            .unwrap_or_else(|| panic!("no {kind}"))
            .clone()
    };
    let linked = transactions
        .iter()
        .filter(|t| t["share_exchange_id"] == id.as_str())
        .count();
    assert_eq!(linked, 3, "the three parts, together");
    // value 4 × 250 USD × 0.8 = 800; share = floor(500 × 100 ÷ 900) = 55.555555.
    let given = of("ShareExchangeGiven");
    let cells = |t: &serde_json::Value| {
        (
            t["quantity"].clone(),
            t["unit_price"].clone(),
            t["exchange_rate"].clone(),
            t["fees"].clone(),
            t["total_amount"].clone(),
            t["realized_pnl"].clone(),
            t["value_received"].clone(),
        )
    };
    let none = serde_json::Value::Null;
    let text = |s: &str| serde_json::Value::String(s.to_string());
    assert_eq!(
        cells(&given),
        (
            text("10"),
            text("50"),
            text("1"),
            none.clone(),
            text("500"),
            none.clone(),
            none.clone()
        )
    );
    assert_eq!(
        cells(&of("ShareExchangeReceived")),
        (
            text("4"),
            text("111.111111"),
            text("0.8"),
            none.clone(),
            text("444.444445"),
            none.clone(),
            text("250")
        )
    );
    assert_eq!(
        cells(&of("ShareExchangeCash")),
        (
            text("0"),
            text("100"),
            text("1"),
            none.clone(),
            text("100"),
            text("44.444445"),
            none.clone()
        )
    );
    let lots = value["lots"].as_array().expect("lots");
    let lots_of = |transaction: &serde_json::Value| {
        lots.iter()
            .filter(|lot| lot["transaction_id"] == transaction["id"])
            .map(|lot| lot["acquired_on"].as_str().expect("a date").to_string())
            .collect::<Vec<String>>()
    };
    assert_eq!(
        lots_of(&given),
        vec!["2024-02-01"],
        "the lot the given side took"
    );
    assert_eq!(
        lots_of(&of("Sell")),
        vec!["2024-02-01"],
        "the asset received keeps the date the shares given up were bought"
    );

    let csv = p
        .export
        .export(ExportFormat::Csv, out.path())
        .await
        .expect("exported");
    let header = read(&Path::new(&csv.written_to).join("transactions.csv"));
    assert!(
        header.lines().next().expect("a header").contains(
            ",transfer_id,share_exchange_id,value_received,spin_off_percentage,operation_group_id,added_deposit,"
        ),
        "the three columns after transfer_id (SHX-053)"
    );
}

// SHX-053 / EXP-031 — a spin-off's percentage is exported on its given side, in percent, and
// on no other part.
#[tokio::test]
async fn exp_031_a_spin_off_is_exported_with_its_percentage() {
    use folioneer_lib::use_cases::transaction::share_exchange::{
        ShareExchangeRequest, ShareExchangeUseCase,
    };
    let p = portfolio().await;
    let old = asset(&p, "Old Co", "OLD", "FR0000120073").await;
    let new = asset(&p, "New Co", "NEW", "US0378331005").await;
    let depot = p
        .accounts
        .create_classified(AccountEntry {
            name: "Depot".into(),
            bank_name: String::new(),
            currency: "EUR".into(),
            management_fees_enabled: false,
            country: Some("DE".into()),
            wrapper: None,
        })
        .await
        .expect("account")
        .id;
    p.cash
        .record_deposit(
            &depot,
            EntryDate::on_the_day(day("2024-01-02")),
            micro(10_000),
            None,
        )
        .await
        .expect("deposit");
    buy(&p, &depot, &old, "2024-02-01", 10, 50, 0).await;
    ShareExchangeUseCase::new(p.accounts.clone(), p.assets.clone(), p.currencies.clone())
        .record_share_exchange(
            &depot,
            ShareExchangeRequest {
                asset_given_id: old,
                asset_received_id: new,
                date: EntryDate::on_the_day(day("2024-06-01")),
                quantity_given: 0,
                quantity_received: from_surface(micro(4)),
                cash_paid: None,
                cash_rate: None,
                value_received: None,
                value_rate: None,
                note: None,
                spin_off: true,
                spin_off_percentage: Some(12_500_000),
                fraction: None,
            },
        )
        .await
        .expect("spun off");
    let out = tempfile::tempdir().expect("folder");
    let report = p
        .export
        .export(ExportFormat::Json, out.path())
        .await
        .expect("exported");
    let value: serde_json::Value =
        serde_json::from_str(&read(Path::new(&report.written_to))).expect("JSON");
    let transactions = value["transactions"].as_array().expect("transactions");
    let of = |kind: &str| {
        transactions
            .iter()
            .find(|t| t["type"] == kind)
            .unwrap_or_else(|| panic!("no {kind}"))
            .clone()
    };
    let given = of("ShareExchangeGiven");
    assert_eq!(given["spin_off_percentage"], "12.5");
    assert_eq!(given["quantity"], "0");
    assert_eq!(given["total_amount"], "62.5");
    assert_eq!(
        of("ShareExchangeReceived")["spin_off_percentage"],
        serde_json::Value::Null
    );
    // EXP-026 — its given side's lot: no units taken, the cost it gave.
    let lots: Vec<&serde_json::Value> = value["lots"]
        .as_array()
        .expect("lots")
        .iter()
        .filter(|lot| lot["transaction_id"] == given["id"])
        .collect();
    assert_eq!(lots.len(), 1);
    assert_eq!(lots[0]["quantity_taken"], "0");
    assert_eq!(lots[0]["cost_taken"], "62.5");
}

// FRA-051 / EXP-031 / EXP-026 — a Fraction is exported as a sale: its fraction, unit price,
// the cash credited and its realized result, its operation group, and under FIFO the lot it
// took.
#[tokio::test]
async fn fra_051_a_fraction_is_exported_as_a_sale() {
    let p = portfolio().await;
    let acme = asset(&p, "Acme World", "ACM", "FR0000000010").await;
    let fifo = p
        .accounts
        .create_classified(AccountEntry {
            name: "Depot".into(),
            bank_name: String::new(),
            currency: "EUR".into(),
            management_fees_enabled: false,
            country: Some("DE".into()),
            wrapper: None,
        })
        .await
        .expect("account")
        .id;
    let r = &p.trade;
    p.cash
        .record_deposit(
            &fifo,
            EntryDate::on_the_day(day("2024-01-02")),
            micro(100_000),
            None,
        )
        .await
        .expect("deposit");
    r.buy_holding(
        &fifo,
        TradeFigures {
            asset_id: acme.clone(),
            date: EntryDate::on_the_day(day("2024-02-01")),
            quantity: from_surface(micro(10)),
            unit_price: micro(100),
            exchange_rate: Some(micro(1)),
            fees: 0,
            total_amount: None,
            note: None,
        },
    )
    .await
    .expect("buy");
    p.fractions
        .record_fraction(
            &fifo,
            FractionEntry {
                asset_id: acme.clone(),
                date: EntryDate::on_the_day(day("2024-04-01")),
                quantity: from_surface(micro(1)) / 2,
                cash: micro(80),
                operation_group_id: Some("g".into()),
                operation_id: None,
                note: None,
            },
        )
        .await
        .expect("a fraction");
    let out = tempfile::tempdir().expect("folder");
    let report = p
        .export
        .export(ExportFormat::Json, out.path())
        .await
        .expect("exported");
    let value: serde_json::Value =
        serde_json::from_str(&read(Path::new(&report.written_to))).expect("JSON");
    let fraction = value["transactions"]
        .as_array()
        .expect("transactions")
        .iter()
        .find(|t| t["type"] == "Fraction")
        .expect("the fraction");
    assert_eq!(fraction["quantity"], "0.5");
    assert_eq!(fraction["unit_price"], "160");
    assert_eq!(fraction["total_amount"], "80");
    assert_eq!(fraction["realized_pnl"], "30");
    assert_eq!(fraction["operation_group_id"], "g");
    assert!(fraction["exchange_rate"].is_null() && fraction["fees"].is_null());
    let lots = value["lots"].as_array().expect("lots");
    assert_eq!(lots.len(), 1);
    assert_eq!(lots[0]["transaction_id"], fraction["id"]);
    assert_eq!(lots[0]["quantity_taken"], "0.5");
    assert_eq!(lots[0]["cost_taken"], "50");
}
