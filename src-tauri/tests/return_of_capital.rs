//! A return of capital through the use cases a person records and reads with: the cash it
//! credits, the cost it lowers, what goes beyond cost, its correction and its removal, and
//! what the performance, the journal and the export make of it (ROC spec, ROC-S1 to ROC-S13).

#[path = "common/portfolio.rs"]
mod portfolio;

use folioneer_lib::context::account::AmountPaid;
use folioneer_lib::context::account::EntryDate;
use folioneer_lib::use_cases::transaction::correction::CorrectionFields;
use folioneer_lib::use_cases::transaction::trade::TradeFigures;
use std::path::Path;
use std::sync::Arc;

use folioneer_lib::context::account::{
    AccountError, CostBasisMethod, JournalFilter, LoweredLot, Transaction,
};
use folioneer_lib::shared::domain::quantity::from_surface;
use folioneer_lib::use_cases::files::data_export::{DataExportUseCase, ExportFormat};
use folioneer_lib::use_cases::performance::account_performance::{
    AccountPerformanceUseCase, PerformancePeriod,
};
use folioneer_lib::use_cases::performance::global_performance::GlobalPerformanceUseCase;
use folioneer_lib::use_cases::portfolio::account_details::{
    AccountDetailsResponse, AccountDetailsUseCase,
};
use folioneer_lib::use_cases::transaction::income::IncomeUseCase;
use folioneer_lib::use_cases::transaction::management_fee::ManagementFeeUseCase;
use folioneer_lib::use_cases::transaction::return_of_capital::{
    ReturnOfCapitalError, ReturnOfCapitalTask, ReturnOfCapitalUseCase,
};
use portfolio::Portfolio;

const EURO: i64 = 1_000_000;
const CENT: i64 = 10_000;
const RATE_OF_ONE: i64 = 1_000_000;

/// One account in euros and the asset its scenario is about.
struct Held {
    p: Portfolio,
    account: String,
    asset: String,
}

impl Held {
    async fn asset(reference: &str, currency: &str) -> Self {
        let p = Portfolio::new().await;
        let account = p.account("Broker", "EUR").await;
        let cash = p.services.asset_service.seed_cash_asset("EUR").await;
        cash.expect("the cash line");
        let asset = p.stock(reference, currency).await;
        Self { p, account, asset }
    }

    /// An account that sells its oldest shares first.
    async fn oldest_first(reference: &str) -> Self {
        let held = Self::asset(reference, "EUR").await;
        held.p
            .services
            .account_service
            .change_cost_basis_method(&held.account, CostBasisMethod::Fifo)
            .await
            .expect("the method");
        held
    }

    /// `shares` bought for `total` euros, the cash deposited the same day.
    async fn bought(&self, date: &str, shares: i64, total: i64) -> Transaction {
        self.deposited(date, total).await;
        self.bought_with_the_cash(date, shares, total).await
    }

    async fn deposited(&self, date: &str, euros: i64) {
        self.p
            .services
            .account_service
            .record_deposit(
                &self.account,
                EntryDate::on_the_day(day(date)),
                euros * EURO,
                None,
            )
            .await
            .expect("a deposit");
    }

    /// `shares` bought for `total` euros out of the cash the account holds.
    async fn bought_with_the_cash(&self, date: &str, shares: i64, total: i64) -> Transaction {
        self.p
            .trade()
            .buy_holding(
                &self.account,
                TradeFigures {
                    asset_id: self.asset.clone(),
                    date: EntryDate::on_the_day(day(date)),
                    quantity: from_surface(shares * EURO),
                    unit_price: 0,
                    exchange_rate: Some(RATE_OF_ONE),
                    fees: 0,
                    total_amount: Some(total * EURO),
                    note: None,
                },
            )
            .await
            .expect("a purchase")
    }

    async fn sold(&self, date: &str, shares: i64, total: i64) -> Transaction {
        self.p
            .trade()
            .sell_holding(
                &self.account,
                TradeFigures {
                    asset_id: self.asset.clone(),
                    date: EntryDate::on_the_day(day(date)),
                    quantity: from_surface(shares * EURO),
                    unit_price: 0,
                    exchange_rate: Some(RATE_OF_ONE),
                    fees: 0,
                    total_amount: Some(total * EURO),
                    note: None,
                },
            )
            .await
            .expect("a sale")
    }

    fn returns(&self) -> ReturnOfCapitalUseCase {
        ReturnOfCapitalUseCase::new(
            Arc::clone(&self.p.services.account_service),
            Arc::clone(&self.p.services.asset_service) as _,
        )
    }

    /// A return of capital of `amount` (micro-units) in the account's currency.
    async fn paid_back(
        &self,
        date: &str,
        amount: i64,
    ) -> Result<Transaction, ReturnOfCapitalError> {
        let accounts = &self.p.services.account_service;
        let account = accounts.get_by_id(&self.account).await;
        let account = account.expect("the account").expect("the account");
        self.returns()
            .record_return_of_capital(
                &self.account,
                self.asset.clone(),
                EntryDate::on_the_day(day(date)),
                AmountPaid::new(amount, Some(account.currency), None),
                None,
            )
            .await
    }

