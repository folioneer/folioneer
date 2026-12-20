use super::*;
use crate::context::account::domain::Account;
use sqlx::sqlite::SqlitePoolOptions;

async fn make_pool() -> Pool<Sqlite> {
    let pool = SqlitePoolOptions::new()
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

async fn seed_asset(pool: &Pool<Sqlite>, id: &str) {
    sqlx::query!(
            "INSERT INTO assets (id, name, reference, asset_class, currency, risk_level, category_id, is_archived)
             VALUES (?, 'Test Asset', 'REF', 'Stocks', 'EUR', 3, 'default-uncategorized', 0)",
            id,
        )
        .execute(pool)
        .await
        .expect("seed asset");
}

fn new_account() -> Account {
    Account::new(
        "CTO".to_string(),
        "Boursorama".to_string(),
        "EUR".to_string(),
        false,
    )
    .unwrap()
}

// TRX-036 — transactions load in `date, created_at, id` order: two transactions dated
// and created identically load in id order.
#[tokio::test]
async fn get_with_holdings_and_transactions_orders_by_date_created_at_id() {
    let pool = make_pool().await;
    let setup_repo = SqliteAccountRepository::new(pool.clone());
    let account = new_account();
    setup_repo.create(account.clone()).await.unwrap();
    seed_asset(&pool, "asset-1").await;

    // Same date, same created_at — only `id` decides the order (TRX-036).
    for id in ["tx-b", "tx-a"] {
        sqlx::query!(
                r#"INSERT INTO transactions (id, account_id, asset_id, transaction_type, date, quantity,
                       unit_price, exchange_rate, fees, total_amount, note, realized_pnl, created_at)
                   VALUES (?, ?, 'asset-1', 'Purchase', '2026-08-20', 10, 100000000, 1000000, 0, 1000000000, NULL, NULL, '2026-08-20T00:00:00Z')"#,
                id,
                account.id,
            )
            .execute(&pool)
            .await
            .unwrap();
    }

    let loaded = setup_repo
        .get_with_holdings_and_transactions(&account.id)
        .await
        .unwrap()
        .unwrap();
    let ids: Vec<&str> = loaded.transactions.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(
        ids,
        vec!["tx-a", "tx-b"],
        "TRX-036: equal date and created_at fall back to transaction id order"
    );
}
