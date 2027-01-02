//! The Account Fees of an imported file (IMP-S10 to IMP-S18, IMP-022, IMP-036D, EXP-050), over
//! real in-memory SQLite. Every account and amount is invented.

#[path = "common/day.rs"]
mod day;

use folioneer_lib::context::account::EntryDate;
use std::io::Write;
use std::path::Path;
use std::sync::Arc;

use day::day;
use folioneer_lib::context::account::{AccountError, AccountService, TransactionType};
use folioneer_lib::context::account_import::{
    AccountImportService, DateFormat, DecimalMark, Encoding, FsImportMapperStore,
    ImportMapperDraft, MappedColumns, MapperInfo, OperationLabel, OperationType, Separator,
    SqliteMapperChoiceRepository,
};
use folioneer_lib::context::asset::AssetService;
use folioneer_lib::core::cash::is_cash_asset;
use folioneer_lib::shared::infrastructure::container::AppContainer;
use folioneer_lib::shared::infrastructure::uow::SqliteTransactionManager;
use folioneer_lib::use_cases::files::csv_import::{
    CsvImportUseCase, ImportPreview, RowReason, RowStatus,
};
use folioneer_lib::use_cases::files::data_export::{DataExportUseCase, ExportFormat};
use folioneer_lib::use_cases::transaction::account_fee::AccountFeeUseCase;
use folioneer_lib::use_cases::transaction::cash::CashUseCase;

const EURO: i64 = 1_000_000;

struct Portfolio {
    import: CsvImportUseCase,
    export: DataExportUseCase,
    cash: CashUseCase,
    fees: AccountFeeUseCase,
    accounts: Arc<AccountService>,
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
    let mappers = tempfile::tempdir().expect("folder");
    let services = AppContainer::build(pool.clone(), None, None, None);
    let (accounts, assets): (Arc<AccountService>, Arc<AssetService>) =
        (services.account_service, services.asset_service);
    Portfolio {
        import: CsvImportUseCase::new(
            Arc::new(AccountImportService::new(
                Box::new(FsImportMapperStore::new(mappers.path().join("mappers"))),
                Box::new(SqliteMapperChoiceRepository::new(pool.clone())),
            )),
            accounts.clone(),
            assets.clone(),
            Arc::new(SqliteTransactionManager::new(pool)),
        ),
        export: DataExportUseCase::new(accounts.clone(), assets.clone(), services.currency_service),
        cash: CashUseCase::new(accounts.clone(), assets.clone()),
        fees: AccountFeeUseCase::new(accounts.clone(), assets),
        accounts,
        _mappers: mappers,
    }
}

/// An account in euros that received `cash` on 1 January 2026.
async fn account(portfolio: &Portfolio, cash: i64) -> String {
    let id = portfolio
        .accounts
        .create("Bank".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .expect("account")
        .id;
    portfolio
        .cash
        .record_deposit(
            &id,
            EntryDate::on_the_day(day("2026-01-01")),
            cash * EURO,
            None,
        )
        .await
        .expect("deposit");
    id
}

async fn fee(portfolio: &Portfolio, account: &str, date: &str, amount: i64) {
    portfolio
        .fees
        .record_account_fee(
            account,
            EntryDate::on_the_day(day(date)),
            amount * EURO,
            None,
        )
        .await
        .expect("fee");
}

async fn withdrawal(portfolio: &Portfolio, account: &str, date: &str, amount: i64) {
    portfolio
        .cash
        .record_withdrawal(
            account,
            EntryDate::on_the_day(day(date)),
            amount * EURO,
            None,
        )
        .await
        .expect("withdrawal");
}

/// The bank's file imported and confirmed: `rows`, each its date, label and signed amount,
/// `labels` saying what each label is.
async fn import(
    portfolio: &Portfolio,
    account: &str,
    labels: &[(&str, OperationType)],
    rows: &[&str],
) -> ImportPreview {
    let mapper = ImportMapperDraft {
        info: MapperInfo {
            provider: "Bank".to_string(),
        },
        separator: Separator::Comma,
        decimal_mark: DecimalMark::Dot,
        date_format: DateFormat::YearMonthDay,
        encoding: Encoding::Utf8,
        columns: MappedColumns {
            date: "Date".to_string(),
            operation: "Type".to_string(),
            isin: None,
            reference: None,
            name: Some("Text".to_string()),
            quantity: None,
            unit_price: None,
            gross_amount: Some("Amount".to_string()),
            fees: None,
            net_amount: None,
            currency: None,
        },
        operation_types: labels
            .iter()
            .map(|(label, transaction_type)| OperationLabel {
                label: (*label).to_string(),
                transaction_type: *transaction_type,
            })
            .collect(),
        asset_matches: Vec::new(),
    };
    let mut file = tempfile::NamedTempFile::new().expect("file");
    writeln!(
        file,
        "Date,Type,Amount,Text\n{}",
        rows.join(",ACCOUNT\n") + ",ACCOUNT"
    )
    .expect("written");
    confirm(portfolio, account, file.path(), &mapper).await
}

async fn confirm(
    portfolio: &Portfolio,
    account: &str,
    file: &Path,
    mapper: &ImportMapperDraft,
) -> ImportPreview {
    let shown = portfolio.import.allow_file(file).await.expect("picked");
    portfolio
        .import
        .confirm_import(account, &shown, None, mapper, false)
        .await
        .expect("imported")
}

/// Each row's status in one word, in the file's order.
fn told(preview: &ImportPreview) -> Vec<&'static str> {
    preview
        .rows
        .iter()
        .map(|row| match row.status {
            RowStatus::Ready { .. } => "recorded",
            RowStatus::AlreadyRecorded { .. } => "already recorded",
            _ => "refused",
        })
        .collect()
}