    async fn page(&self) -> AccountDetailsResponse {
        AccountDetailsUseCase::new(
            Arc::clone(&self.p.services.account_service),
            Arc::clone(&self.p.services.asset_service) as _,
            Arc::clone(&self.p.services.currency_service),
        )
        .get_account_details(&self.account, None)
        .await
        .expect("the account's page")
    }

    /// The asset among the positions held: its average price and its realized gain.
    async fn position(&self) -> (i64, i64) {
        let page = self.page().await;
        let line = page.holdings.into_iter().find(|h| h.asset_id == self.asset);
        let line = line.expect("the position is held");
        (line.average_price, line.realized_pnl)
    }

    /// The asset among the closed positions: its closing date and its realized gain.
    async fn closed(&self) -> (String, i64) {
        let page = self.page().await;
        let line = page
            .closed_holdings
            .into_iter()
            .find(|h| h.asset_id == self.asset);
        let line = line.expect("the position is closed");
        (line.last_sold_date.to_string(), line.realized_pnl)
    }

    /// The account's cash, after its last transaction.
    async fn cash(&self) -> i64 {
        let journal = self
            .p
            .services
            .account_service
            .get_account_journal(&self.account, &JournalFilter::default())
            .await
            .expect("the journal");
        journal.rows.last().map_or(0, |row| row.cash_balance)
    }

    async fn count(&self) -> usize {
        self.p
            .services
            .account_service
            .get_all_transactions_for_account(&self.account)
            .await
            .expect("the transactions")
            .len()
    }

    fn performance(&self) -> AccountPerformanceUseCase {
        AccountPerformanceUseCase::new(
            Arc::clone(&self.p.services.account_service),
            Arc::clone(&self.p.services.asset_service) as _,
            Arc::clone(&self.p.services.currency_service),
        )
    }
}

fn day(date: &str) -> jiff::civil::Date {
    date.parse().expect("a date written YYYY-MM-DD")
}

fn february(rows: &[PerformancePeriod]) -> PerformancePeriod {
    let row = rows
        .iter()
        .find(|row| (row.year, row.month) == (2026, Some(2)));
    row.cloned().expect("February 2026")
}

fn account_error(refused: ReturnOfCapitalError) -> AccountError {
    match refused {
        ReturnOfCapitalError::Account(error) => error,
        ReturnOfCapitalError::UseCase(task) => panic!("the use case refused: {task}"),
    }
}

#[tokio::test]
async fn roc_s1_a_company_pays_back_part_of_its_capital() {
    let maud = Held::asset("ARDENT", "EUR").await;
    maud.bought("2026-01-12", 100, 2_000).await;
    IncomeUseCase::new(
        Arc::clone(&maud.p.services.account_service),
        Arc::clone(&maud.p.services.asset_service) as _,
    )
    .record_dividend(
        &maud.account,
        maud.asset.clone(),
        EntryDate::on_the_day(day("2026-02-02")),
        AmountPaid::new(50 * EURO, None, Some(RATE_OF_ONE)),
        None,
    )
    .await
    .expect("a dividend");
    let cash_before = maud.cash().await;

    let recorded = maud.paid_back("2026-03-02", 30 * EURO).await;

    let recorded = recorded.expect("a return of capital");
    assert_eq!(maud.cash().await - cash_before, 30 * EURO);
    assert_eq!(maud.position().await, (19 * EURO + 70 * CENT, 0));
    assert_eq!(recorded.realized_pnl, Some(0));
    let page = maud.page().await;
    assert_eq!(page.total_dividends_received, 50 * EURO);
    assert_eq!(page.holdings[0].quantity, "100");
}

#[tokio::test]
async fn roc_s2_more_than_the_shares_cost() {
    let basile = Held::asset("BOREALIS", "EUR").await;
    basile.bought("2026-02-03", 200, 380).await;

    let recorded = basile.paid_back("2026-03-16", 500 * EURO).await;

    let recorded = recorded.expect("a return of capital");
    assert_eq!(recorded.realized_pnl, Some(120 * EURO));
    assert_eq!(basile.position().await, (0, 120 * EURO));
}

#[tokio::test]
async fn roc_s3_a_sale_after_it() {
    let nadege = Held::asset("ARDENT", "EUR").await;
    nadege.bought("2026-01-12", 100, 2_000).await;
    nadege
        .paid_back("2026-03-02", 30 * EURO)
        .await
        .expect("a return of capital");

    let sale = nadege.sold("2026-04-01", 50, 1_100).await;

    assert_eq!(sale.realized_pnl, Some(115 * EURO));
    assert_eq!(nadege.position().await, (19 * EURO + 70 * CENT, 115 * EURO));
}

