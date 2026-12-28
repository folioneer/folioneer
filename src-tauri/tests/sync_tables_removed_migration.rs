//! Verifies migration 202612120001 (#1080): sync's own tables go, with whatever they held, and
//! every other table keeps its definition and its rows, on a portfolio where sync was never set
//! up and on one where it was.

use std::collections::BTreeMap;
use std::path::Path;

use folioneer_lib::core::Database;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use sqlx::SqlitePool;

/// The last migration before the one under test.
const BEFORE: i64 = 202611290002;

const SYNC_TABLES: [&str; 7] = [
    "changes",
    "conflict_notices",
    "held_back_changes",
    "sync_cursors",
    "sync_device",
    "sync_received_states",
    "tombstones",
];

/// The tables the migrations after the one under test remove: the holdings' notes (#1539),
/// the asset categories (#1538) and the moment of the last price fetch (#1543).
const REMOVED_SINCE: [&str; 3] = ["holding_notes", "categories", "price_fetch_log"];

/// The tables the migrations after the one under test add: empty in a portfolio just opened.
const ADDED_SINCE: [&str; 1] = ["split_marks"];

/// A portfolio holding a row of each kind of record, as the last release before left it.
const PORTFOLIO: &str = "
    INSERT INTO accounts (id, name, bank_name, currency, country)
        VALUES ('account-1', 'Invented account', 'Invented bank', 'EUR', 'FR');
    INSERT INTO categories (id, name) VALUES ('category-1', 'Invented category');
    INSERT INTO assets (id, name, reference, asset_class, currency, risk_level, category_id)
        VALUES ('asset-1', 'Invented asset', 'INV', 'Stocks', 'USD', 3, 'category-1');
    INSERT INTO transactions
        (id, account_id, asset_id, date, quantity, unit_price, exchange_rate, total_amount)
        VALUES ('transaction-1', 'account-1', 'asset-1', '2026-01-05', 1000000000, 12340000,
                900000, 111060000);
    INSERT INTO holdings (id, account_id, asset_id, quantity, average_price)
        VALUES ('holding-1', 'account-1', 'asset-1', 1000000000, 11106000);
    INSERT INTO asset_prices (asset_id, date, price, source)
        VALUES ('asset-1', '2026-02-02', 13000000, 'Manual');
    INSERT INTO currency_pairs (from_currency, to_currency) VALUES ('USD', 'EUR');
    INSERT INTO currency_rates (from_currency, to_currency, date, rate, source)
        VALUES ('USD', 'EUR', '2026-02-02', 900000, 'Manual');
    INSERT INTO holding_notes (account_id, asset_id, text)
        VALUES ('account-1', 'asset-1', 'Invented note');
    INSERT OR REPLACE INTO price_fetch_log (id, last_completed_at)
        VALUES (1, '2026-02-02T00:00:00Z');
    INSERT INTO fee_schedules (id, account_id, asset_id, annual_rate_micros, frequency, start_date)
        VALUES ('schedule-1', 'account-1', 'asset-1', 5000, 'Monthly', '2026-01-31');
    INSERT INTO fee_catch_up_positions (account_id, asset_id, last_applied_period)
        VALUES ('account-1', 'asset-1', '2026-01-31');
    INSERT INTO reported_splits (asset_id, date, new, old)
        VALUES ('asset-1', '2026-01-20', 2, 1);
    INSERT INTO portfolio_settings (name, value) VALUES ('reference_currency', 'CHF');";

/// What a computer that shared the portfolio held besides: its membership, a change of each
/// state, and the rank of a record.
const SYNC_CONFIGURED: &str = "
    INSERT INTO sync_device
        (id, device_id, device_name, folder, joined_at, portfolio_created_at, derived_key,
         data_format_version)
        VALUES (1, 'device-1', 'Invented computer', '/invented', '2026-01-01T00:00:00Z',
                '2026-01-01T00:00:00Z', x'00', 23);
    INSERT INTO changes
        (device_id, sequence, logical_timestamp, record_kind, record_identity, operation, origin)
        VALUES ('device-1', 1, '00000000000000000001', 'Account', 'account-1', 'Created', 'User');
    INSERT INTO tombstones VALUES ('Asset', 'gone', '00000000000000000002', 'User', 'device-2');
    INSERT INTO sync_cursors VALUES ('device-2', 4, '2026-01-02T00:00:00Z');
    INSERT INTO held_back_changes
        VALUES ('held-1', 'device-2', 5, '{}', 'Asset', 'missing', '2026-01-02T00:00:00Z');
    INSERT INTO conflict_notices
        (notice_id, kind, record_kind, record_identity, record_label, other_device_id,
         other_device_name, raised_at)
        VALUES ('notice-1', 'Edit', 'Account', 'account-1', 'Invented account', 'device-2',
                'Other computer', '2026-01-02T00:00:00Z');
    INSERT INTO sync_received_states VALUES ('Account', 'account-1', '00000000000000000001');
    UPDATE accounts SET sync_logical_timestamp = '00000000000000000001', sync_origin = 'User',
        sync_device_id = 'device-1' WHERE id = 'account-1';";

/// Each table's definition and rows, by its name.
async fn contents(pool: &SqlitePool) -> BTreeMap<String, (String, Vec<String>)> {
    let tables: Vec<(String, String)> = sqlx::query_as(
        "SELECT name, sql FROM sqlite_master
         WHERE type = 'table' AND name NOT LIKE 'sqlite_%' AND name <> '_sqlx_migrations'",
    )
    .fetch_all(pool)
    .await
    .unwrap();
    let mut contents = BTreeMap::new();
    for (table, definition) in tables {
        let row: String = sqlx::query_scalar(
            "SELECT group_concat('quote(\"' || name || '\")', ' || '','' || ')
             FROM pragma_table_info(?)",
        )
        .bind(&table)
        .fetch_one(pool)
        .await
        .unwrap();
        let rows = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT {row} FROM {table} ORDER BY 1"
        )))
        .fetch_all(pool)
        .await
        .unwrap();
        contents.insert(table, (definition, rows));
    }
    contents
}