/// The account's cash in euros, then its transactions after the first deposit, in date order.
async fn journal(portfolio: &Portfolio, account: &str) -> (i64, Vec<(TransactionType, i64)>) {
    let cash = portfolio
        .accounts
        .get_holdings_for_account(account)
        .await
        .expect("holdings")
        .iter()
        .find(|holding| is_cash_asset(&holding.asset_id))
        .map_or(0, |holding| holding.quantity / EURO);
    let recorded = portfolio
        .accounts
        .get_all_transactions_for_account(account)
        .await
        .expect("journal")
        .iter()
        .filter(|row| row.transaction_type != TransactionType::Deposit)
        .map(|row| (row.transaction_type, row.total_amount / EURO))
        .collect();
    (cash, recorded)
}

const FEES: (&str, OperationType) = ("Frais", OperationType::AccountFee);
const DEBITS: (&str, OperationType) = ("Debit", OperationType::Withdrawal);

// IMP-S10 (IMP-022, IMP-031) — the fees in the bank's file, written with a minus sign.
#[tokio::test]
async fn imp_s10_the_fees_in_the_banks_file() {
    let p = portfolio().await;
    let bank = account(&p, 300).await;
    let shown = import(&p, &bank, &[FEES], &["2026-01-05,Frais,-24.00"]).await;
    assert_eq!(told(&shown), ["recorded"]);
    assert_eq!(shown.rows[0].amount, Some(24 * EURO));
    assert_eq!(
        journal(&p, &bank).await,
        (276, vec![(TransactionType::AccountFee, 24)])
    );
    // IMP-036 — the same file again: already recorded.
    let again = import(&p, &bank, &[FEES], &["2026-01-05,Frais,-24.00"]).await;
    assert_eq!(told(&again), ["already recorded"]);
}

// IMP-S11 (IMP-036) — a fee already typed by hand.
#[tokio::test]
async fn imp_s11_a_fee_already_typed_by_hand() {
    let p = portfolio().await;
    let bank = account(&p, 300).await;
    fee(&p, &bank, "2026-01-05", 24).await;
    let shown = import(&p, &bank, &[FEES], &["2026-01-05,Frais,24.00"]).await;
    assert_eq!(told(&shown), ["already recorded"]);
    assert_eq!(journal(&p, &bank).await.0, 276);
}

// IMP-S12 (IMP-036D) — the bank writes its fee as a withdrawal.
#[tokio::test]
async fn imp_s12_the_bank_writes_its_fee_as_a_withdrawal() {
    let p = portfolio().await;
    let bank = account(&p, 300).await;
    fee(&p, &bank, "2026-01-05", 24).await;
    let shown = import(&p, &bank, &[DEBITS], &["2026-01-05,Debit,24.00"]).await;
    assert_eq!(told(&shown), ["already recorded"]);
    assert_eq!(
        journal(&p, &bank).await,
        (276, vec![(TransactionType::AccountFee, 24)])
    );
}

// IMP-S13 (IMP-036D) — a fee typed as a withdrawal before.
#[tokio::test]
async fn imp_s13_a_fee_typed_as_a_withdrawal_before() {
    let p = portfolio().await;
    let bank = account(&p, 300).await;
    withdrawal(&p, &bank, "2026-01-05", 24).await;
    let shown = import(&p, &bank, &[FEES], &["2026-01-05,Frais,24.00"]).await;
    assert_eq!(told(&shown), ["already recorded"]);
    assert_eq!(
        journal(&p, &bank).await,
        (276, vec![(TransactionType::Withdrawal, 24)])
    );
}