#[tokio::test]
async fn roc_s4_two_purchases_on_an_account_that_sells_its_oldest_shares_first() {
    let dimitri = Held::oldest_first("CASCADE").await;
    dimitri.bought("2026-01-12", 100, 150).await;
    dimitri.bought("2026-02-09", 50, 900).await;

    let recorded = dimitri.paid_back("2026-03-02", 300 * EURO).await;

    let recorded = recorded.expect("a return of capital");
    assert_eq!(recorded.realized_pnl, Some(50 * EURO));
    let lots = dimitri
        .p
        .services
        .account_service
        .holding_lots(&dimitri.account, &dimitri.asset)
        .await
        .expect("the lots");
    let costs: Vec<i64> = lots.lots.iter().map(|lot| lot.cost).collect();
    assert_eq!(costs, vec![0, 800 * EURO]);
    assert_eq!(dimitri.position().await.1, 50 * EURO);
}

#[tokio::test]
async fn roc_s5_paid_after_everything_was_sold() {
    let felix = Held::asset("ARDENT", "EUR").await;
    felix.bought("2026-01-12", 100, 2_000).await;
    felix.sold("2026-03-10", 100, 2_100).await;
    let (cash_before, (_, gain_before)) = (felix.cash().await, felix.closed().await);

    let recorded = felix.paid_back("2026-06-15", 40 * EURO).await;

    let recorded = recorded.expect("a return of capital");
    assert_eq!(recorded.realized_pnl, Some(40 * EURO));
    assert_eq!(felix.cash().await - cash_before, 40 * EURO);
    assert_eq!(
        felix.closed().await,
        ("2026-03-10".to_string(), gain_before + 40 * EURO)
    );
    assert!(felix
        .page()
        .await
        .holdings
        .iter()
        .all(|h| h.asset_id != felix.asset));
}

#[tokio::test]
async fn roc_s6_an_asset_never_held() {
    let garance = Held::asset("ARDENT", "EUR").await;
    garance.bought("2026-01-12", 100, 2_000).await;
    let (count_before, cash_before) = (garance.count().await, garance.cash().await);

    let refused = garance.paid_back("2026-01-05", 30 * EURO).await;

    let refused = account_error(refused.expect_err("a refusal"));
    assert!(matches!(
        refused,
        AccountError::ReturnOfCapitalBeforeHolding
    ));
    assert_eq!(garance.count().await, count_before);
    assert_eq!(garance.cash().await, cash_before);
}

#[tokio::test]
async fn roc_s7_paid_in_dollars() {
    let hector = Held::asset("CASCADE", "USD").await;
    hector.deposited("2026-01-12", 500).await;
    hector
        .p
        .trade()
        .buy_holding(
            &hector.account,
            TradeFigures {
                asset_id: hector.asset.clone(),
                date: EntryDate::on_the_day(day("2026-01-12")),
                quantity: from_surface(10 * EURO),
                unit_price: 0,
                exchange_rate: Some(800_000),
                fees: 0,
                total_amount: Some(500 * EURO),
                note: None,
            },
        )
        .await
        .expect("a purchase");
    let cash_before = hector.cash().await;

    let recorded = hector
        .returns()
        .record_return_of_capital(
            &hector.account,
            hector.asset.clone(),
            EntryDate::on_the_day(day("2026-03-02")),
            AmountPaid::new(45 * EURO, Some("USD".to_string()), Some(920_000)),
            None,
        )
        .await;

    let recorded = recorded.expect("a return of capital");
    assert_eq!(hector.cash().await - cash_before, 41 * EURO + 40 * CENT);
    assert_eq!(hector.position().await.0, 45 * EURO + 86 * CENT);
    assert_eq!(recorded.received_amount, Some(45 * EURO));
    assert_eq!(recorded.received_currency.as_deref(), Some("USD"));
}

#[tokio::test]
async fn roc_s8_a_wrong_amount() {
    let irene = Held::asset("ARDENT", "EUR").await;
    irene.bought("2026-01-12", 100, 2_000).await;
    let recorded = irene
        .paid_back("2026-03-02", 300 * EURO)
        .await
        .expect("a return of capital");
    assert_eq!(irene.position().await.0, 17 * EURO);
    let cash_before = irene.cash().await;

    let corrected = irene
        .returns()
        .correct_return_of_capital(
            &irene.account,
            &recorded.id,
            EntryDate::on_the_day(day("2026-03-02")),
            AmountPaid::new(30 * EURO, None, Some(RATE_OF_ONE)),
            None,
        )
        .await;

    let corrected = corrected.expect("a correction");
    assert_eq!(corrected.id, recorded.id);
    assert_eq!(cash_before - irene.cash().await, 270 * EURO);
    assert_eq!(irene.position().await.0, 19 * EURO + 70 * CENT);
}

