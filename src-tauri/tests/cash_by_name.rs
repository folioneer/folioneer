//! Cash moved on an account asked by its name, as the AI agent and the command line enter it
//! (CLI-027, AGT-072), over real in-memory SQLite. The portfolio is invented data.

#[path = "common/day.rs"]
mod day;

use std::sync::Arc;

use day::day;
use folioneer_lib::context::account::{
    AccountError, AccountService, JournalFilter, TransactionType,
};
use folioneer_lib::shared::infrastructure::container::AppContainer;
use folioneer_lib::use_cases::shared::by_name::{ByName, PortfolioNames, Refusal};
use folioneer_lib::use_cases::shared::name_lookup::NameLookupError;
use folioneer_lib::use_cases::transaction::cash::{
    preview_cash, record_cash, Cash, CashAmount, CashUseCase,
};

const M: i64 = 1_000_000;

/// The cash use case and the adapter over a fresh portfolio with one account named `PEA`.
async fn bench() -> (CashUseCase, ByName, Arc<AccountService>) {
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
    let accounts = services.account_service;
    accounts
        .create("PEA".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .expect("account");
    (
        CashUseCase::new(accounts.clone(), services.asset_service.clone()),
        ByName::new(Arc::new(PortfolioNames {
            accounts: accounts.clone(),
            assets: services.asset_service,
        })),
        accounts,
    )
}

fn typed(account: &str, amount: i64) -> CashAmount {
    CashAmount {
        account: account.to_string(),
        date: Some(day("2024-01-01")),
        amount: amount * M,
        note: None,
    }
}

// CLI-027 — by name: the account found by what was typed, either way.
#[tokio::test]
async fn cli_027_cash_is_moved_on_the_account_named() {
    let (cash, by_name, _) = bench().await;
    let paid_in = record_cash(
        &by_name,
        &cash,
        typed("pea", 300),
        Cash::PaidIn,
        day("2024-06-01"),
    )
    .await
    .expect("deposit");
    assert_eq!(paid_in.account_name, "PEA");
    assert_eq!(
        paid_in.transaction.transaction_type,
        TransactionType::Deposit
    );
    let taken_out = record_cash(
        &by_name,
        &cash,
        typed("PEA", 100),
        Cash::TakenOut,
        day("2024-06-01"),
    )
    .await
    .expect("withdrawal");
    assert_eq!(
        taken_out.transaction.transaction_type,
        TransactionType::Withdrawal
    );
}

// CLI-021 — an account no name matches is refused with its code.
#[tokio::test]
async fn cli_021_an_unknown_account_is_refused() {
    let (cash, by_name, _) = bench().await;
    let refusal = record_cash(
        &by_name,
        &cash,
        typed("Nowhere", 100),
        Cash::PaidIn,
        day("2024-06-01"),
    )
    .await
    .expect_err("refused");
    assert!(matches!(
        refusal,
        Refusal::Name(NameLookupError::AccountNotFound { typed }) if typed == "Nowhere"
    ));
}

// AGT-072 — a preview records nothing and tells the account before and after.
#[tokio::test]
async fn agt_072_a_preview_records_nothing() {
    let (cash, by_name, accounts) = bench().await;
    let account = accounts
        .create("CTO".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .expect("account")
        .id;
    let previewed = preview_cash(
        &by_name,
        &cash,
        typed("CTO", 250),
        Cash::PaidIn,
        day("2024-06-01"),
    )
    .await
    .expect("previewed");
    assert_eq!(previewed.before.cash, 0);
    assert_eq!(previewed.after.cash, 250 * M);
    let journal = accounts
        .get_account_journal(&account, &JournalFilter::default())
        .await
        .expect("journal");
    assert!(journal.rows.is_empty());
}

// CSH-080 — more than the account holds is refused by its rules.
#[tokio::test]
async fn csh_080_more_than_the_cash_is_refused_by_the_rules() {
    let (cash, by_name, _) = bench().await;
    let refusal = record_cash(
        &by_name,
        &cash,
        typed("PEA", 100),
        Cash::TakenOut,
        day("2024-06-01"),
    )
    .await
    .expect_err("refused");
    assert!(matches!(
        refusal,
        Refusal::Rule(AccountError::InsufficientCash { .. })
    ));
}
