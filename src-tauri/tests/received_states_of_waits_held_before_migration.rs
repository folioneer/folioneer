//! Verifies migration 202611280001 (#928, CFR-011): a change held back before migration
//! 202611220001 (#925) ran, waiting for a state of its own record, has that state noted as
//! received; a wait for a parent, and a change held back since, are left as they are.

use sqlx::sqlite::SqlitePoolOptions;
use sqlx::SqlitePool;

const MIGRATION: &str =
    include_str!("../migrations/202611280001_received_states_of_waits_held_before.sql");

/// The tables as the migration finds them on a device that upgraded to #925 on 2026-11-22.
async fn pool() -> SqlitePool {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    sqlx::raw_sql(
        "CREATE TABLE _sqlx_migrations (version BIGINT PRIMARY KEY, installed_on TIMESTAMP);
         INSERT INTO _sqlx_migrations VALUES (202611220001, '2026-11-22 12:00:00');
         CREATE TABLE held_back_changes (id TEXT PRIMARY KEY, payload TEXT NOT NULL,
             waiting_kind TEXT NOT NULL, waiting_identity TEXT NOT NULL, held_since TEXT NOT NULL);
         CREATE TABLE sync_received_states (record_kind TEXT NOT NULL,
             record_identity TEXT NOT NULL, logical_timestamp TEXT NOT NULL,
             PRIMARY KEY (record_kind, record_identity, logical_timestamp));",
    )
    .execute(&pool)
    .await
    .unwrap();
    pool
}

async fn hold(
    pool: &SqlitePool,
    id: &str,
    record: (&str, &str),
    waiting: (&str, &str),
    since: &str,
) {
    let payload = format!(
        r#"{{"record_kind":"{}","record_identity":"{}","based_on":"00000000000000000007"}}"#,
        record.0, record.1
    );
    sqlx::query("INSERT INTO held_back_changes VALUES (?, ?, ?, ?, ?)")
        .bind(id)
        .bind(payload)
        .bind(waiting.0)
        .bind(waiting.1)
        .bind(since)
        .execute(pool)
        .await
        .unwrap();
}

async fn received(pool: &SqlitePool) -> Vec<(String, String, String)> {
    sqlx::query_as("SELECT record_kind, record_identity, logical_timestamp FROM sync_received_states ORDER BY record_identity")
        .fetch_all(pool)
        .await
        .unwrap()
}

// #928 — only a wait for the change's own record, held back before #925 ran, is released.
#[tokio::test]
async fn cfr_011_a_wait_held_back_before_925_for_its_own_record_is_noted_received() {
    let pool = pool().await;
    let own = ("Account", "account-1");
    hold(&pool, "stuck", own, own, "2026-11-20T09:00:00Z").await;
    let child = ("Transaction", "tx-1");
    hold(
        &pool,
        "parent-wait",
        child,
        ("Account", "account-2"),
        "2026-11-20T09:00:00Z",
    )
    .await;
    let later = ("Account", "account-3");
    hold(&pool, "since-925", later, later, "2026-11-23T09:00:00Z").await;

    sqlx::raw_sql(MIGRATION).execute(&pool).await.unwrap();
    sqlx::raw_sql(MIGRATION).execute(&pool).await.unwrap();

    assert_eq!(
        received(&pool).await,
        vec![(
            "Account".to_string(),
            "account-1".to_string(),
            "00000000000000000007".to_string()
        )],
        "the stuck wait alone, once, run twice"
    );
}