#[tokio::test]
async fn roc_s9_its_cash_already_spent() {
    let joel = Held::asset("ARDENT", "EUR").await;
    joel.p
        .opened(&joel.account, &joel.asset, "2026-01-12", 100, 20)
        .await;
    let recorded = joel
        .paid_back("2026-03-02", 30 * EURO)
        .await
        .expect("a return of capital");
    joel.bought_with_the_cash("2026-03-05", 1, 30).await;
    let count_before = joel.count().await;

    let refused = joel
        .p
        .recording()
        .cancel_transaction(&joel.account, &recorded.id)
        .await;

    assert!(matches!(
        refused.expect_err("a refusal"),
        AccountError::InsufficientCash { .. }
    ));
    assert_eq!(joel.count().await, count_before);
}

#[tokio::test]
async fn roc_s10_the_purchase_moved_after_it() {
    let katia = Held::asset("ARDENT", "EUR").await;
    let purchase = katia.bought("2026-01-12", 100, 2_000).await;
    katia
        .paid_back("2026-05-04", 30 * EURO)
        .await
        .expect("a return of capital");

    let refused = katia
        .p
        .recording()
        .correct_transaction(
            &katia.account,
            &purchase.id,
            CorrectionFields {
                date: EntryDate::on_the_day(day("2026-06-01")),
                quantity: from_surface(100 * EURO),
                unit_price: 0,
                currency: None,
                exchange_rate: Some(RATE_OF_ONE),
                fees: 0,
                total: Some(2_000 * EURO),
                note: None,
            },
        )
        .await;

    assert!(matches!(
        refused.expect_err("a refusal"),
        AccountError::ReturnOfCapitalBeforeHolding
    ));
    let transactions = katia
        .p
        .services
        .account_service
        .get_all_transactions_for_account(&katia.account)
        .await
        .expect("the transactions");
    let stored = transactions.iter().find(|t| t.id == purchase.id);
    let stored = stored.expect("the purchase");
    assert_eq!(stored.date, day("2026-01-12"));
}

#[tokio::test]
async fn roc_s11_a_month_with_nothing_but_a_return_of_capital() {
    let ludo = Held::asset("ARDENT", "EUR").await;
    ludo.p
        .opened(&ludo.account, &ludo.asset, "2026-01-05", 100, 20)
        .await;
    ludo.p.priced(&ludo.asset, "2026-01-31", 21.0).await;
    ludo.paid_back("2026-02-10", 30 * EURO)
        .await
        .expect("a return of capital");
    ludo.p.priced(&ludo.asset, "2026-02-28", 20.7).await;

    let performance = ludo.performance();
    let of_the_account = performance
        .get_account_performance(&ludo.account, None)
        .await
        .expect("the account's performance");
    let of_ardent = performance
        .get_account_performance(&ludo.account, Some(&ludo.asset))
        .await
        .expect("Ardent's performance");

    let account = february(&of_the_account.monthly);
    assert_eq!(account.end_value, 2_100 * EURO);
    assert_eq!(account.previous_value, 2_100 * EURO);
    assert_eq!(
        (
            account.pnl,
            account.dividends,
            account.cash_flow,
            account.asset_flow
        ),
        (0, 0, 0, 0)
    );
    let ardent = february(&of_ardent.monthly);
    assert_eq!(ardent.cash_flow, -30 * EURO);
    assert_eq!(ardent.dividends, 0);
    let over_the_month = ardent.period_over_period.expect("the month's return");
    assert_eq!((over_the_month.gain, over_the_month.pct), (0, Some(0)));
}

