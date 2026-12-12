//! Verifies migration 202611010002 (TRX-024): a non-cash quantity is multiplied by
//! 100 exactly; the Cash Holding, a split's factor and a dividend's amount do not move; a quantity that would not fit leaves
//! everything as it was.

use sqlx::sqlite::SqlitePoolOptions;
use sqlx::SqlitePool;

const MIGRATION: &str = include_str!("../migrations/202611010002_quantities_eight_decimals.sql");

/// The tables as the migration finds them, with what it reads and writes.
async fn pool() -> SqlitePool {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    sqlx::raw_sql(
        "CREATE TABLE holdings (id TEXT PRIMARY KEY, asset_id TEXT, quantity INTEGER);
         CREATE TABLE transactions (id TEXT PRIMARY KEY, asset_id TEXT, quantity INTEGER);
         CREATE TABLE changes (id TEXT PRIMARY KEY, record_kind TEXT, content TEXT);
         CREATE TABLE held_back_changes (id TEXT PRIMARY KEY, payload TEXT NOT NULL);",
    )
    .execute(&pool)
    .await
    .unwrap();
    pool
}

async fn quantity_in(pool: &SqlitePool, table: &str, id: &str) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT quantity FROM {table} WHERE id = ?"
    )))
    .bind(id)
    .fetch_one(pool)
    .await
    .unwrap()
}

// TRX-024 — ×100 exactly on what is held and traded, nothing on the Cash Holding, a sub-unit
// figure keeping every digit.
#[tokio::test]
async fn trx_024_a_non_cash_quantity_moves_to_hundred_millionths_exactly() {
    let pool = pool().await;
    sqlx::raw_sql(
        "INSERT INTO holdings VALUES
             ('stock', 'asset-1', 1234567), ('cash', 'system-cash-eur', 500000000);
         INSERT INTO transactions VALUES
             ('purchase', 'asset-1', 1234567),
             ('deposit', 'system-cash-eur', 500000000),
             ('split', 'asset-1', 0),
             ('dividend', 'asset-1', 0);",
    )
    .execute(&pool)
    .await
    .unwrap();

    sqlx::raw_sql(MIGRATION).execute(&pool).await.unwrap();

    assert_eq!(quantity_in(&pool, "holdings", "stock").await, 123_456_700);
    assert_eq!(quantity_in(&pool, "holdings", "cash").await, 500_000_000);
    assert_eq!(
        quantity_in(&pool, "transactions", "purchase").await,
        123_456_700
    );
    assert_eq!(
        quantity_in(&pool, "transactions", "deposit").await,
        500_000_000
    );
    assert_eq!(quantity_in(&pool, "transactions", "split").await, 0);
    assert_eq!(quantity_in(&pool, "transactions", "dividend").await, 0);
}

// TRX-024 — SQLite would turn an overflowing product into a rounded real: the migration fails
// instead, and its transaction leaves the portfolio as it was.
#[tokio::test]
async fn trx_024_a_quantity_that_would_not_fit_refuses_the_whole_migration() {
    for table in ["holdings", "transactions"] {
        let pool = pool().await;
        sqlx::raw_sql(
            "INSERT INTO holdings VALUES ('kept', 'asset-1', 5);
             INSERT INTO transactions VALUES ('kept', 'asset-1', 5);",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "INSERT INTO {table} VALUES ('huge', 'asset-1', 92233720368547759)"
        )))
        .execute(&pool)
        .await
        .unwrap();

        let mut transaction = folioneer_lib::shared::infrastructure::uow::begin_write(&pool)
            .await
            .unwrap();
        let refused = sqlx::raw_sql(MIGRATION).execute(&mut *transaction).await;
        let refusal = refused.expect_err(table).to_string();
        assert!(refusal.contains("CHECK constraint failed"), "{refusal}");
        transaction.rollback().await.unwrap();

        assert_eq!(quantity_in(&pool, "holdings", "kept").await, 5);
        assert_eq!(quantity_in(&pool, "transactions", "kept").await, 5);
    }
}

// TRX-024 — the largest quantity that fits still multiplies exactly.
#[tokio::test]
async fn trx_024_the_largest_quantity_that_fits_moves_exactly() {
    let pool = pool().await;
    sqlx::raw_sql("INSERT INTO holdings VALUES ('largest', 'asset-1', 92233720368547758);")
        .execute(&pool)
        .await
        .unwrap();

    sqlx::raw_sql(MIGRATION).execute(&pool).await.unwrap();

    assert_eq!(
        quantity_in(&pool, "holdings", "largest").await,
        9_223_372_036_854_775_800
    );
}