/// The columns a table's definition declares, each with its constraints, in no order.
fn columns_of(definition: &str) -> Vec<String> {
    let (_, body) = definition.split_once('(').expect("the columns");
    let mut columns: Vec<String> = body
        .trim_end()
        .trim_end_matches(')')
        .split(',')
        .map(|column| column.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect();
    columns.sort();
    columns
}

/// Writes `seeds` into a portfolio as the last release before left it, and reads it back.
async fn portfolio_of_the_release_before(
    folder: &Path,
    seeds: &[&'static str],
) -> BTreeMap<String, (String, Vec<String>)> {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(
            SqliteConnectOptions::new()
                .filename(folder.join("portfolio"))
                .create_if_missing(true),
        )
        .await
        .unwrap();
    sqlx::migrate!("./migrations")
        .run_to(BEFORE, &pool)
        .await
        .unwrap();
    for seed in seeds {
        sqlx::raw_sql(*seed).execute(&pool).await.unwrap();
    }
    let written = contents(&pool).await;
    pool.close().await;
    written
}

async fn opens_with_everything_but_sync(seeds: &[&'static str], rows_of_sync: usize) {
    let folder = tempfile::tempdir().unwrap();
    let written = portfolio_of_the_release_before(folder.path(), seeds).await;
    let mut expected = written.clone();
    let mut held_by_sync = 0;
    for table in SYNC_TABLES {
        let (_, rows) = expected.remove(table).expect(table);
        held_by_sync += rows.len();
    }
    assert_eq!(held_by_sync, rows_of_sync, "the rows the seed gave sync");
    for table in [
        "accounts",
        "transactions",
        "asset_prices",
        "portfolio_settings",
    ] {
        assert!(!expected[table].1.is_empty(), "{table} is seeded");
    }

    // UPD-037 — the one row the opening adds: the version that did it.
    let settings = &mut expected.get_mut("portfolio_settings").unwrap().1;
    settings.push(format!(
        "'last_opened_by','{}',NULL,NULL,NULL",
        env!("CARGO_PKG_VERSION")
    ));
    settings.sort();

    let opened = Database::new(folder.path().to_path_buf()).await.unwrap();

    let mut opened_with = contents(&opened.pool).await;
    // ACC-060 — the one column added since: no account is archived.
    let (definition, accounts) = expected.get_mut("accounts").unwrap();
    let columns = definition.trim_end_matches(')').to_string();
    *definition = opened_with["accounts"].0.clone();
    assert!(
        definition.starts_with(&columns) && definition[columns.len()..].starts_with(", archived"),
        "the archived column alone is added: {definition}"
    );
    for account in accounts {
        account.push_str(",0");
    }
    // ROC-010 / DIV-030 — the three columns added since: no transaction is a return of capital
    // nor a dividend.
    let (definition, transactions) = expected.get_mut("transactions").unwrap();
    let with_them = opened_with["transactions"].0.clone();
    let without = with_them.replacen(
        ", received_amount INTEGER, received_currency TEXT, dividend_currency TEXT",
        "",
        1,
    );
    assert_eq!(
        without, *definition,
        "what a payment was received in alone is added"
    );
    *definition = with_them;
    for transaction in transactions {
        transaction.push_str(",NULL,NULL,NULL");
    }
    for table in ADDED_SINCE {
        let (_, rows) = opened_with.remove(table).expect(table);
        assert!(rows.is_empty(), "{table} is added empty");
    }
    for table in REMOVED_SINCE {
        let (_, rows) = expected.remove(table).expect(table);
        assert!(!rows.is_empty(), "{table} is seeded");
    }
    // AST-001 — the one column removed since: the category of an asset.
    let (definition, assets) = expected.get_mut("assets").unwrap();
    let mut left = columns_of(definition);
    left.retain(|column| !column.contains("categor"));
    *definition = opened_with["assets"].0.clone();
    assert_eq!(
        columns_of(definition),
        left,
        "the category alone is removed"
    );
    for asset in assets {
        *asset = asset.replacen(",'category-1'", "", 1);
    }
    assert_eq!(opened_with, expected);
    assert_eq!(copy_before_the_update(folder.path()).await, written);
}

/// What the one copy made before the update holds.
async fn copy_before_the_update(folder: &Path) -> BTreeMap<String, (String, Vec<String>)> {
    let copies: Vec<_> = std::fs::read_dir(folder.join("backups"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    assert_eq!(copies.len(), 1, "{copies:?}");
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(
            SqliteConnectOptions::new()
                .filename(&copies[0])
                .read_only(true),
        )
        .await
        .unwrap();
    contents(&pool).await
}

// #1080 — sync was never set up: its empty tables go, nothing else moves.
#[tokio::test]
async fn a_portfolio_that_never_synced_opens_with_all_it_held() {
    opens_with_everything_but_sync(&[PORTFOLIO], 0).await;
}

// #1080, UPD-S4, UPD-015 — sync was set up: what it noted goes with its tables and is left
// in the copy made before the update alone, the portfolio stays.
#[tokio::test]
async fn upd_s4_a_portfolio_that_was_synced_opens_with_all_it_held() {
    opens_with_everything_but_sync(&[PORTFOLIO, SYNC_CONFIGURED], SYNC_TABLES.len()).await;
}