#[tokio::test]
async fn roc_s12_the_return_of_capital_in_the_export() {
    let octave = Held::oldest_first("ARDENT").await;
    octave.bought("2026-01-12", 60, 1_200).await;
    octave.bought("2026-02-09", 40, 800).await;
    let recorded = octave
        .paid_back("2026-03-02", 30 * EURO)
        .await
        .expect("a return of capital");

    let out = tempfile::tempdir().expect("a folder");
    let report = DataExportUseCase::new(
        Arc::clone(&octave.p.services.account_service),
        Arc::clone(&octave.p.services.asset_service) as _,
        Arc::clone(&octave.p.services.currency_service),
    )
    .export(ExportFormat::Json, out.path())
    .await
    .expect("exported");

    let written = std::fs::read_to_string(Path::new(&report.written_to)).expect("the file");
    let export: serde_json::Value = serde_json::from_str(&written).expect("JSON");
    let rows = export["transactions"].as_array().expect("transactions");
    let line = rows.iter().find(|row| row["id"] == recorded.id.as_str());
    let line = line.expect("the return of capital's line");
    let given = |column: &str| line[column].as_str().map(str::to_string);
    assert_eq!(given("type").as_deref(), Some("ReturnOfCapital"));
    assert_eq!(given("quantity").as_deref(), Some("0"));
    assert_eq!(given("received_amount").as_deref(), Some("30"));
    assert_eq!(given("received_currency").as_deref(), Some("EUR"));
    assert_eq!(given("exchange_rate").as_deref(), Some("1"));
    assert_eq!(given("total_amount").as_deref(), Some("30"));
    assert_eq!(given("realized_pnl").as_deref(), Some("0"));
    assert_eq!(given("quantity_held").as_deref(), Some("100"));
    assert_eq!(given("cost_before").as_deref(), Some("2000"));
    assert_eq!(given("cost_lowered").as_deref(), Some("30"));
    assert_eq!(line["unit_price"], serde_json::Value::Null);
    assert_eq!(line["dividend_amount"], serde_json::Value::Null);
    let lots: Vec<(String, String)> = export["lots"]
        .as_array()
        .expect("lots")
        .iter()
        .filter(|lot| lot["transaction_id"] == recorded.id.as_str())
        .map(|lot| {
            let text = |column: &str| lot[column].as_str().unwrap_or_default().to_string();
            (text("quantity_taken"), text("cost_taken"))
        })
        .collect();
    assert_eq!(
        lots,
        vec![
            ("0".to_string(), "18".to_string()),
            ("0".to_string(), "12".to_string())
        ]
    );
    // A purchase's line leaves the return of capital's columns empty.
    let purchase = rows.iter().find(|row| row["type"] == "Purchase");
    let purchase = purchase.expect("a purchase's line");
    for column in [
        "received_amount",
        "received_currency",
        "quantity_held",
        "cost_before",
    ] {
        assert_eq!(purchase[column], serde_json::Value::Null, "{column}");
    }
}

#[tokio::test]
async fn roc_s13_a_payment_on_a_holding_its_fees_emptied() {
    let sabine = Held::asset("HORIZON", "EUR").await;
    sabine
        .p
        .services
        .account_service
        .update(
            sabine.account.clone(),
            "Broker".into(),
            String::new(),
            "EUR".into(),
            true,
        )
        .await
        .expect("management fees on");
    sabine
        .p
        .opened(&sabine.account, &sabine.asset, "2023-05-02", 10, 10)
        .await;
    ManagementFeeUseCase::new(
        Arc::clone(&sabine.p.services.account_service),
        Arc::clone(&sabine.p.services.asset_service) as _,
        Arc::clone(&sabine.p.services.fee_schedules),
    )
    .record_management_fee_entry(
        &sabine.account,
        sabine.asset.clone(),
        EntryDate::on_the_day(day("2026-06-30")),
        None,
        Some(0),
        None,
    )
    .await
    .expect("a fee");
    let (cash_before, closed_before) = (sabine.cash().await, sabine.closed().await);

    let recorded = sabine.paid_back("2026-09-01", 5 * EURO).await;

    let recorded = recorded.expect("a return of capital");
    assert_eq!(recorded.realized_pnl, Some(5 * EURO));
    assert_eq!(sabine.cash().await - cash_before, 5 * EURO);
    assert_eq!(
        sabine.closed().await,
        (closed_before.0, closed_before.1 + 5 * EURO)
    );
}

// ROC-050 / TXL-060 — the journal's row carries the total received, its currency, the cash it
// brought in and what the replay computes at its place.
#[tokio::test]
async fn roc_050_the_journal_row_carries_its_raw_values() {
    let octave = Held::oldest_first("ARDENT").await;
    octave.bought("2026-01-12", 60, 1_200).await;
    octave.bought("2026-02-09", 40, 800).await;
    let recorded = octave
        .paid_back("2026-03-02", 30 * EURO)
        .await
        .expect("a return of capital");

    let journal = octave
        .p
        .services
        .account_service
        .get_account_journal(&octave.account, &JournalFilter::default())
        .await
        .expect("the journal");

    let row = journal
        .rows
        .iter()
        .find(|row| row.transaction.id == recorded.id);
    let row = row.expect("its row");
    assert_eq!(row.transaction.quantity, "30");
    assert_eq!(row.transaction.received_amount, Some(30 * EURO));
    assert_eq!(row.transaction.received_currency.as_deref(), Some("EUR"));
    assert_eq!(row.transaction.realized_pnl, Some(0));
    assert_eq!((row.cash_in, row.cash_out), (Some(30 * EURO), None));
    let found = row.return_of_capital.as_ref().expect("its computed values");
    assert_eq!(found.quantity_held, "100");
    assert_eq!(
        (found.cost_before, found.cost_lowered),
        (2_000 * EURO, 30 * EURO)
    );
    assert_eq!(
        found.lots,
        vec![
            LoweredLot {
                acquired_on: day("2026-01-12"),
                cost_lowered: 18 * EURO
            },
            LoweredLot {
                acquired_on: day("2026-02-09"),
                cost_lowered: 12 * EURO
            },
        ]
    );
    assert!(journal
        .rows
        .iter()
        .filter(|row| row.transaction.id != recorded.id)
        .all(|row| row.return_of_capital.is_none()));
}

