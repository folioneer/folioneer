//! A backup made when Folioneer still kept something it no longer has is restored: the
//! portfolio is whole, and what was removed is gone (BAK-025).

use std::path::Path;
use std::sync::Arc;

use folioneer_lib::core::{Database, PortfolioStore, SideEffectEventBus};
use folioneer_lib::shared::infrastructure::container::AppContainer;
use folioneer_lib::use_cases::files::backup::{BackupUseCase, RestoreSource};
use folioneer_lib::use_cases::portfolio::account_summary::AccountSummaryUseCase;
use folioneer_lib::use_cases::shared::agents_connected::{AgentsConnected, AgentsKeptOut};
use sqlx::sqlite::SqliteConnectOptions;
use sqlx::{ConnectOptions, Connection, SqlitePool};

struct NoAgent;
struct Nobody;
impl AgentsKeptOut for Nobody {}

#[async_trait::async_trait]
impl AgentsConnected for NoAgent {
    fn names(&self) -> Vec<String> {
        Vec::new()
    }
    async fn end_sessions(&self) {}

    async fn disconnect(&self) -> Box<dyn AgentsKeptOut> {
        Box::new(Nobody)
    }
}

/// Two accounts, worth 6 000.00 € and 2 300.00 €.
const PORTFOLIO: &str = "
    INSERT INTO accounts (id, name) VALUES ('pea', 'PEA'), ('broker', 'Broker');
    INSERT INTO assets (id, name, reference, asset_class, currency, risk_level)
        VALUES ('ardent', 'Ardent', 'ARD', 'Stocks', 'EUR', 3),
               ('world', 'World ETF', 'WLD', 'ETF', 'EUR', 3);
    INSERT INTO transactions
        (id, account_id, asset_id, transaction_type, date, quantity, unit_price, exchange_rate,
         total_amount)
        VALUES ('t-1', 'pea', 'ardent', 'OpeningBalance', '2025-01-02', 10000000000, 50000000,
                1000000, 5000000000),
               ('t-2', 'broker', 'world', 'OpeningBalance', '2025-01-02', 4600000000, 40000000,
                1000000, 1840000000);
    INSERT INTO holdings (id, account_id, asset_id, quantity, average_price)
        VALUES ('h-1', 'pea', 'ardent', 10000000000, 50000000),
               ('h-2', 'broker', 'world', 4600000000, 40000000);
    INSERT INTO asset_prices (asset_id, date, price)
        VALUES ('ardent', '2026-12-01', 60000000), ('world', '2026-12-01', 50000000);";

/// Restores, on a computer just installed, a backup of `PORTFOLIO` and `also`, made at the
/// migration `version`; the portfolio it leaves.
async fn restored(folder: &Path, version: i64, also: &'static str) -> SqlitePool {
    let file = folder.join("old.folioneer");
    let mut backup = SqliteConnectOptions::new()
        .filename(&file)
        .create_if_missing(true)
        .connect()
        .await
        .expect("a file");
    sqlx::migrate!("./migrations")
        .run_to(version, &mut backup)
        .await
        .expect("the older form");
    for written in [PORTFOLIO, also] {
        sqlx::raw_sql(written)
            .execute(&mut backup)
            .await
            .expect("an old portfolio");
    }
    backup.close().await.expect("closed");

    let computer = folder.join("computer");
    std::fs::create_dir(&computer).expect("a data folder");
    let pool = Database::new(computer.clone())
        .await
        .expect("a portfolio")
        .pool;
    BackupUseCase::new(
        Arc::new(PortfolioStore::new(pool.clone(), computer, "0.32.0")),
        Arc::new(NoAgent),
        Arc::new(SideEffectEventBus::new()),
    )
    .restore(&RestoreSource::File {
        path: file.to_string_lossy().into_owned(),
    })
    .await
    .expect("restored");
    pool
}

/// Each account's name and Global Value, in millionths.
async fn values(pool: &SqlitePool) -> Vec<(String, i64)> {
    let services = AppContainer::for_headless(pool.clone());
    let summaries = AccountSummaryUseCase::new(
        services.account_service,
        services.asset_service,
        services.currency_service,
    );
    let mut values: Vec<_> = summaries
        .get_account_summaries()
        .await
        .expect("summaries")
        .summaries
        .into_iter()
        .map(|account| (account.name, account.total_global_value))
        .collect();
    values.sort();
    values
}

async fn count(pool: &SqlitePool, query: &'static str) -> i64 {
    sqlx::query_scalar(query)
        .fetch_one(pool)
        .await
        .expect("counted")
}

const BOTH_ACCOUNTS: [(&str, i64); 2] = [("Broker", 2_300_000_000), ("PEA", 6_000_000_000)];

#[tokio::test]
async fn bak_s19_a_backup_with_notes_is_restored_whole_without_them() {
    let folder = tempfile::tempdir().expect("a folder");
    let pool = restored(
        folder.path(),
        202612260001,
        "INSERT INTO holding_notes
             (account_id, asset_id, text, threshold_price, threshold_direction)
             VALUES ('pea', 'ardent', 'Sell above', 70000000, 'Above');",
    )
    .await;

    let expected = BOTH_ACCOUNTS.map(|(name, value)| (name.to_string(), value));
    assert_eq!(values(&pool).await, expected);
    assert_eq!(count(&pool, "SELECT COUNT(*) FROM transactions").await, 2);
    let notes = "SELECT COUNT(*) FROM sqlite_master WHERE name LIKE '%holding_notes%'";
    assert_eq!(count(&pool, notes).await, 0, "the notes are gone");
}
