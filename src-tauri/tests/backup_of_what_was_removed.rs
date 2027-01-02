//! A backup made when Folioneer still kept something it no longer has is restored: the
//! portfolio is whole, and what was removed is gone (BAK-025).

use std::path::Path;
use std::sync::Arc;

use folioneer_lib::context::asset::{AssetClass, AssetKind};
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

/// Two accounts, worth 6 000.00 € and 2 300.00 €; a holding has a note and its alarm.
const WITH_NOTES: &str = "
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
        VALUES ('ardent', '2026-12-01', 60000000), ('world', '2026-12-01', 50000000);
    INSERT INTO holding_notes (account_id, asset_id, text, threshold_price, threshold_direction)
        VALUES ('pea', 'ardent', 'Sell above', 70000000, 'Above');";

/// One account worth 5 100.00 €, of two assets, one of them sorted into a category.
const WITH_CATEGORIES: &str = "
    INSERT INTO accounts (id, name) VALUES ('pea', 'PEA');
    INSERT INTO categories (id, name) VALUES ('europe', 'Europe');
    INSERT INTO assets
        (id, kind, name, reference, isin, asset_class, category_id, currency, risk_level,
         exchange_code, interest_bearing, price_refresh_blocked, is_archived)
        VALUES ('ardent', 'Listed', 'Ardent', 'ARD', 'US0378331005', 'Stocks', 'europe', 'EUR',
                4, 'XPAR', 1, 1, 1);
    INSERT INTO assets (id, name, reference, asset_class, currency, risk_level)
        VALUES ('world', 'World ETF', 'WLD', 'ETF', 'EUR', 3);
    INSERT INTO transactions
        (id, account_id, asset_id, transaction_type, date, quantity, unit_price, exchange_rate,
         total_amount)
        VALUES ('t-1', 'pea', 'ardent', 'OpeningBalance', '2025-01-02', 6000000000, 50000000,
                1000000, 3000000000),
               ('t-2', 'pea', 'world', 'OpeningBalance', '2025-01-02', 3000000000, 40000000,
                1000000, 1200000000);
    INSERT INTO holdings (id, account_id, asset_id, quantity, average_price)
        VALUES ('h-1', 'pea', 'ardent', 6000000000, 50000000),
               ('h-2', 'pea', 'world', 3000000000, 40000000);
    INSERT INTO asset_prices (asset_id, date, price)
        VALUES ('ardent', '2026-12-01', 60000000), ('world', '2026-12-01', 50000000);";

/// Restores, on a computer just installed, a backup of `portfolio` made at the migration
/// `version`; the portfolio it leaves.
async fn restored(folder: &Path, version: i64, portfolio: &'static str) -> SqlitePool {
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
    sqlx::raw_sql(portfolio)
        .execute(&mut backup)
        .await
        .expect("an old portfolio");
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
    let services = AppContainer::build(pool.clone(), None, None, None);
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

#[tokio::test]
async fn bak_s19_a_backup_with_notes_is_restored_whole_without_them() {
    let folder = tempfile::tempdir().expect("a folder");
    let pool = restored(folder.path(), 202612260001, WITH_NOTES).await;

    assert_eq!(
        values(&pool).await,
        [
            ("Broker".to_string(), 2_300_000_000),
            ("PEA".to_string(), 6_000_000_000)
        ]
    );
    assert_eq!(count(&pool, "SELECT COUNT(*) FROM transactions").await, 2);
    let notes = "SELECT COUNT(*) FROM sqlite_master WHERE name LIKE '%holding_notes%'";
    assert_eq!(count(&pool, notes).await, 0, "the notes are gone");
}

#[tokio::test]
async fn bak_s20_a_backup_with_categories_is_restored_whole_without_them() {
    let folder = tempfile::tempdir().expect("a folder");
    let pool = restored(folder.path(), 202612280001, WITH_CATEGORIES).await;

    assert_eq!(values(&pool).await, [("PEA".to_string(), 5_100_000_000)]);
    assert_eq!(count(&pool, "SELECT COUNT(*) FROM transactions").await, 2);
    assert_eq!(count(&pool, "SELECT COUNT(*) FROM asset_prices").await, 2);
    let mut assets = AppContainer::build(pool.clone(), None, None, None)
        .asset_service
        .get_non_cash_assets()
        .await
        .expect("assets");
    assets.sort_by(|a, b| a.name.cmp(&b.name));
    let [ardent, world] = assets.as_slice() else {
        panic!("two assets: {assets:?}");
    };
    // Every other field of the asset stays as it was.
    assert_eq!(
        (ardent.kind, &ardent.class, ardent.isin.as_deref()),
        (AssetKind::Listed, &AssetClass::Stocks, Some("US0378331005"))
    );
    assert_eq!((ardent.reference.as_str(), ardent.risk_level), ("ARD", 4));
    assert_eq!(
        ardent.exchange.as_ref().map(|at| at.code.as_str()),
        Some("XPAR")
    );
    assert!(ardent.interest_bearing && ardent.price_refresh_blocked && ardent.is_archived);
    assert_eq!(
        (world.name.as_str(), world.is_archived),
        ("World ETF", false)
    );

    let categories = "SELECT COUNT(*) FROM sqlite_master WHERE sql LIKE '%categor%'";
    assert_eq!(count(&pool, categories).await, 0, "the categories are gone");
    // The table built again is still the one the others point at, and they are watched.
    let broken = "SELECT COUNT(*) FROM pragma_foreign_key_check";
    assert_eq!(count(&pool, broken).await, 0);
    assert_eq!(count(&pool, "PRAGMA foreign_keys").await, 1);
    sqlx::query("DELETE FROM assets WHERE id = 'world'")
        .execute(&pool)
        .await
        .expect_err("an asset with a transaction stays");
}