// ROC-031 — a sale recorded afterwards, dated before it, leaves it with nothing held: it is
// accepted, and what the return of capital realizes is recomputed and stored.
#[tokio::test]
async fn roc_031_a_sale_dated_before_it_is_accepted_and_recomputes_it() {
    let held = Held::asset("ARDENT", "EUR").await;
    held.bought("2026-01-12", 100, 2_000).await;
    let recorded = held
        .paid_back("2026-05-04", 30 * EURO)
        .await
        .expect("a return of capital");

    held.sold("2026-03-10", 100, 2_000).await;

    let transactions = held
        .p
        .services
        .account_service
        .get_all_transactions_for_account(&held.account)
        .await
        .expect("the transactions");
    let stored = transactions.iter().find(|t| t.id == recorded.id);
    let stored = stored.expect("the return of capital");
    assert_eq!(stored.realized_pnl, Some(30 * EURO));
    assert_eq!(held.closed().await.1, 30 * EURO);
}

// ROC-040 — removed, the cost and the cash are what they were.
#[tokio::test]
async fn roc_040_removed_the_cost_and_the_cash_are_what_they_were() {
    let held = Held::asset("ARDENT", "EUR").await;
    held.bought("2026-01-12", 100, 2_000).await;
    let cash_before = held.cash().await;
    let recorded = held
        .paid_back("2026-03-02", 30 * EURO)
        .await
        .expect("a return of capital");

    held.p
        .recording()
        .cancel_transaction(&held.account, &recorded.id)
        .await
        .expect("a removal");

    assert_eq!(held.cash().await, cash_before);
    assert_eq!(held.position().await, (20 * EURO, 0));
}

// ROC-010 — an unknown account, an unknown asset and a Cash Asset are each refused with
// their own error; so are a rate other than one between the same currencies and no rate
// between two.
#[tokio::test]
async fn roc_010_what_it_names_is_refused_with_a_specific_error() {
    let held = Held::asset("ARDENT", "EUR").await;
    held.bought("2026-01-12", 100, 2_000).await;
    let dollars = held.p.stock("CASCADE", "USD").await;
    let record = |account: &str, asset: &str, currency: &str, rate: Option<i64>| {
        let currency = Some(currency.to_string());
        let (account, asset) = (account.to_string(), asset.to_string());
        let returns = held.returns();
        async move {
            returns
                .record_return_of_capital(
                    &account,
                    asset,
                    EntryDate::on_the_day(day("2026-03-02")),
                    AmountPaid::new(30 * EURO, currency, rate),
                    None,
                )
                .await
                .expect_err("a refusal")
        }
    };
    let one = Some(RATE_OF_ONE);

    assert!(matches!(
        record("no-such-account", &held.asset, "EUR", one).await,
        ReturnOfCapitalError::Account(AccountError::AccountNotFound { .. })
    ));
    assert!(matches!(
        record(&held.account, "no-such-asset", "EUR", one).await,
        ReturnOfCapitalError::UseCase(ReturnOfCapitalTask::AssetNotFound)
    ));
    assert!(matches!(
        record(&held.account, "system-cash-eur", "EUR", one).await,
        ReturnOfCapitalError::UseCase(ReturnOfCapitalTask::ReturnOfCapitalOnCashAsset)
    ));
    assert!(matches!(
        record(&held.account, &held.asset, "EUR", Some(920_000)).await,
        ReturnOfCapitalError::Account(AccountError::ExchangeRateNotOne)
    ));
    assert!(matches!(
        record(&held.account, &dollars, "USD", None).await,
        ReturnOfCapitalError::Account(AccountError::ExchangeRateMissing { .. })
    ));
}

// ROC-010 — between two currencies a total said to be in the account's is credited as it is.
#[tokio::test]
async fn roc_010_a_total_in_the_accounts_currency_is_credited_as_it_is() {
    let hector = Held::asset("CASCADE", "USD").await;
    hector
        .p
        .opened(&hector.account, &hector.asset, "2026-01-12", 10, 50)
        .await;

    let recorded = hector.paid_back("2026-03-02", 41 * EURO + 40 * CENT).await;

    let recorded = recorded.expect("a return of capital");
    assert_eq!(recorded.received_currency.as_deref(), Some("EUR"));
    assert_eq!(recorded.total_amount, 41 * EURO + 40 * CENT);
}