// IMP-S14 (IMP-036D) — a withdrawal and a fee of one amount, both read as withdrawals: the
// fee matches one row.
#[tokio::test]
async fn imp_s14_a_withdrawal_and_a_fee_of_one_amount() {
    let p = portfolio().await;
    let bank = account(&p, 100).await;
    fee(&p, &bank, "2026-05-03", 20).await;
    let rows = ["2026-05-03,Debit,20.00", "2026-05-03,Debit,20.00"];
    let mut shown = told(&import(&p, &bank, &[DEBITS], &rows).await);
    shown.sort_unstable();
    assert_eq!(shown, ["already recorded", "recorded"]);
    assert_eq!(journal(&p, &bank).await.0, 60);
}

// IMP-S15 (IMP-035, AFE-020) — a fee above the cash is refused as manual entry refuses it.
#[tokio::test]
async fn imp_s15_more_than_the_cash() {
    let p = portfolio().await;
    let bank = account(&p, 10).await;
    let shown = import(&p, &bank, &[FEES], &["2026-01-05,Frais,24.00"]).await;
    assert!(matches!(
        &shown.rows[0].status,
        RowStatus::Rejected {
            reason: RowReason::ManualEntry {
                refusal: AccountError::InsufficientCash { .. }
            },
            ..
        }
    ));
    assert_eq!(journal(&p, &bank).await, (10, Vec::new()));
}

// IMP-035A — a day's credits come before its fee, wherever the file writes them, and its
// debits are taken in the file's order.
#[tokio::test]
async fn imp_035a_a_fee_is_judged_among_the_rows_of_its_day() {
    let p = portfolio().await;
    let bank = account(&p, 10).await;
    let deposits = ("Versement", OperationType::Deposit);
    let funded = ["2026-01-05,Frais,24.00", "2026-01-05,Versement,20.00"];
    let shown = import(&p, &bank, &[FEES, deposits], &funded).await;
    assert_eq!(told(&shown), ["recorded", "recorded"]);
    assert_eq!(journal(&p, &bank).await.0, 6);

    let spent = ["2026-01-06,Debit,6.00", "2026-01-06,Frais,2.00"];
    let shown = import(&p, &bank, &[FEES, DEBITS], &spent).await;
    assert_eq!(told(&shown), ["recorded", "refused"]);
    assert_eq!(journal(&p, &bank).await.0, 0);
}

// IMP-S16 (EXP-050, EXP-051) — the fees of an export read back, without their note.
#[tokio::test]
async fn imp_s16_the_fees_of_an_export_read_back() {
    let p = portfolio().await;
    let broker = account(&p, 500).await;
    p.fees
        .record_account_fee(
            &broker,
            EntryDate::on_the_day(day("2026-02-02")),
            48 * EURO,
            Some("Custody fees 2026".to_string()),
        )
        .await
        .expect("fee");
    let out = tempfile::tempdir().expect("folder");
    let report = p
        .export
        .export(ExportFormat::Csv, out.path())
        .await
        .expect("exported");
    let folder = Path::new(&report.written_to);
    let mapper = ImportMapperDraft::from_file(
        &std::fs::read(folder.join("import-mapper.json")).expect("read"),
    )
    .expect("mapper");

    let restored = portfolio().await;
    let target = restored
        .accounts
        .create("New".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .expect("account")
        .id;
    let shown = confirm(
        &restored,
        &target,
        &folder.join("transactions-Bank.csv"),
        &mapper,
    )
    .await;
    assert_eq!(told(&shown), ["recorded", "recorded"]);
    assert_eq!(
        journal(&restored, &target).await,
        (452, vec![(TransactionType::AccountFee, 48)])
    );
    let read_back = restored
        .accounts
        .get_all_transactions_for_account(&target)
        .await
        .expect("journal");
    assert!(read_back.iter().all(|row| row.note.is_none()));
}

// IMP-S17 (IMP-036, IMP-036C) — each line takes its own kind first, wherever the file writes it.
#[tokio::test]
async fn imp_s17_each_line_takes_its_own_kind_first() {
    let p = portfolio().await;
    let bank = account(&p, 100).await;
    withdrawal(&p, &bank, "2026-05-03", 20).await;
    let rows = ["2026-05-03,Frais,20.00", "2026-05-03,Debit,20.00"];
    let shown = import(&p, &bank, &[FEES, DEBITS], &rows).await;
    assert_eq!(told(&shown), ["recorded", "already recorded"]);
    assert_eq!(journal(&p, &bank).await.0, 60);
}

// IMP-S18 (IMP-036D) — a withdrawal of a recorded fee's date and amount is taken for the fee.
#[tokio::test]
async fn imp_s18_a_withdrawal_taken_for_the_fee() {
    let p = portfolio().await;
    let bank = account(&p, 100).await;
    fee(&p, &bank, "2026-05-03", 20).await;
    let shown = import(&p, &bank, &[DEBITS], &["2026-05-03,Debit,20.00"]).await;
    assert_eq!(told(&shown), ["already recorded"]);
    assert_eq!(
        journal(&p, &bank).await,
        (80, vec![(TransactionType::AccountFee, 20)])
    );
}
