//! The currency of what an asset pays, through the public `folioneer_lib` API over a real
//! in-memory SQLite: a dividend's (DIV-S1 to DIV-S3, DIV-029, DIV-030, DIV-040) and a return
//! of capital's (ROC-010, ROC-030).

#[path = "common/day.rs"]
mod day;

use folioneer_lib::use_cases::transaction::correction::CorrectionFields;
use std::sync::Arc;

use day::day;
use folioneer_lib::context::account::{
    AccountError, AccountService, AmountPaid, EntryDate, SqliteAccountRepository,
    SqliteHoldingRepository, SqliteTransactionRepository, Transaction,
};
use folioneer_lib::context::asset::{
    AssetClass, AssetService, CreateAssetDTO, SqliteAssetCategoryRepository,
    SqliteAssetPriceRepository, SqliteAssetRepository, SYSTEM_CATEGORY_ID,
};
use folioneer_lib::shared::domain::quantity::from_surface;
use folioneer_lib::use_cases::transaction::correction::CorrectionUseCase;
use folioneer_lib::use_cases::transaction::income::{DividendError, IncomeUseCase};
use folioneer_lib::use_cases::transaction::return_of_capital::ReturnOfCapitalUseCase;

const M: i64 = 1_000_000;
const PAID_ON: &str = "2026-03-02";

fn on(date: &str) -> EntryDate {
    EntryDate::on_the_day(day(date))
}

/// An amount of 80.00.
fn eighty(currency: &str, rate: Option<i64>) -> AmountPaid {
    AmountPaid::new(80 * M, Some(currency.to_string()), rate)
}

/// An account in euros holding ten shares of Cascade, in dollars, and no cash.
struct Desk {
    accounts: Arc<AccountService>,
    income: IncomeUseCase,
    returns: ReturnOfCapitalUseCase,
    correction: CorrectionUseCase,
    account: String,
    cascade: String,
}

