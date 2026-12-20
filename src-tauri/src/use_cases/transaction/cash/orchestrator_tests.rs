use super::*;
use crate::context::account::{
    AccountService, AgentRecording, SqliteAccountRepository, SqliteHoldingRepository,
    SqliteTransactionRepository, TransactionType,
};
use crate::context::asset::{
    AssetService, SqliteAssetCategoryRepository, SqliteAssetPriceRepository, SqliteAssetRepository,
};
use crate::shared::domain::iso_date::day;
use crate::use_cases::transaction::cash::{Cash, CashAmount};
use sqlx::sqlite::SqlitePoolOptions;

const M: i64 = 1_000_000;

/// The cash use case over a fresh database, with one account named `PEA`: its id.
async fn bench() -> (CashUseCase, Arc<AccountService>, String) {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .expect("test pool");
    sqlx::migrate!("./migrations")
        .run(&pool)
        .await
        .expect("migrations");
    let accounts = Arc::new(AccountService::new(
        Box::new(SqliteAccountRepository::new(pool.clone())),
        Box::new(SqliteHoldingRepository::new(pool.clone())),
        Box::new(SqliteTransactionRepository::new(pool.clone())),
    ));
    let assets = Arc::new(AssetService::new(
        Box::new(SqliteAssetRepository::new(pool.clone())),
        Box::new(SqliteAssetCategoryRepository::new(pool.clone())),
        Box::new(SqliteAssetPriceRepository::new(pool)),
    ));
    let account = accounts
        .create("PEA".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .expect("account")
        .id;
    (
        CashUseCase::new(accounts.clone(), assets),
        accounts,
        account,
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

// CSH-022 — a deposit from the window: the typed Result end to end (no anyhow at this
// boundary).
#[tokio::test]
async fn csh_022_a_deposit_is_recorded() {
    let (cash, _, account) = bench().await;
    let tx = cash
        .record_deposit(&account, day("2024-01-01"), 500 * M, None)
        .await
        .expect("deposit");
    assert_eq!(tx.transaction_type, TransactionType::Deposit);
    assert_eq!(tx.total_amount, 500 * M);
}

// CSH-032 — a withdrawal from the window takes the cash out.
#[tokio::test]
async fn csh_032_a_withdrawal_is_recorded() {
    let (cash, _, account) = bench().await;
    cash.record_deposit(&account, day("2024-01-01"), 500 * M, None)
        .await
        .expect("deposit");
    let tx = cash
        .record_withdrawal(&account, day("2024-01-02"), 200 * M, None)
        .await
        .expect("withdrawal");
    assert_eq!(tx.transaction_type, TransactionType::Withdrawal);
}

// CLI-027 — by name: the account found by what was typed, either way.
#[tokio::test]
async fn cli_027_cash_is_moved_on_the_account_named() {
    let (cash, _, _) = bench().await;
    let paid_in = cash
        .record_named(typed("pea", 300), Cash::PaidIn, day("2024-06-01"))
        .await
        .expect("deposit");
    assert_eq!(paid_in.account_name, "PEA");
    assert_eq!(
        paid_in.transaction.transaction_type,
        TransactionType::Deposit
    );
    let taken_out = cash
        .record_named(typed("PEA", 100), Cash::TakenOut, day("2024-06-01"))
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
    let (cash, _, _) = bench().await;
    let refusal = cash
        .record_named(typed("Nowhere", 100), Cash::PaidIn, day("2024-06-01"))
        .await
        .expect_err("refused");
    assert_eq!(refusal.code, "AccountNotFound");
}

// AGT-072 — a preview records nothing and tells the account before and after.
#[tokio::test]
async fn agt_072_a_preview_records_nothing() {
    let (cash, accounts, account) = bench().await;
    let previewed = cash
        .preview_named(typed("PEA", 250), Cash::PaidIn, day("2024-06-01"))
        .await
        .expect("previewed");
    assert_eq!(previewed.before.cash, 0);
    assert_eq!(previewed.after.cash, 250 * M);
    let journal = accounts
        .get_account_journal(&account, &crate::context::account::JournalFilter::default())
        .await
        .expect("journal");
    assert!(journal.rows.is_empty());
}

// AGT-049 — a deposit an agent named is marked with the agent and its session.
#[tokio::test]
async fn agt_049_a_deposit_an_agent_names_is_marked() {
    let (cash, accounts, _) = bench().await;
    let mark = AgentRecording {
        agent: "Claude".to_string(),
        session: "s1".to_string(),
        session_started_at: "2024-06-01T08:00:00+02:00".to_string(),
    };
    let recorded = cash
        .record_named(typed("PEA", 100), Cash::PaidIn, day("2024-06-01"))
        .await
        .expect("recorded");
    let recorded = cash.mark_by_agent(recorded, &mark).await.expect("marked");
    assert_eq!(
        accounts
            .agent_recording_of(&recorded.transaction.id)
            .await
            .expect("read"),
        Some(mark)
    );
}
