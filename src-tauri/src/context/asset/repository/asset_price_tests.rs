use super::*;
use crate::shared::domain::iso_date::day;
use sqlx::sqlite::SqlitePoolOptions;

async fn setup_pool() -> Pool<Sqlite> {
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

// TODO-020 — a retired provider's source reads as Manual, and only its first sighting in a
// run is worth a log line.
#[test]
fn a_retired_provider_source_reads_as_manual_and_is_sighted_once() {
    assert!(first_sighting("RetiredProviderForThisTest"));
    assert!(!first_sighting("RetiredProviderForThisTest"));
    assert_eq!(
        source_from_storage("RetiredProviderForThisTest"),
        AssetPriceSource::Manual
    );
    assert_eq!(source_from_storage("Manual"), AssetPriceSource::Manual);
}

// MKT-103 — the source an agent's price carries is stored and read back as written.
#[test]
fn mkt_103_the_agent_source_reads_back_as_written() {
    assert_eq!(source_from_storage("Agent"), AssetPriceSource::Agent);
    assert_eq!(AssetPriceSource::Agent.to_string(), "Agent");
}

/// Inserts a throwaway asset row so FK constraints on asset_prices are satisfied.
async fn seed_asset(pool: &Pool<Sqlite>, asset_id: &str) {
    sqlx::query!(
        "INSERT INTO assets (id, name, reference, asset_class, currency, risk_level, category_id, is_archived)
             VALUES (?, 'Test Asset', 'REF', 'cash', 'USD', 1, 'default-uncategorized', 0)",
        asset_id,
    )
    .execute(pool)
    .await
    .expect("seed asset");
}

// MKT-025, ADR-012 — the last price written for an asset and a day is the one kept,
// whether a typed one follows a fetched one or the reverse.
#[tokio::test]
async fn adr_012_the_latest_price_wins_whatever_the_source() {
    use crate::context::asset::AssetPriceSource::{Manual, YahooFinance};
    for (first, second) in [(YahooFinance, Manual), (Manual, YahooFinance)] {
        let pool = setup_pool().await;
        seed_asset(&pool, "asset-1").await;
        let repo = SqliteAssetPriceRepository::new(pool);
        let price = |micros, source| {
            AssetPrice::restore("asset-1".into(), day("2026-01-01"), micros, source)
        };
        repo.upsert(price(100_000_000, first.clone()))
            .await
            .unwrap();
        repo.upsert(price(110_000_000, second.clone()))
            .await
            .unwrap();

        let all = repo.get_all_for_asset("asset-1").await.unwrap();
        assert_eq!(all.len(), 1, "overwrite, not append");
        assert_eq!(all[0].price, 110_000_000, "{second:?} after {first:?}");
        assert_eq!(all[0].source, second);
    }
}

// -------------------------------------------------------------------------
// MKT-100 — source column round-trips through upsert → get_latest / get_all_for_asset
// / get_by_asset_and_date. These fail until the migration adds the column and
// the repository methods read/write it.
// -------------------------------------------------------------------------

// MKT-100 / MKT-102 — upsert with source=YahooFinance and read back via get_latest
#[tokio::test]
async fn upsert_and_get_latest_roundtrip_source_yahoo() {
    use crate::context::asset::AssetPriceSource;
    let pool = setup_pool().await;
    seed_asset(&pool, "asset-1").await;
    let repo = SqliteAssetPriceRepository::new(pool);

    repo.upsert(AssetPrice::restore(
        "asset-1".into(),
        day("2026-01-01"),
        100_000_000,
        AssetPriceSource::YahooFinance,
    ))
    .await
    .unwrap();

    let price = repo.get_latest("asset-1").await.unwrap().unwrap();
    assert_eq!(price.source, AssetPriceSource::YahooFinance);
}

// MKT-100 / MKT-101 — upsert with source=Manual and read back via get_by_asset_and_date
#[tokio::test]
async fn upsert_and_get_by_date_roundtrip_source_manual() {
    use crate::context::asset::AssetPriceSource;
    let pool = setup_pool().await;
    seed_asset(&pool, "asset-1").await;
    let repo = SqliteAssetPriceRepository::new(pool);

    repo.upsert(AssetPrice::restore(
        "asset-1".into(),
        day("2026-01-01"),
        50_000_000,
        AssetPriceSource::Manual,
    ))
    .await
    .unwrap();

    let price = repo
        .get_by_asset_and_date("asset-1", day("2026-01-01"))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(price.source, AssetPriceSource::Manual);
}

// MKT-100 — get_all_for_asset includes source on every returned row
#[tokio::test]
async fn get_all_for_asset_includes_source_field() {
    use crate::context::asset::AssetPriceSource;
    let pool = setup_pool().await;
    seed_asset(&pool, "asset-1").await;
    let repo = SqliteAssetPriceRepository::new(pool);

    repo.upsert(AssetPrice::restore(
        "asset-1".into(),
        day("2026-01-01"),
        100_000_000,
        AssetPriceSource::Manual,
    ))
    .await
    .unwrap();
    repo.upsert(AssetPrice::restore(
        "asset-1".into(),
        day("2026-01-02"),
        110_000_000,
        AssetPriceSource::YahooFinance,
    ))
    .await
    .unwrap();

    let prices = repo.get_all_for_asset("asset-1").await.unwrap();
    assert_eq!(prices.len(), 2);
    // Sorted date desc: 2026-01-02 first
    assert_eq!(prices[0].source, AssetPriceSource::YahooFinance);
    assert_eq!(prices[1].source, AssetPriceSource::Manual);
}

// MKT-100 — replace_atomic preserves source on the new price row
#[tokio::test]
async fn replace_atomic_preserves_source_on_new_row() {
    use crate::context::asset::AssetPriceSource;
    let pool = setup_pool().await;
    seed_asset(&pool, "asset-1").await;
    let repo = SqliteAssetPriceRepository::new(pool);

    repo.upsert(AssetPrice::restore(
        "asset-1".into(),
        day("2026-01-01"),
        100_000_000,
        AssetPriceSource::YahooFinance,
    ))
    .await
    .unwrap();

    let new_price = AssetPrice::restore(
        "asset-1".into(),
        day("2026-01-02"),
        110_000_000,
        AssetPriceSource::Manual,
    );
    repo.replace_atomic("asset-1", day("2026-01-01"), new_price)
        .await
        .unwrap();

    let price = repo.get_latest("asset-1").await.unwrap().unwrap();
    assert_eq!(price.source, AssetPriceSource::Manual);
    assert_eq!(price.date, day("2026-01-02"));
}

// -------------------------------------------------------------------------

// get_all_for_asset — returns all rows for the given asset, sorted date descending (MKT-072)
#[tokio::test]
async fn get_all_for_asset_returns_rows_date_descending() {
    let pool = setup_pool().await;
    seed_asset(&pool, "asset-1").await;
    let repo = SqliteAssetPriceRepository::new(pool);

    repo.upsert(AssetPrice::restore(
        "asset-1".into(),
        day("2026-01-01"),
        100_000_000,
        AssetPriceSource::Manual,
    ))
    .await
    .unwrap();
    repo.upsert(AssetPrice::restore(
        "asset-1".into(),
        day("2026-01-03"),
        130_000_000,
        AssetPriceSource::Manual,
    ))
    .await
    .unwrap();
    repo.upsert(AssetPrice::restore(
        "asset-1".into(),
        day("2026-01-02"),
        120_000_000,
        AssetPriceSource::Manual,
    ))
    .await
    .unwrap();

    let prices = repo.get_all_for_asset("asset-1").await.unwrap();
    assert_eq!(prices.len(), 3);
    assert_eq!(prices[0].date, day("2026-01-03"));
    assert_eq!(prices[1].date, day("2026-01-02"));
    assert_eq!(prices[2].date, day("2026-01-01"));
}

// get_all_for_asset — returns empty list when no prices exist for the asset (MKT-072)
#[tokio::test]
async fn get_all_for_asset_returns_empty_list_when_none_recorded() {
    let pool = setup_pool().await;
    seed_asset(&pool, "asset-1").await;
    let repo = SqliteAssetPriceRepository::new(pool);

    let prices = repo.get_all_for_asset("asset-1").await.unwrap();
    assert!(prices.is_empty());
}

// get_all_for_asset — does not return rows belonging to a different asset
#[tokio::test]
async fn get_all_for_asset_scoped_to_requested_asset() {
    let pool = setup_pool().await;
    seed_asset(&pool, "asset-1").await;
    seed_asset(&pool, "asset-2").await;
    let repo = SqliteAssetPriceRepository::new(pool);

    repo.upsert(AssetPrice::restore(
        "asset-1".into(),
        day("2026-01-01"),
        100_000_000,
        AssetPriceSource::Manual,
    ))
    .await
    .unwrap();
    repo.upsert(AssetPrice::restore(
        "asset-2".into(),
        day("2026-01-01"),
        200_000_000,
        AssetPriceSource::Manual,
    ))
    .await
    .unwrap();

    let prices = repo.get_all_for_asset("asset-1").await.unwrap();
    assert_eq!(prices.len(), 1);
    assert_eq!(prices[0].asset_id, "asset-1");
}

// get_by_asset_and_date — returns the record when it exists (MKT-083)
#[tokio::test]
async fn get_by_asset_and_date_returns_record_when_present() {
    let pool = setup_pool().await;
    seed_asset(&pool, "asset-1").await;
    let repo = SqliteAssetPriceRepository::new(pool);

    repo.upsert(AssetPrice::restore(
        "asset-1".into(),
        day("2026-01-01"),
        100_000_000,
        AssetPriceSource::Manual,
    ))
    .await
    .unwrap();

    let result = repo
        .get_by_asset_and_date("asset-1", day("2026-01-01"))
        .await
        .unwrap();
    assert!(result.is_some());
    let price = result.unwrap();
    assert_eq!(price.asset_id, "asset-1");
    assert_eq!(price.date, day("2026-01-01"));
    assert_eq!(price.price, 100_000_000);
}

// get_by_asset_and_date — returns None when no record for that (asset_id, date) exists
#[tokio::test]
async fn get_by_asset_and_date_returns_none_when_absent() {
    let pool = setup_pool().await;
    seed_asset(&pool, "asset-1").await;
    let repo = SqliteAssetPriceRepository::new(pool);

    let result = repo
        .get_by_asset_and_date("asset-1", day("2026-01-01"))
        .await
        .unwrap();
    assert!(result.is_none());
}

// delete — removes the record when it exists (MKT-090)
#[tokio::test]
async fn delete_removes_the_record() {
    let pool = setup_pool().await;
    seed_asset(&pool, "asset-1").await;
    let repo = SqliteAssetPriceRepository::new(pool);

    repo.upsert(AssetPrice::restore(
        "asset-1".into(),
        day("2026-01-01"),
        100_000_000,
        AssetPriceSource::Manual,
    ))
    .await
    .unwrap();
    repo.upsert(AssetPrice::restore(
        "asset-1".into(),
        day("2026-01-02"),
        110_000_000,
        AssetPriceSource::Manual,
    ))
    .await
    .unwrap();

    repo.delete("asset-1", day("2026-01-01")).await.unwrap();

    let prices = repo.get_all_for_asset("asset-1").await.unwrap();
    assert_eq!(prices.len(), 1);
    assert_eq!(prices[0].date, day("2026-01-02"));
}

// delete — is a no-op (does not error) when the record does not exist
// (presence check is the service's responsibility, not the repo's)
#[tokio::test]
async fn delete_is_noop_when_record_absent() {
    let pool = setup_pool().await;
    seed_asset(&pool, "asset-1").await;
    let repo = SqliteAssetPriceRepository::new(pool);

    // Should not error even though no record exists
    let result = repo.delete("asset-1", day("2026-01-01")).await;
    assert!(result.is_ok());
}

// replace_atomic — deletes original_date and upserts at new_date atomically (MKT-084)
#[tokio::test]
async fn replace_atomic_moves_price_to_new_date() {
    let pool = setup_pool().await;
    seed_asset(&pool, "asset-1").await;
    let repo = SqliteAssetPriceRepository::new(pool);

    repo.upsert(AssetPrice::restore(
        "asset-1".into(),
        day("2026-01-01"),
        100_000_000,
        AssetPriceSource::Manual,
    ))
    .await
    .unwrap();

    let new_price = AssetPrice::restore(
        "asset-1".into(),
        day("2026-01-02"),
        110_000_000,
        AssetPriceSource::Manual,
    );
    repo.replace_atomic("asset-1", day("2026-01-01"), new_price)
        .await
        .unwrap();

    let prices = repo.get_all_for_asset("asset-1").await.unwrap();
    assert_eq!(prices.len(), 1, "old date must be gone");
    assert_eq!(prices[0].date, day("2026-01-02"));
    assert_eq!(prices[0].price, 110_000_000);
}

// replace_atomic — overwrites an existing record at new_date (MKT-084, silent overwrite)
#[tokio::test]
async fn replace_atomic_overwrites_existing_record_at_new_date() {
    let pool = setup_pool().await;
    seed_asset(&pool, "asset-1").await;
    let repo = SqliteAssetPriceRepository::new(pool);

    repo.upsert(AssetPrice::restore(
        "asset-1".into(),
        day("2026-01-01"),
        100_000_000,
        AssetPriceSource::Manual,
    ))
    .await
    .unwrap();
    repo.upsert(AssetPrice::restore(
        "asset-1".into(),
        day("2026-01-02"),
        105_000_000,
        AssetPriceSource::Manual,
    ))
    .await
    .unwrap();

    // Move 2026-01-01 to 2026-01-02 — must overwrite 105_000_000
    let new_price = AssetPrice::restore(
        "asset-1".into(),
        day("2026-01-02"),
        200_000_000,
        AssetPriceSource::Manual,
    );
    repo.replace_atomic("asset-1", day("2026-01-01"), new_price)
        .await
        .unwrap();

    let prices = repo.get_all_for_asset("asset-1").await.unwrap();
    assert_eq!(prices.len(), 1);
    assert_eq!(prices[0].date, day("2026-01-02"));
    assert_eq!(prices[0].price, 200_000_000);
}

/// A price row as an older version stored it: its date kept as typed.
async fn seed_price_stored_as_typed(pool: &Pool<Sqlite>, date: &str, price: i64) {
    sqlx::query("INSERT INTO asset_prices (asset_id, date, price, source) VALUES ('asset-1', ?, ?, 'Agent')")
        .bind(date)
        .bind(price)
        .execute(pool)
        .await
        .expect("seed price");
}

// ADR-028, MKT-083, MKT-090 — a price an older version stored under `2026-4-6` is read as
// the day it names, and that day finds it, replaces it and deletes it.
#[tokio::test]
async fn adr_028_a_price_stored_as_typed_is_found_replaced_and_deleted_by_its_day() {
    let pool = setup_pool().await;
    seed_asset(&pool, "asset-1").await;
    seed_price_stored_as_typed(&pool, "2026-4-6", 100_000_000).await;
    seed_price_stored_as_typed(&pool, "2026-4-7", 300_000_000).await;
    let repo = SqliteAssetPriceRepository::new(pool);
    let days = |prices: Vec<AssetPrice>| -> Vec<(Date, i64)> {
        let mut days: Vec<_> = prices
            .iter()
            .map(|price| (price.date, price.price))
            .collect();
        days.sort();
        days
    };

    let found = repo
        .get_by_asset_and_date("asset-1", day("2026-04-06"))
        .await
        .unwrap()
        .expect("the row of that day");
    assert_eq!((found.date, found.price), (day("2026-04-06"), 100_000_000));

    let moved = AssetPrice::restore(
        "asset-1".into(),
        day("2026-04-08"),
        200_000_000,
        AssetPriceSource::Manual,
    );
    repo.replace_atomic("asset-1", day("2026-04-06"), moved)
        .await
        .unwrap();
    let after_the_move = repo.get_all_for_asset("asset-1").await.unwrap();
    assert_eq!(
        days(after_the_move),
        vec![
            (day("2026-04-07"), 300_000_000),
            (day("2026-04-08"), 200_000_000)
        ]
    );

    repo.delete("asset-1", day("2026-04-07")).await.unwrap();
    let after_the_deletion = repo.get_all_for_asset("asset-1").await.unwrap();
    assert_eq!(
        days(after_the_deletion),
        vec![(day("2026-04-08"), 200_000_000)]
    );
}

// ADR-028 — where a day has both rows, the one written `YYYY-MM-DD` is the day's first.
#[tokio::test]
async fn adr_028_the_row_written_in_full_is_found_before_the_one_stored_as_typed() {
    let pool = setup_pool().await;
    seed_asset(&pool, "asset-1").await;
    seed_price_stored_as_typed(&pool, "2026-4-6", 100_000_000).await;
    seed_price_stored_as_typed(&pool, "2026-04-06", 200_000_000).await;
    let repo = SqliteAssetPriceRepository::new(pool);
    let price_of_the_day = || async {
        let found = repo.get_by_asset_and_date("asset-1", day("2026-04-06"));
        found.await.unwrap().map(|price| price.price)
    };

    assert_eq!(price_of_the_day().await, Some(200_000_000));
    repo.delete("asset-1", day("2026-04-06")).await.unwrap();
    assert_eq!(price_of_the_day().await, Some(100_000_000));
    repo.delete("asset-1", day("2026-04-06")).await.unwrap();
    assert_eq!(price_of_the_day().await, None);
}

// ADR-028 — a stored date that names no day fails the read: it is never passed on as text.
#[tokio::test]
async fn adr_028_a_stored_date_that_names_no_day_fails_the_read() {
    let pool = setup_pool().await;
    seed_asset(&pool, "asset-1").await;
    seed_price_stored_as_typed(&pool, "sometime", 100_000_000).await;
    let repo = SqliteAssetPriceRepository::new(pool);

    let error = repo.get_all_for_asset("asset-1").await.unwrap_err();
    assert!(error.to_string().contains("unreadable date"), "{error}");
    assert!(repo.get_latest("asset-1").await.is_err());
}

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

fn factor(date: &str, new: i64, old: i64) -> DatedSplitFactor {
    DatedSplitFactor {
        date: day(date),
        new,
        old,
    }
}

// MKT-230 (#529) — a reading keeps each split; read again unchanged it writes nothing; a moved factor is overwritten; a split no longer
// reported in the range is removed, one before the range is left alone.
#[tokio::test]
async fn mkt_230_a_reading_replaces_the_reported_splits_of_its_range() {
    let pool = make_pool().await;
    seed_asset(&pool, "asset-1").await;
    let repo = SqliteAssetPriceRepository::new(pool.clone());

    let first = [factor("2019-06-03", 3, 1), factor("2022-07-18", 20, 1)];
    assert!(repo
        .record_reported_splits("asset-1", day("2019-01-01"), &first)
        .await
        .unwrap());
    assert!(!repo
        .record_reported_splits("asset-1", day("2019-01-01"), &first)
        .await
        .unwrap());
    let changed = [factor("2022-07-18", 10, 1), factor("2024-03-04", 1, 10)];
    assert!(repo
        .record_reported_splits("asset-1", day("2022-01-01"), &changed)
        .await
        .unwrap());

    let kept = repo.get_reported_splits("asset-1").await.unwrap();
    let kept: Vec<(Date, i64, i64)> = kept
        .iter()
        .map(|split| (split.date, split.new, split.old))
        .collect();
    assert_eq!(
        kept,
        vec![
            (day("2019-06-03"), 3, 1),
            (day("2022-07-18"), 10, 1),
            (day("2024-03-04"), 1, 10)
        ]
    );
    assert!(repo
        .record_reported_splits("asset-1", day("2023-01-01"), &[])
        .await
        .unwrap());
    let dates: Vec<String> = repo
        .get_reported_splits("asset-1")
        .await
        .unwrap()
        .into_iter()
        .map(|split| split.date.to_string())
        .collect();
    assert_eq!(dates, vec!["2019-06-03", "2022-07-18"]);
}

// MKT-230 (#529) — two splits on one date in a reading are one record, the last winning.
#[tokio::test]
async fn mkt_230_two_splits_on_one_date_are_one_record_the_last_winning() {
    let pool = make_pool().await;
    seed_asset(&pool, "asset-1").await;
    let repo = SqliteAssetPriceRepository::new(pool.clone());

    repo.record_reported_splits(
        "asset-1",
        day("2019-01-01"),
        &[factor("2022-07-18", 10, 1), factor("2022-07-18", 20, 1)],
    )
    .await
    .unwrap();

    let kept = repo.get_reported_splits("asset-1").await.unwrap();
    assert_eq!(kept.len(), 1);
    assert_eq!((kept[0].new, kept[0].old), (20, 1));
}