// ROC-030 — a correction names a return of capital of the account: anything else is refused
// as not found.
#[tokio::test]
async fn roc_030_a_correction_of_what_is_no_return_of_capital_is_refused() {
    let held = Held::asset("ARDENT", "EUR").await;
    let purchase = held.bought("2026-01-12", 100, 2_000).await;
    let correct = |id: String| {
        let (returns, account) = (held.returns(), held.account.clone());
        async move {
            returns
                .correct_return_of_capital(
                    &account,
                    &id,
                    EntryDate::on_the_day(day("2026-03-02")),
                    AmountPaid::new(30 * EURO, None, Some(RATE_OF_ONE)),
                    None,
                )
                .await
                .expect_err("a refusal")
        }
    };
    let transactions = held
        .p
        .services
        .account_service
        .get_all_transactions_for_account(&held.account)
        .await
        .expect("the transactions");
    let deposit = transactions.iter().find(|t| t.id != purchase.id);
    let deposit = deposit.expect("the deposit").id.clone();
    for id in [purchase.id, deposit, "no-such-transaction".to_string()] {
        assert!(matches!(
            correct(id).await,
            ReturnOfCapitalError::Account(AccountError::TransactionNotFound)
        ));
    }
}

// TRX-061 / ROC-030 — the correction every transaction takes recomputes a return of capital as
// its own does: a typed total is ignored, and the currency said decides.
#[tokio::test]
async fn trx_061_the_generic_correction_recomputes_a_return_of_capital() {
    let hector = Held::asset("CASCADE", "USD").await;
    hector
        .p
        .opened(&hector.account, &hector.asset, "2026-01-12", 10, 50)
        .await;
    let recorded = hector
        .paid_back("2026-03-02", 300 * EURO)
        .await
        .expect("a return of capital");
    let cash_before = hector.cash().await;

    let corrected = hector
        .p
        .recording()
        .correct_transaction(
            &hector.account,
            &recorded.id,
            CorrectionFields {
                date: EntryDate::on_the_day(day("2026-03-03")),
                quantity: 45 * EURO,
                unit_price: 0,
                currency: Some("USD".to_string()),
                exchange_rate: Some(920_000),
                fees: 0,
                total: Some(999 * EURO),
                note: Some("in dollars".to_string()),
            },
        )
        .await;

    let corrected = corrected.expect("a correction");
    assert_eq!(corrected.id, recorded.id);
    assert_eq!(corrected.date, day("2026-03-03"));
    assert_eq!(corrected.total_amount, 41 * EURO + 40 * CENT);
    assert_eq!(corrected.received_amount, Some(45 * EURO));
    assert_eq!(corrected.received_currency.as_deref(), Some("USD"));
    assert_eq!(
        cash_before - hector.cash().await,
        300 * EURO - (41 * EURO + 40 * CENT)
    );
}

// CBM-030 — a change of method recomputes what a return of capital realizes: none of ROC-S4's
// under the weighted average, 50.00 once the oldest shares are sold first.
#[tokio::test]
async fn cbm_030_a_method_change_recomputes_what_a_return_of_capital_realizes() {
    let dimitri = Held::asset("CASCADE", "EUR").await;
    dimitri.bought("2026-01-12", 100, 150).await;
    dimitri.bought("2026-02-09", 50, 900).await;
    let recorded = dimitri
        .paid_back("2026-03-02", 300 * EURO)
        .await
        .expect("a return of capital");
    assert_eq!(recorded.realized_pnl, Some(0));

    dimitri
        .p
        .services
        .account_service
        .change_cost_basis_method(&dimitri.account, CostBasisMethod::Fifo)
        .await
        .expect("the method");

    let transactions = dimitri
        .p
        .services
        .account_service
        .get_all_transactions_for_account(&dimitri.account)
        .await
        .expect("the transactions");
    let stored = transactions.iter().find(|t| t.id == recorded.id);
    let stored = stored.expect("the return of capital");
    assert_eq!(stored.realized_pnl, Some(50 * EURO));
    assert_eq!(dimitri.position().await.1, 50 * EURO);
}

// CSH-082 — a return of capital is a credit of its day: it funds a purchase of that day
// entered before it.
#[tokio::test]
async fn csh_082_a_return_of_capital_funds_a_purchase_entered_before_it() {
    let joel = Held::asset("ARDENT", "EUR").await;
    joel.p
        .opened(&joel.account, &joel.asset, "2026-01-12", 100, 20)
        .await;
    joel.deposited("2026-03-02", 30).await;
    let purchase = joel.bought_with_the_cash("2026-03-02", 1, 30).await;
    joel.paid_back("2026-03-02", 30 * EURO)
        .await
        .expect("a return of capital");
    let transactions = joel
        .p
        .services
        .account_service
        .get_all_transactions_for_account(&joel.account)
        .await
        .expect("the transactions");
    let deposit = transactions.iter().find(|t| t.asset_id != joel.asset);
    let deposit = deposit.expect("the deposit").id.clone();

    let removed = joel
        .p
        .recording()
        .cancel_transaction(&joel.account, &deposit)
        .await;

    removed.expect("the return of capital funds the purchase");
    assert_eq!(joel.cash().await, 0);
    assert_eq!(joel.count().await, 3, "{}", purchase.id);
}