async fn desk() -> Desk {
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .expect("a pool");
    sqlx::migrate!("./migrations")
        .run(&pool)
        .await
        .expect("migrated");
    let accounts = Arc::new(AccountService::new(
        Box::new(SqliteAccountRepository::new(pool.clone())),
        Box::new(SqliteHoldingRepository::new(pool.clone())),
        Box::new(SqliteTransactionRepository::new(pool.clone())),
    ));
    let assets = Arc::new(AssetService::new(
        Box::new(SqliteAssetRepository::new(pool.clone())),
        Box::new(SqliteAssetCategoryRepository::new(pool.clone())),
        Box::new(SqliteAssetPriceRepository::new(pool.clone())),
    ));
    let account = accounts
        .create("Bank".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .expect("an account")
        .id;
    let cascade = assets
        .create_asset(CreateAssetDTO {
            kind: None,
            name: "Cascade".to_string(),
            reference: "CSC".to_string(),
            isin: None,
            class: AssetClass::Stocks,
            currency: "USD".to_string(),
            risk_level: 2,
            category_id: SYSTEM_CATEGORY_ID.to_string(),
            exchange: None,
            interest_bearing: false,
        })
        .await
        .expect("an asset")
        .id;
    accounts
        .open_holding(
            &account,
            cascade.clone(),
            on("2026-01-05"),
            from_surface(10 * M),
            1_000 * M,
            900_000,
        )
        .await
        .expect("held");
    Desk {
        income: IncomeUseCase::new(accounts.clone(), assets.clone()),
        returns: ReturnOfCapitalUseCase::new(accounts.clone(), assets.clone()),
        correction: CorrectionUseCase::new(accounts.clone(), assets.clone()),
        accounts,
        account,
        cascade,
    }
}

impl Desk {
    async fn pay(&self, paid: AmountPaid) -> Result<Transaction, DividendError> {
        self.income
            .record_dividend(&self.account, self.cascade.clone(), on(PAID_ON), paid, None)
            .await
    }

    /// The dividend corrected to 80.00 in `currency`, at `rate`, each left out when none.
    async fn correct(
        &self,
        dividend: &Transaction,
        currency: Option<&str>,
        rate: Option<i64>,
    ) -> Result<Transaction, AccountError> {
        let currency = currency.map(str::to_string);
        self.correction
            .correct_transaction(
                &self.account,
                &dividend.id,
                CorrectionFields {
                    date: on(PAID_ON),
                    quantity: 80 * M,
                    unit_price: dividend.unit_price,
                    currency,
                    exchange_rate: rate,
                    fees: 0,
                    total: None,
                    note: None,
                },
            )
            .await
    }

    async fn stored(&self, id: &str) -> Transaction {
        let read = self.accounts.get_transaction_by_id(id).await;
        read.expect("read").expect("recorded")
    }

    /// The account's cash, micro-units; zero until it has any.
    async fn cash(&self) -> i64 {
        let holdings = self.accounts.get_holdings_for_account(&self.account).await;
        let cash = holdings.expect("holdings").into_iter();
        let cash = cash.filter(|held| held.asset_id != self.cascade);
        cash.map(|held| held.quantity).sum()
    }
}

/// What a dividend kept: its amount, its currency, its rate and the cash it credited.
fn figures(dividend: &Transaction) -> (Option<i64>, Option<&str>, i64, i64) {
    (
        dividend.dividend_amount,
        dividend.dividend_currency.as_deref(),
        dividend.exchange_rate,
        dividend.total_amount,
    )
}

// DIV-S1 (DIV-029) — 73.60 € received from a share in dollars: no rate asked, credited as given.
#[tokio::test]
async fn div_s1_a_dividend_paid_in_euros_takes_no_rate() {
    let desk = desk().await;
    let paid = AmountPaid::new(73_600_000, Some("EUR".to_string()), None);
    let dividend = desk.pay(paid).await.expect("recorded");
    assert_eq!(
        figures(&desk.stored(&dividend.id).await),
        (Some(73_600_000), Some("EUR"), M, 73_600_000)
    );
    assert_eq!(desk.cash().await, 73_600_000);
}

// DIV-S2 (DIV-030, DIV-040) — 80.00 $ the day the rate is 1 are read back in dollars, and a
// correction that says no currency leaves them so.
#[tokio::test]
async fn div_s2_a_dividend_at_a_rate_of_one_stays_in_dollars() {
    let desk = desk().await;
    let dividend = desk.pay(eighty("USD", Some(M))).await.expect("recorded");
    let in_dollars = (Some(80 * M), Some("USD"), M, 80 * M);
    assert_eq!(figures(&desk.stored(&dividend.id).await), in_dollars);
    assert_eq!(desk.cash().await, 80 * M);
    let corrected = desk.correct(&dividend, None, None).await;
    let corrected = corrected.expect("corrected");
    assert_eq!(figures(&corrected), in_dollars);
}

// DIV-S3 (DIV-040, DIV-029) — 80.00 € that were 80.00 $ at 0.92: the currency corrected with
// its rate, the cash follows; without its rate, or back in euros with one, refused.
#[tokio::test]
async fn div_s3_the_wrong_currency_is_corrected_with_its_rate() {
    let desk = desk().await;
    let dividend = desk.pay(eighty("EUR", None)).await.expect("recorded");
    assert_eq!(desk.cash().await, 80 * M);
    let no_rate = desk.correct(&dividend, Some("USD"), None).await;
    assert!(matches!(
        no_rate,
        Err(AccountError::ExchangeRateMissing { .. })
    ));
    let corrected = desk.correct(&dividend, Some("USD"), Some(920_000)).await;
    let corrected = corrected.expect("corrected");
    let in_dollars = (Some(80 * M), Some("USD"), 920_000, 73_600_000);
    assert_eq!(figures(&corrected), in_dollars);
    assert_eq!(desk.cash().await, 73_600_000);

    // Neither said, both are kept.
    let kept = desk.correct(&corrected, None, None).await.expect("kept");
    assert_eq!(figures(&kept), in_dollars);
    let rated = desk.correct(&kept, Some("EUR"), Some(M)).await;
    assert!(matches!(rated, Err(AccountError::PaymentTakesNoRate)));
    let back = desk.correct(&kept, Some("EUR"), None).await;
    let back = back.expect("back in euros");
    let in_euros = (Some(80 * M), Some("EUR"), M, 80 * M);
    assert_eq!(figures(&back), in_euros);
}

// DIV-029 — a dividend that says no currency, or neither of the two, is refused, and nothing is
// credited.
#[tokio::test]
async fn div_029_a_currency_missing_or_neither_is_refused() {
    let desk = desk().await;
    let missing = desk.pay(AmountPaid::new(80 * M, None, Some(M))).await;
    assert!(matches!(
        missing,
        Err(DividendError::Account(
            AccountError::PaymentCurrencyMissing { .. }
        ))
    ));
    let neither = desk.pay(eighty("GBP", Some(M))).await;
    assert!(matches!(
        neither,
        Err(DividendError::Account(
            AccountError::PaymentCurrencyNeither { .. }
        ))
    ));
    assert_eq!(desk.cash().await, 0);
}

// ROC-010 / ROC-030 — a return of capital keeps its currency at a rate of 1, and is corrected to
// the other as a dividend is.
#[tokio::test]
async fn roc_030_a_return_of_capital_keeps_and_changes_its_currency() {
    let desk = desk().await;
    let (account, cascade) = (&desk.account, desk.cascade.clone());
    let recorded = desk
        .returns
        .record_return_of_capital(account, cascade, on(PAID_ON), eighty("USD", Some(M)), None)
        .await
        .expect("recorded");
    assert_eq!(recorded.received_currency.as_deref(), Some("USD"));
    assert_eq!(desk.cash().await, 80 * M);
    let correct = |paid| {
        desk.returns
            .correct_return_of_capital(account, &recorded.id, on(PAID_ON), paid, None)
    };
    let kept = correct(AmountPaid::new(80 * M, None, Some(920_000))).await;
    let kept = kept.expect("the rate alone");
    assert_eq!(kept.received_currency.as_deref(), Some("USD"));
    assert_eq!(kept.total_amount, 73_600_000);
    let in_euros = correct(eighty("EUR", None)).await.expect("in euros");
    assert_eq!(in_euros.received_currency.as_deref(), Some("EUR"));
    assert_eq!(in_euros.exchange_rate, M);
    assert_eq!(desk.cash().await, 80 * M);
}
