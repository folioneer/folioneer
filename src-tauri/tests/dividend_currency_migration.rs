//! Verifies the fill of migration 202612260001 (DIV-031): a dividend recorded before is in the
//! account's currency when its rate was one, in the asset's otherwise, and nothing else moves.
//! The fill is the migration's own statement, run again here against rows as they stood before
//! the field.

use sqlx::sqlite::SqlitePoolOptions;

fn fill() -> &'static str {
    let migration = include_str!("../migrations/202612260001_dividend_currency.sql");
    let (_add_column, fill) = migration
        .split_once("ADD COLUMN dividend_currency TEXT;")
        .expect("the migration adds the column, then fills it");
    fill
}

/// id, dividend amount, currency, rate, total.
type Row = (String, Option<i64>, Option<String>, i64, i64);

// DIV-S4 (DIV-031) — 80.00 $ at 0.92 and 45.00 € typed in euros, before the update.
#[tokio::test]
async fn div_s4_dividends_recorded_before_take_the_currency_their_rate_says() {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    sqlx::migrate!("./migrations")
        .run_to(202612260001, &pool)
        .await
        .unwrap();
    sqlx::raw_sql(
        "PRAGMA foreign_keys = OFF;
         INSERT INTO accounts (id, name, currency) VALUES ('bank', 'Bank', 'EUR');
         INSERT INTO assets (id, name, reference, asset_class, currency, risk_level, category_id)
             VALUES ('cascade', 'Cascade', 'CSC', 'Stocks', 'USD', 2, 'default-uncategorized');",
    )
    .execute(&pool)
    .await
    .unwrap();
    for (id, kind, amount, rate, total) in [
        (
            "in dollars",
            "Dividend",
            Some(80_000_000_i64),
            920_000,
            73_600_000,
        ),
        (
            "in euros",
            "Dividend",
            Some(45_000_000),
            1_000_000,
            45_000_000,
        ),
        ("purchase", "Purchase", None, 920_000, 92_000_000),
    ] {
        sqlx::query(
            "INSERT INTO transactions (id, account_id, asset_id, transaction_type, date, quantity,
                 dividend_amount, unit_price, exchange_rate, fees, total_amount, created_at)
             VALUES (?, 'bank', 'cascade', ?, '2025-01-01', 0, ?, 7, ?, 0, ?, '2025-01-01T00:00:00Z')",
        )
        .bind(id)
        .bind(kind)
        .bind(amount)
        .bind(rate)
        .bind(total)
        .execute(&pool)
        .await
        .unwrap();
    }

    sqlx::raw_sql(fill()).execute(&pool).await.unwrap();

    let rows: Vec<Row> = sqlx::query_as(
        "SELECT id, dividend_amount, dividend_currency, exchange_rate, total_amount
         FROM transactions ORDER BY id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    let row = |id: &str, amount, currency: Option<&str>, rate, total| {
        (
            id.to_string(),
            amount,
            currency.map(str::to_string),
            rate,
            total,
        )
    };
    assert_eq!(
        rows,
        vec![
            row(
                "in dollars",
                Some(80_000_000),
                Some("USD"),
                920_000,
                73_600_000
            ),
            row(
                "in euros",
                Some(45_000_000),
                Some("EUR"),
                1_000_000,
                45_000_000
            ),
            row("purchase", None, None, 920_000, 92_000_000),
        ]
    );
}