// PRF-022B / PRF-022C — with no price recorded a holding is worth its cost, as a return of
// capital lowered it: nothing once it took all of it.
#[tokio::test]
async fn prf_022b_an_unpriced_holding_is_worth_the_cost_a_return_of_capital_left() {
    for (shares, cost, paid_back, worth) in [(100, 2_000, 30, 1_970), (200, 380, 500, 0)] {
        let held = Held::asset("ARDENT", "EUR").await;
        held.bought("2026-01-12", shares, cost).await;
        held.paid_back("2026-03-02", paid_back * EURO)
            .await
            .expect("a return of capital");

        let series = held
            .performance()
            .get_account_performance(&held.account, Some(&held.asset))
            .await
            .expect("the position's performance");

        let year = series.yearly.iter().find(|row| row.year == 2026);
        let year = year.expect("2026");
        assert_eq!(year.end_value, worth * EURO, "{paid_back} paid back");
    }
}

// GPF-030 / GPF-040 — in the portfolio a return of capital is no flow; in its asset's read it
// is cash out of the position, converted at the rate of its own date.
#[tokio::test]
async fn gpf_040_a_return_of_capital_is_cash_out_of_its_position_at_its_dates_rate() {
    let p = Portfolio::new().await;
    let account = p.account("Broker", "USD").await;
    let asset = p.stock("CASCADE", "USD").await;
    let held = Held { p, account, asset };
    let currencies = &held.p.services.currency_service;
    currencies
        .declare_currency_pair("USD".into(), "EUR".into())
        .await
        .expect("the pair");
    for (date, rate) in [("2024-01-02", 500_000), ("2024-06-10", 800_000)] {
        currencies
            .record_currency_rate("USD".into(), "EUR".into(), day(date), rate)
            .await
            .expect("a rate");
    }
    held.p
        .opened(&held.account, &held.asset, "2024-01-02", 100, 20)
        .await;
    held.paid_back("2024-06-10", 30 * EURO)
        .await
        .expect("a return of capital");

    let global = GlobalPerformanceUseCase::new(
        Arc::clone(&held.p.services.account_service),
        Arc::clone(&held.p.services.asset_service) as _,
        Arc::clone(&held.p.services.currency_service),
    );
    let of_the_portfolio = global.get_global_performance(None, None).await;
    let of_cascade = global.get_global_performance(None, Some(&held.asset)).await;

    let june = |rows: &[PerformancePeriod]| {
        let row = rows
            .iter()
            .find(|row| (row.year, row.month) == (2024, Some(6)));
        row.cloned().expect("June 2024")
    };
    // 2 000 $ at 0.5 before June, 1 970 $ and 30 $ of cash at 0.8 after: the dollar earned
    // 600 €, in the portfolio where nothing flowed and in Cascade's position, the 24 € out.
    let gain = |row: &PerformancePeriod| row.period_over_period.as_ref().map(|m| m.gain);
    let of_the_portfolio = of_the_portfolio.expect("the portfolio's performance");
    let portfolio = june(&of_the_portfolio.monthly);
    let flows = (portfolio.cash_flow, portfolio.asset_flow);
    assert_eq!((flows, portfolio.dividends), ((0, 0), 0));
    assert_eq!(gain(&portfolio), Some(600 * EURO));
    let of_cascade = of_cascade.expect("Cascade's performance");
    let cascade = june(&of_cascade.monthly);
    assert_eq!(cascade.cash_flow, -24 * EURO);
    assert_eq!(cascade.dividends, 0);
    assert_eq!(gain(&cascade), Some(600 * EURO));
    let since_the_start = of_cascade.yearly.iter().find(|row| row.year == 2024);
    let since_the_start = since_the_start.and_then(|row| row.since_inception.clone());
    let since_the_start = since_the_start.expect("Cascade's return since the start");
    assert_eq!(since_the_start.gain, 600 * EURO);
}

// PRF-085 — a return of capital dated after the position closed stays out of its frozen
// cumulative metrics.
#[tokio::test]
async fn prf_085_a_return_of_capital_after_the_close_leaves_the_frozen_return() {
    let held = Held::asset("ARDENT", "EUR").await;
    held.bought("2024-01-10", 100, 2_000).await;
    held.sold("2024-06-10", 100, 2_200).await;
    held.paid_back("2025-02-10", 40 * EURO)
        .await
        .expect("a return of capital");

    let series = held
        .performance()
        .get_account_performance(&held.account, Some(&held.asset))
        .await
        .expect("Ardent's performance");

    let since_the_start = |year: i32| {
        let row = series.yearly.iter().find(|row| row.year == year);
        let metric = row.and_then(|row| row.since_inception.clone());
        let metric = metric.expect("a return since the start");
        (metric.gain, metric.pct)
    };
    assert_eq!(since_the_start(2024).0, 200 * EURO);
    assert_eq!(since_the_start(2025), since_the_start(2024));
}
