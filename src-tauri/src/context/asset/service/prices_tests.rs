use super::*;
use crate::context::asset::service::tests::{db_err, make_asset, make_svc, SimulatedDbError};
use crate::context::asset::{
    MockAssetCategoryRepository, MockAssetPriceRepository, MockAssetRepository,
};
use crate::shared::domain::iso_date::day;

/// Ardent, reference `ARD`, with a price on 5 January and one on 9 January.
fn service() -> AssetService {
    let ardent = || {
        Asset::restore(
            "ardent".to_string(),
            AssetKind::Custom,
            "Ardent".to_string(),
            AssetClass::Stocks,
            AssetCategory::from_storage(SYSTEM_CATEGORY_ID.to_string(), "none".to_string()),
            "EUR".to_string(),
            1,
            "ARD".to_string(),
            None,
            false,
            None,
            false,
            false,
        )
    };
    let mut assets = MockAssetRepository::new();
    assets
        .expect_get_all_including_archived()
        .returning(move || Ok(vec![ardent()]));
    assets
        .expect_get_by_id()
        .returning(move |_| Ok(Some(ardent())));
    let mut prices = MockAssetPriceRepository::new();
    prices.expect_get_all_for_asset().returning(|_| {
        Ok([("2024-01-09", 12), ("2024-01-05", 10)]
            .map(|(date, price)| {
                AssetPrice::restore(
                    "ardent".to_string(),
                    date.to_string(),
                    price,
                    AssetPriceSource::Manual,
                )
            })
            .to_vec())
    });
    AssetService::new(
        Box::new(assets),
        Box::new(MockAssetCategoryRepository::new()),
        Box::new(prices),
    )
}

// AGT-071 — the closest earlier price is read, today's when no date is given; none before the
// first one.
#[tokio::test]
async fn agt_071_the_closest_earlier_price_is_read() {
    let service = service();
    let today = day("2024-01-20");
    for (asked, dated, price) in [
        (Some("2024-01-08"), "2024-01-08", Some(10)),
        (None, "2024-01-20", Some(12)),
        (Some("2024-01-04"), "2024-01-04", None),
    ] {
        let read = service
            .price_named("ard", asked.map(day), today)
            .await
            .expect("read");
        assert_eq!((read.asset.id.as_str(), read.date), ("ardent", day(dated)));
        assert_eq!(read.price.map(|price| price.price), price);
    }
}

// AGT-071 — a date in the future, or a name no asset has, is refused.
#[tokio::test]
async fn agt_071_a_future_date_or_an_unknown_name_is_refused() {
    let service = service();
    let today = day("2024-01-20");
    let future = service
        .price_named("ard", Some(day("2024-01-21")), today)
        .await
        .expect_err("future");
    assert_eq!(future, AssetError::DateInFuture);
    let unknown = service
        .price_named("Belmont", None, today)
        .await
        .expect_err("unknown");
    let typed = "Belmont".to_string();
    assert_eq!(unknown, AssetError::NameNotFound { typed });
}

// AGT-075 — the prices of a period, both days included, oldest first.
#[tokio::test]
async fn agt_075_a_period_keeps_both_its_days_oldest_first() {
    let service = service();
    let dates = |listed: ListedPrices| -> Vec<String> {
        listed.page.prices.into_iter().map(|p| p.date).collect()
    };
    let all = service
        .prices_listed("Ardent", None, Some(day("2024-01-09")), 1)
        .await
        .expect("all");
    assert_eq!(all.page.total, 2);
    assert_eq!(dates(all), ["2024-01-05", "2024-01-09"]);
    let later = service
        .prices_listed("Ardent", Some(day("2024-01-06")), None, 1)
        .await
        .expect("later");
    assert_eq!(dates(later), ["2024-01-09"]);
}

fn make_price(asset_id: &str, date: &str, price: i64) -> AssetPrice {
    AssetPrice::restore(
        asset_id.to_string(),
        date.to_string(),
        price,
        AssetPriceSource::Manual,
    )
}

/// Mock asset_repo wired to satisfy `ensure_asset_writable_for_price` for
/// the price-mutation tests: returns a non-archived asset on `get_by_id`.
fn ar_with_writable_asset(id: &'static str) -> MockAssetRepository {
    let mut ar = MockAssetRepository::new();
    ar.expect_get_by_id()
        .times(1)
        .return_once(move |_| Ok(Some(make_asset(id, false))));
    ar
}

// MKT-043 — record_asset_price rejects unknown asset
#[tokio::test]
async fn test_record_asset_price_rejects_unknown_asset() {
    let mut ar = MockAssetRepository::new();
    ar.expect_get_by_id().times(1).return_once(|_| Ok(None));
    let svc = make_svc(
        ar,
        MockAssetCategoryRepository::new(),
        MockAssetPriceRepository::new(),
    );
    let err = svc
        .record_asset_price("nonexistent-id", "2026-01-01", 100.0)
        .await
        .unwrap_err();
    assert!(
        matches!(
            &err,
            AssetError::AssetNotFound { id }
                if id == "nonexistent-id"
        ),
        "got: {err:?}"
    );
}

// AST-006 — record_asset_price rejects archived asset
#[tokio::test]
async fn test_record_asset_price_rejects_archived_asset() {
    let mut ar = MockAssetRepository::new();
    ar.expect_get_by_id()
        .times(1)
        .return_once(|_| Ok(Some(make_asset("archived-id", true))));
    let svc = make_svc(
        ar,
        MockAssetCategoryRepository::new(),
        MockAssetPriceRepository::new(),
    );
    let err = svc
        .record_asset_price("archived-id", "2026-01-01", 100.0)
        .await
        .unwrap_err();
    assert!(matches!(err, AssetError::Archived), "got: {err:?}");
}

// MKT-103 — an agent's price is written with the source Agent, and the latest write
// wins: it is upserted whatever is at that date, never looked up first.
#[tokio::test]
async fn mkt_103_an_agents_price_is_upserted_with_the_source_agent() {
    let mut ar = MockAssetRepository::new();
    ar.expect_get_by_id()
        .times(1)
        .return_once(|_| Ok(Some(make_asset("asset-id", false))));
    let mut pr = MockAssetPriceRepository::new();
    pr.expect_get_by_asset_and_date().never();
    pr.expect_upsert()
        .times(1)
        .withf(|price| {
            price.source == AssetPriceSource::Agent
                && price.date == "2019-12-31"
                && price.price == 512_300_000
        })
        .returning(|_| Ok(()));
    let svc = make_svc(ar, MockAssetCategoryRepository::new(), pr);

    let recorded = svc
        .record_asset_price_by_agent("asset-id", "2019-12-31", 512_300_000)
        .await
        .expect("recorded");
    assert_eq!(
        (recorded.price, recorded.source),
        (512_300_000, AssetPriceSource::Agent)
    );
}

// MKT-103 — an agent's price goes through the rules of a price: an archived or unknown
// asset, a price that is not above zero and a future date are refused, and nothing is
// written.
#[tokio::test]
async fn mkt_103_an_agents_price_is_refused_like_any_price() {
    let mut ar = MockAssetRepository::new();
    ar.expect_get_by_id()
        .withf(|id| id == "archived-id")
        .returning(|_| Ok(Some(make_asset("archived-id", true))));
    ar.expect_get_by_id()
        .withf(|id| id == "asset-id")
        .returning(|_| Ok(Some(make_asset("asset-id", false))));
    ar.expect_get_by_id().returning(|_| Ok(None));
    let mut pr = MockAssetPriceRepository::new();
    pr.expect_upsert().never();
    let svc = make_svc(ar, MockAssetCategoryRepository::new(), pr);

    let refused = |asset: &'static str, date: &'static str, price: i64| {
        let svc = &svc;
        async move {
            svc.record_asset_price_by_agent(asset, date, price)
                .await
                .expect_err("refused")
        }
    };
    assert!(matches!(
        refused("archived-id", "2019-12-31", 1_000_000).await,
        AssetError::Archived
    ));
    assert!(matches!(
        refused("unknown-id", "2019-12-31", 1_000_000).await,
        AssetError::AssetNotFound { .. }
    ));
    assert!(matches!(
        refused("asset-id", "2019-12-31", 0).await,
        AssetError::NotPositive
    ));
    assert!(matches!(
        refused("asset-id", "2999-01-01", 1_000_000).await,
        AssetError::DateInFuture
    ));
}

// CLI-029 — a price the owner typed on the command line is the owner's own: source
// Manual, replacing what was there (MKT-025).
#[tokio::test]
async fn cli_029_a_typed_price_in_micros_is_manual_and_replaces() {
    let mut ar = MockAssetRepository::new();
    ar.expect_get_by_id()
        .times(1)
        .return_once(|_| Ok(Some(make_asset("asset-id", false))));
    let mut pr = MockAssetPriceRepository::new();
    pr.expect_get_by_asset_and_date().never();
    pr.expect_upsert()
        .times(1)
        .withf(|price| price.source == AssetPriceSource::Manual && price.price == 512_300_000)
        .returning(|_| Ok(()));
    let svc = make_svc(ar, MockAssetCategoryRepository::new(), pr);
    let recorded = svc
        .record_asset_price_in_micros("asset-id", "2019-12-31", 512_300_000)
        .await
        .expect("recorded");
    assert_eq!(recorded.price, 512_300_000);
}

// MKT-021 — record_asset_price rejects price <= 0
#[tokio::test]
async fn test_record_asset_price_rejects_non_positive_price() {
    let mut ar = MockAssetRepository::new();
    ar.expect_get_by_id()
        .times(1)
        .return_once(|_| Ok(Some(make_asset("asset-id", false))));
    let svc = make_svc(
        ar,
        MockAssetCategoryRepository::new(),
        MockAssetPriceRepository::new(),
    );
    let err = svc
        .record_asset_price("asset-id", "2026-01-01", 0.0)
        .await
        .unwrap_err();
    assert!(matches!(err, AssetError::NotPositive), "got: {err:?}");
}

// MKT-022 — record_asset_price rejects a future date
#[tokio::test]
async fn test_record_asset_price_rejects_future_date() {
    let mut ar = MockAssetRepository::new();
    ar.expect_get_by_id()
        .times(1)
        .return_once(|_| Ok(Some(make_asset("asset-id", false))));
    let svc = make_svc(
        ar,
        MockAssetCategoryRepository::new(),
        MockAssetPriceRepository::new(),
    );
    let err = svc
        .record_asset_price("asset-id", "2099-12-31", 100.0)
        .await
        .unwrap_err();
    assert!(matches!(err, AssetError::DateInFuture), "got: {err:?}");
}

// MKT-025, MKT-026 — record_asset_price calls upsert with correct micros and publishes event
#[tokio::test]
async fn test_record_asset_price_upserts_and_publishes_event_on_success() {
    let bus = Arc::new(SideEffectEventBus::new());
    let mut rx = bus.subscribe();
    let mut ar = MockAssetRepository::new();
    ar.expect_get_by_id()
        .times(1)
        .return_once(|_| Ok(Some(make_asset("asset-id", false))));
    let mut pr = MockAssetPriceRepository::new();
    pr.expect_upsert()
        .withf(|p| p.asset_id == "asset-id" && p.date == "2026-01-01" && p.price == 150_500_000)
        .times(1)
        .return_once(|_| Ok(()));
    let svc = make_svc(ar, MockAssetCategoryRepository::new(), pr).with_event_bus(bus);
    svc.record_asset_price("asset-id", "2026-01-01", 150.5)
        .await
        .unwrap();
    let event = rx.drain().pop().expect("event not received within 200ms");
    assert_eq!(event, Event::AssetPriceUpdated);
}

// MKT-057 — notify_asset_price_updated publishes AssetPriceUpdated when a bus is configured
#[tokio::test]
async fn notify_asset_price_updated_publishes_event() {
    let bus = Arc::new(SideEffectEventBus::new());
    let mut rx = bus.subscribe();
    let svc = make_svc(
        MockAssetRepository::new(),
        MockAssetCategoryRepository::new(),
        MockAssetPriceRepository::new(),
    )
    .with_event_bus(bus);
    svc.notify_asset_price_updated();
    let event = rx.drain().pop().expect("event not received within 200ms");
    assert_eq!(event, Event::AssetPriceUpdated);
}

// MKT-031 — get_latest_price returns None when no price has been recorded
#[tokio::test]
async fn get_latest_price_returns_none_when_no_price_recorded() {
    let mut pr = MockAssetPriceRepository::new();
    pr.expect_get_latest().times(1).return_once(|_| Ok(None));
    let svc = make_svc(
        MockAssetRepository::new(),
        MockAssetCategoryRepository::new(),
        pr,
    );
    let result = svc.get_latest_price("asset-id").await.unwrap();
    assert!(result.is_none());
}

// MKT-031 — get_latest_price delegates to price_repo.get_latest and returns its result
#[tokio::test]
async fn get_latest_price_returns_latest_price_when_one_exists() {
    let mut pr = MockAssetPriceRepository::new();
    pr.expect_get_latest()
        .times(1)
        .return_once(|_| Ok(Some(make_price("asset-id", "2026-01-03", 120_000_000))));
    let svc = make_svc(
        MockAssetRepository::new(),
        MockAssetCategoryRepository::new(),
        pr,
    );
    let latest = svc.get_latest_price("asset-id").await.unwrap().unwrap();
    assert_eq!(latest.date, "2026-01-03");
    assert_eq!(latest.price, 120_000_000);
}

// -------------------------------------------------------------------------
// get_asset_prices (MKT-072)
// -------------------------------------------------------------------------

// MKT-072 — get_asset_prices returns AssetNotFound for a nonexistent asset_id
#[tokio::test]
async fn test_get_asset_prices_rejects_unknown_asset() {
    let mut ar = MockAssetRepository::new();
    ar.expect_get_by_id().times(1).return_once(|_| Ok(None));
    let svc = make_svc(
        ar,
        MockAssetCategoryRepository::new(),
        MockAssetPriceRepository::new(),
    );
    let err = svc.get_asset_prices("nonexistent-id").await.unwrap_err();
    assert!(
        matches!(
            &err,
            AssetError::AssetNotFound { id }
                if id == "nonexistent-id"
        ),
        "got: {err:?}"
    );
}

// AST-006 — archive blocks mutations only; reads stay available.
#[tokio::test]
async fn test_get_asset_prices_succeeds_for_archived_asset() {
    let mut ar = MockAssetRepository::new();
    ar.expect_get_by_id()
        .times(1)
        .return_once(|_| Ok(Some(make_asset("archived-id", true))));
    let mut pr = MockAssetPriceRepository::new();
    pr.expect_get_all_for_asset()
        .times(1)
        .return_once(|_| Ok(vec![make_price("archived-id", "2026-01-01", 100_000_000)]));
    let svc = make_svc(ar, MockAssetCategoryRepository::new(), pr);
    let prices = svc.get_asset_prices("archived-id").await.unwrap();
    assert_eq!(prices.len(), 1);
}

// MKT-072 — get_asset_prices returns an empty list when the asset exists but has no prices
#[tokio::test]
async fn test_get_asset_prices_returns_empty_list_when_no_prices() {
    let mut ar = MockAssetRepository::new();
    ar.expect_get_by_id()
        .times(1)
        .return_once(|_| Ok(Some(make_asset("asset-id", false))));
    let mut pr = MockAssetPriceRepository::new();
    pr.expect_get_all_for_asset()
        .times(1)
        .return_once(|_| Ok(vec![]));
    let svc = make_svc(ar, MockAssetCategoryRepository::new(), pr);
    let prices = svc.get_asset_prices("asset-id").await.unwrap();
    assert!(prices.is_empty());
}

// MKT-072 — get_asset_prices passes through whatever order price_repo returns
#[tokio::test]
async fn test_get_asset_prices_returns_all_records_sorted_date_descending() {
    let mut ar = MockAssetRepository::new();
    ar.expect_get_by_id()
        .times(1)
        .return_once(|_| Ok(Some(make_asset("asset-id", false))));
    let mut pr = MockAssetPriceRepository::new();
    pr.expect_get_all_for_asset().times(1).return_once(|_| {
        Ok(vec![
            make_price("asset-id", "2026-01-03", 130_000_000),
            make_price("asset-id", "2026-01-02", 120_000_000),
            make_price("asset-id", "2026-01-01", 100_000_000),
        ])
    });
    let svc = make_svc(ar, MockAssetCategoryRepository::new(), pr);
    let prices = svc.get_asset_prices("asset-id").await.unwrap();
    assert_eq!(prices.len(), 3);
    assert_eq!(prices[0].date, "2026-01-03");
    assert_eq!(prices[1].date, "2026-01-02");
    assert_eq!(prices[2].date, "2026-01-01");
    assert_eq!(prices[0].price, 130_000_000);
    assert_eq!(prices[1].price, 120_000_000);
    assert_eq!(prices[2].price, 100_000_000);
}

// MKT-072 — get_asset_prices calls price_repo with the requested asset_id
#[tokio::test]
async fn test_get_asset_prices_scoped_to_requested_asset() {
    let mut ar = MockAssetRepository::new();
    ar.expect_get_by_id()
        .withf(|id| id == "asset-a-id")
        .times(1)
        .return_once(|_| Ok(Some(make_asset("asset-a-id", false))));
    let mut pr = MockAssetPriceRepository::new();
    pr.expect_get_all_for_asset()
        .withf(|id| id == "asset-a-id")
        .times(1)
        .return_once(|_| Ok(vec![make_price("asset-a-id", "2026-01-01", 100_000_000)]));
    let svc = make_svc(ar, MockAssetCategoryRepository::new(), pr);
    let prices = svc.get_asset_prices("asset-a-id").await.unwrap();
    assert_eq!(prices.len(), 1);
    assert_eq!(prices[0].asset_id, "asset-a-id");
}

// -------------------------------------------------------------------------
// update_asset_price (MKT-082, MKT-083, MKT-084, MKT-085)
// -------------------------------------------------------------------------

// MKT-082 — validation runs before any repo call; no mock expectations needed
#[tokio::test]
async fn test_update_asset_price_rejects_non_positive_price() {
    let svc = make_svc(
        MockAssetRepository::new(),
        MockAssetCategoryRepository::new(),
        MockAssetPriceRepository::new(),
    );
    let err = svc
        .update_asset_price("asset-id", "2026-01-01", "2026-01-01", 0.0)
        .await
        .unwrap_err();
    assert!(matches!(err, AssetError::NotPositive), "got: {err:?}");
}

// MKT-082 — non-finite check runs before micro conversion; no repo calls
#[tokio::test]
async fn test_update_asset_price_rejects_non_finite_price() {
    let svc = make_svc(
        MockAssetRepository::new(),
        MockAssetCategoryRepository::new(),
        MockAssetPriceRepository::new(),
    );
    let err = svc
        .update_asset_price("asset-id", "2026-01-01", "2026-01-01", f64::NAN)
        .await
        .unwrap_err();
    assert!(matches!(err, AssetError::NonFinite), "got: {err:?}");
}

// MKT-082 — future new_date rejected by AssetPrice::new before DB lookup
#[tokio::test]
async fn test_update_asset_price_rejects_future_date() {
    let svc = make_svc(
        MockAssetRepository::new(),
        MockAssetCategoryRepository::new(),
        MockAssetPriceRepository::new(),
    );
    let err = svc
        .update_asset_price("asset-id", "2026-01-01", "2099-12-31", 150.0)
        .await
        .unwrap_err();
    assert!(matches!(err, AssetError::DateInFuture), "got: {err:?}");
}

// AST-006 — update_asset_price rejects archived asset
#[tokio::test]
async fn test_update_asset_price_rejects_archived_asset() {
    let mut ar = MockAssetRepository::new();
    ar.expect_get_by_id()
        .times(1)
        .return_once(|_| Ok(Some(make_asset("archived-id", true))));
    let svc = make_svc(
        ar,
        MockAssetCategoryRepository::new(),
        MockAssetPriceRepository::new(),
    );
    let err = svc
        .update_asset_price("archived-id", "2026-01-01", "2026-01-01", 100.0)
        .await
        .unwrap_err();
    assert!(matches!(err, AssetError::Archived), "got: {err:?}");
}

// MKT-083 — returns NotFound when get_by_asset_and_date returns None
#[tokio::test]
async fn test_update_asset_price_returns_not_found_for_missing_record() {
    let mut pr = MockAssetPriceRepository::new();
    pr.expect_get_by_asset_and_date()
        .times(1)
        .return_once(|_, _| Ok(None));
    let svc = make_svc(
        ar_with_writable_asset("asset-id"),
        MockAssetCategoryRepository::new(),
        pr,
    );
    let err = svc
        .update_asset_price("asset-id", "2026-01-01", "2026-01-01", 100.0)
        .await
        .unwrap_err();
    assert!(
        matches!(
            &err,
            AssetError::PriceNotFound { asset_id, date }
                if asset_id == "asset-id" && date == "2026-01-01"
        ),
        "got: {err:?}"
    );
}

// MKT-083 — same original_date and new_date: service calls upsert (not replace_atomic)
#[tokio::test]
async fn test_update_asset_price_same_date_updates_price_in_place() {
    let mut pr = MockAssetPriceRepository::new();
    pr.expect_get_by_asset_and_date()
        .times(1)
        .return_once(|_, _| Ok(Some(make_price("asset-id", "2026-01-01", 100_000_000))));
    pr.expect_upsert()
        .withf(|p| p.date == "2026-01-01" && p.price == 150_000_000)
        .times(1)
        .return_once(|_| Ok(()));
    let svc = make_svc(
        ar_with_writable_asset("asset-id"),
        MockAssetCategoryRepository::new(),
        pr,
    );
    svc.update_asset_price("asset-id", "2026-01-01", "2026-01-01", 150.0)
        .await
        .unwrap();
}

// MKT-084 — different dates: service calls replace_atomic with original_date and new price
#[tokio::test]
async fn test_update_asset_price_date_change_deletes_old_and_upserts_new() {
    let mut pr = MockAssetPriceRepository::new();
    pr.expect_get_by_asset_and_date()
        .times(1)
        .return_once(|_, _| Ok(Some(make_price("asset-id", "2026-01-01", 100_000_000))));
    pr.expect_replace_atomic()
        .withf(|id, orig, new_p| {
            id == "asset-id"
                && orig == "2026-01-01"
                && new_p.date == "2026-01-02"
                && new_p.price == 110_000_000
        })
        .times(1)
        .return_once(|_, _, _| Ok(()));
    let svc = make_svc(
        ar_with_writable_asset("asset-id"),
        MockAssetCategoryRepository::new(),
        pr,
    );
    svc.update_asset_price("asset-id", "2026-01-01", "2026-01-02", 110.0)
        .await
        .unwrap();
}

// MKT-084 — date change always calls replace_atomic regardless of whether target date exists
#[tokio::test]
async fn test_update_asset_price_date_change_overwrites_existing_target_date() {
    let mut pr = MockAssetPriceRepository::new();
    pr.expect_get_by_asset_and_date()
        .times(1)
        .return_once(|_, _| Ok(Some(make_price("asset-id", "2026-01-01", 100_000_000))));
    pr.expect_replace_atomic()
        .withf(|id, orig, new_p| {
            id == "asset-id"
                && orig == "2026-01-01"
                && new_p.date == "2026-01-02"
                && new_p.price == 200_000_000
        })
        .times(1)
        .return_once(|_, _, _| Ok(()));
    let svc = make_svc(
        ar_with_writable_asset("asset-id"),
        MockAssetCategoryRepository::new(),
        pr,
    );
    svc.update_asset_price("asset-id", "2026-01-01", "2026-01-02", 200.0)
        .await
        .unwrap();
}

// MKT-085 — publishes AssetPriceUpdated after a successful update
#[tokio::test]
async fn test_update_asset_price_publishes_asset_price_updated_event() {
    let bus = Arc::new(SideEffectEventBus::new());
    let mut rx = bus.subscribe();
    let mut pr = MockAssetPriceRepository::new();
    pr.expect_get_by_asset_and_date()
        .times(1)
        .return_once(|_, _| Ok(Some(make_price("asset-id", "2026-01-01", 100_000_000))));
    pr.expect_upsert().times(1).return_once(|_| Ok(()));
    let svc = make_svc(
        ar_with_writable_asset("asset-id"),
        MockAssetCategoryRepository::new(),
        pr,
    )
    .with_event_bus(bus);
    svc.update_asset_price("asset-id", "2026-01-01", "2026-01-01", 150.0)
        .await
        .unwrap();
    let event = rx.drain().pop().expect("event not received within 200ms");
    assert_eq!(event, Event::AssetPriceUpdated);
}

// -------------------------------------------------------------------------
// delete_asset_price (MKT-090, MKT-091)
// -------------------------------------------------------------------------

// AST-006 — delete_asset_price rejects archived asset
#[tokio::test]
async fn test_delete_asset_price_rejects_archived_asset() {
    let mut ar = MockAssetRepository::new();
    ar.expect_get_by_id()
        .times(1)
        .return_once(|_| Ok(Some(make_asset("archived-id", true))));
    let svc = make_svc(
        ar,
        MockAssetCategoryRepository::new(),
        MockAssetPriceRepository::new(),
    );
    let err = svc
        .delete_asset_price("archived-id", "2026-01-01")
        .await
        .unwrap_err();
    assert!(matches!(err, AssetError::Archived), "got: {err:?}");
}

// MKT-090 — returns NotFound when get_by_asset_and_date returns None
#[tokio::test]
async fn delete_asset_price_returns_not_found_for_missing_record() {
    let mut pr = MockAssetPriceRepository::new();
    pr.expect_get_by_asset_and_date()
        .times(1)
        .return_once(|_, _| Ok(None));
    let svc = make_svc(
        ar_with_writable_asset("asset-id"),
        MockAssetCategoryRepository::new(),
        pr,
    );
    let err = svc
        .delete_asset_price("asset-id", "2026-01-01")
        .await
        .unwrap_err();
    assert!(
        matches!(
            &err,
            AssetError::PriceNotFound { asset_id, date }
                if asset_id == "asset-id" && date == "2026-01-01"
        ),
        "got: {err:?}"
    );
}

// MKT-090 — calls price_repo.delete with the correct (asset_id, date) after existence check
#[tokio::test]
async fn delete_asset_price_removes_the_record() {
    let mut pr = MockAssetPriceRepository::new();
    pr.expect_get_by_asset_and_date()
        .times(1)
        .return_once(|_, _| Ok(Some(make_price("asset-id", "2026-01-01", 100_000_000))));
    pr.expect_delete()
        .withf(|id, date| id == "asset-id" && date == "2026-01-01")
        .times(1)
        .return_once(|_, _| Ok(()));
    let svc = make_svc(
        ar_with_writable_asset("asset-id"),
        MockAssetCategoryRepository::new(),
        pr,
    );
    svc.delete_asset_price("asset-id", "2026-01-01")
        .await
        .unwrap();
}

// MKT-091 — publishes AssetPriceUpdated after a successful delete
#[tokio::test]
async fn delete_asset_price_publishes_asset_price_updated_event() {
    let bus = Arc::new(SideEffectEventBus::new());
    let mut rx = bus.subscribe();
    let mut pr = MockAssetPriceRepository::new();
    pr.expect_get_by_asset_and_date()
        .times(1)
        .return_once(|_, _| Ok(Some(make_price("asset-id", "2026-01-01", 100_000_000))));
    pr.expect_delete().times(1).return_once(|_, _| Ok(()));
    let svc = make_svc(
        ar_with_writable_asset("asset-id"),
        MockAssetCategoryRepository::new(),
        pr,
    )
    .with_event_bus(bus);
    svc.delete_asset_price("asset-id", "2026-01-01")
        .await
        .unwrap();
    let event = rx.drain().pop().expect("event not received within 200ms");
    assert_eq!(event, Event::AssetPriceUpdated);
}

// -------------------------------------------------------------------------
// Asset price — infra-translation coverage (gold rule)
// -------------------------------------------------------------------------

// record_asset_price translates raw asset_repo failure → DatabaseError on the asset leaf
#[tokio::test]
async fn record_asset_price_translates_asset_repo_failure_to_database_error() {
    let mut ar = MockAssetRepository::new();
    ar.expect_get_by_id()
        .times(1)
        .return_once(|_| Err(db_err()));
    let svc = make_svc(
        ar,
        MockAssetCategoryRepository::new(),
        MockAssetPriceRepository::new(),
    );
    let err = svc
        .record_asset_price("asset-id", "2026-01-01", 100.0)
        .await
        .unwrap_err();
    assert!(matches!(err, AssetError::DatabaseError), "got: {err:?}");
}

// record_asset_price translates raw price_repo upsert failure → DatabaseError on the price leaf
#[tokio::test]
async fn record_asset_price_translates_price_repo_failure_to_database_error() {
    let mut ar = MockAssetRepository::new();
    ar.expect_get_by_id()
        .times(1)
        .return_once(|_| Ok(Some(make_asset("asset-id", false))));
    let mut pr = MockAssetPriceRepository::new();
    pr.expect_upsert().times(1).return_once(|_| Err(db_err()));
    let svc = make_svc(ar, MockAssetCategoryRepository::new(), pr);
    let err = svc
        .record_asset_price("asset-id", "2026-01-01", 150.0)
        .await
        .unwrap_err();
    assert!(matches!(err, AssetError::DatabaseError), "got: {err:?}");
}

// get_asset_prices translates raw price_repo get_all failure → DatabaseError
#[tokio::test]
async fn get_asset_prices_translates_price_repo_failure_to_database_error() {
    let mut ar = MockAssetRepository::new();
    ar.expect_get_by_id()
        .times(1)
        .return_once(|_| Ok(Some(make_asset("asset-id", false))));
    let mut pr = MockAssetPriceRepository::new();
    pr.expect_get_all_for_asset()
        .times(1)
        .return_once(|_| Err(db_err()));
    let svc = make_svc(ar, MockAssetCategoryRepository::new(), pr);
    let err = svc.get_asset_prices("asset-id").await.unwrap_err();
    assert!(matches!(err, AssetError::DatabaseError), "got: {err:?}");
}

// update_asset_price (different dates) translates raw replace_atomic failure → DatabaseError
#[tokio::test]
async fn update_asset_price_translates_replace_atomic_failure_to_database_error() {
    let mut pr = MockAssetPriceRepository::new();
    pr.expect_get_by_asset_and_date()
        .times(1)
        .return_once(|_, _| Ok(Some(make_price("asset-id", "2026-01-01", 100_000_000))));
    pr.expect_replace_atomic()
        .times(1)
        .return_once(|_, _, _| Err(db_err()));
    let svc = make_svc(
        ar_with_writable_asset("asset-id"),
        MockAssetCategoryRepository::new(),
        pr,
    );
    let err = svc
        .update_asset_price("asset-id", "2026-01-01", "2026-01-02", 110.0)
        .await
        .unwrap_err();
    assert!(matches!(err, AssetError::DatabaseError), "got: {err:?}");
}

// delete_asset_price translates raw price_repo delete failure → DatabaseError
#[tokio::test]
async fn delete_asset_price_translates_repo_failure_to_database_error() {
    let mut pr = MockAssetPriceRepository::new();
    pr.expect_get_by_asset_and_date()
        .times(1)
        .return_once(|_, _| Ok(Some(make_price("asset-id", "2026-01-01", 100_000_000))));
    pr.expect_delete()
        .times(1)
        .return_once(|_, _| Err(db_err()));
    let svc = make_svc(
        ar_with_writable_asset("asset-id"),
        MockAssetCategoryRepository::new(),
        pr,
    );
    let err = svc
        .delete_asset_price("asset-id", "2026-01-01")
        .await
        .unwrap_err();
    assert!(matches!(err, AssetError::DatabaseError), "got: {err:?}");
}

// update_asset_price surfaces InvalidDateFormat for a malformed new_date,
// echoing the offending input on the wire (boyscout: previously surfaced as opaque Unknown).
#[tokio::test]
async fn update_asset_price_surfaces_invalid_date_format() {
    let svc = make_svc(
        MockAssetRepository::new(),
        MockAssetCategoryRepository::new(),
        MockAssetPriceRepository::new(),
    );
    let err = svc
        .update_asset_price("asset-id", "2026-01-01", "not-a-date", 100.0)
        .await
        .unwrap_err();
    assert!(
        matches!(
            &err,
            AssetError::InvalidDateFormat { date }
                if date == "not-a-date"
        ),
        "got: {err:?}"
    );
}

// ── Mock-based unit tests for event bus branches and error paths ──────────

// SPF-034 — each DatedClose is upserted with source=YahooFinance; the
// returned count matches the number of entries written.
#[tokio::test]
async fn record_daily_closes_upserts_each_entry_with_yahoo_finance_source() {
    let mut pr = MockAssetPriceRepository::new();
    pr.expect_upsert()
        .withf(|p| {
            p.asset_id == "asset-id"
                && p.source == AssetPriceSource::YahooFinance
                && (p.date == "2026-06-08" || p.date == "2026-06-09")
        })
        .times(2)
        .returning(|_| Ok(()));
    let svc = make_svc(
        MockAssetRepository::new(),
        MockAssetCategoryRepository::new(),
        pr,
    );
    let count = svc
        .record_daily_closes(
            "asset-id",
            vec![
                DatedClose {
                    date: "2026-06-08".to_string(),
                    price: 290_000_000,
                },
                DatedClose {
                    date: "2026-06-09".to_string(),
                    price: 291_000_000,
                },
            ],
        )
        .await
        .unwrap();
    assert_eq!(count, 2, "SPF-050 relies on this count for updated_count");
}

// MKT-021 — a close past the largest amount is skipped, not stored, by
// the daily closes and by the backfill; the others are written.
#[tokio::test]
async fn a_close_past_the_limit_is_skipped() {
    use crate::shared::domain::amount::LARGEST_AMOUNT;
    let closes = || {
        vec![
            DatedClose {
                date: "2026-06-08".to_string(),
                price: LARGEST_AMOUNT + 1,
            },
            DatedClose {
                date: "2026-06-09".to_string(),
                price: LARGEST_AMOUNT,
            },
        ]
    };
    let mut pr = MockAssetPriceRepository::new();
    pr.expect_get_all_for_asset().return_once(|_| Ok(vec![]));
    pr.expect_upsert()
        .withf(|p| p.date == "2026-06-09" && p.price == LARGEST_AMOUNT)
        .times(2)
        .returning(|_| Ok(()));
    let svc = make_svc(
        MockAssetRepository::new(),
        MockAssetCategoryRepository::new(),
        pr,
    );

    let daily = svc.record_daily_closes("asset-id", closes()).await;
    let filled = svc.record_missing_daily_closes("asset-id", closes()).await;

    let (daily, filled) = (
        daily.expect("the daily closes"),
        filled.expect("the backfill"),
    );
    assert_eq!(daily, 1);
    assert_eq!(filled.written, 1);
}

// SPF-032 — an empty series (all days absent — non-trading days) writes
// nothing and returns Ok(0); this is not a skip or an error.
#[tokio::test]
async fn record_daily_closes_with_empty_series_writes_nothing() {
    let mut pr = MockAssetPriceRepository::new();
    pr.expect_upsert().times(0);
    let svc = make_svc(
        MockAssetRepository::new(),
        MockAssetCategoryRepository::new(),
        pr,
    );
    let count = svc.record_daily_closes("asset-id", vec![]).await.unwrap();
    assert_eq!(count, 0);
}

// A per-write repository failure surfaces as the typed DatabaseError.
#[tokio::test]
async fn record_daily_closes_surfaces_database_error_on_upsert_failure() {
    let mut pr = MockAssetPriceRepository::new();
    pr.expect_upsert()
        .return_once(|_| Err(SimulatedDbError.into()));
    let svc = make_svc(
        MockAssetRepository::new(),
        MockAssetCategoryRepository::new(),
        pr,
    );
    let err = svc
        .record_daily_closes(
            "asset-id",
            vec![DatedClose {
                date: "2026-06-08".to_string(),
                price: 290_000_000,
            }],
        )
        .await
        .unwrap_err();
    assert!(matches!(err, AssetError::DatabaseError), "got: {err:?}");
}

fn backfill_close(date: &str) -> DatedClose {
    DatedClose {
        date: date.to_string(),
        price: 100_000_000,
    }
}

// MKT-192/194 — only the dates with no recorded price are written, whatever the
// recorded price's source; the others are counted as skipped.
#[tokio::test]
async fn record_missing_daily_closes_writes_only_the_dates_without_a_price() {
    let mut pr = MockAssetPriceRepository::new();
    pr.expect_get_all_for_asset().times(1).return_once(|_| {
        Ok(vec![AssetPrice::restore(
            "asset-id".to_string(),
            "2026-06-09".to_string(),
            50_000_000,
            AssetPriceSource::Manual,
        )])
    });
    pr.expect_upsert()
        .withf(|p| {
            p.asset_id == "asset-id"
                && p.source == AssetPriceSource::YahooFinance
                && (p.date == "2026-06-08" || p.date == "2026-06-10")
        })
        .times(2)
        .returning(|_| Ok(()));
    let svc = make_svc(
        MockAssetRepository::new(),
        MockAssetCategoryRepository::new(),
        pr,
    );

    let fill = svc
        .record_missing_daily_closes(
            "asset-id",
            vec![
                backfill_close("2026-06-08"),
                backfill_close("2026-06-09"),
                backfill_close("2026-06-10"),
            ],
        )
        .await
        .unwrap();

    assert_eq!(
        fill,
        PriceHistoryBackfillOutcome {
            written: 2,
            already_priced: 1
        }
    );
}

// MKT-194 — a backfill that wrote at least one close publishes AssetPriceUpdated.
#[tokio::test]
async fn record_missing_daily_closes_publishes_when_a_close_was_written() {
    let bus = Arc::new(SideEffectEventBus::new());
    let mut rx = bus.subscribe();
    let mut pr = MockAssetPriceRepository::new();
    pr.expect_get_all_for_asset().return_once(|_| Ok(vec![]));
    pr.expect_upsert().times(1).returning(|_| Ok(()));
    let svc = make_svc(
        MockAssetRepository::new(),
        MockAssetCategoryRepository::new(),
        pr,
    )
    .with_event_bus(bus);

    svc.record_missing_daily_closes("asset-id", vec![backfill_close("2026-06-08")])
        .await
        .unwrap();

    let event = rx.drain().pop().expect("event not received within 200ms");
    assert_eq!(event, Event::AssetPriceUpdated);
}

// MKT-194 — a backfill that wrote nothing publishes nothing. The test above
// proves the same bus wiring does deliver the event when a close is written.
#[tokio::test]
async fn record_missing_daily_closes_publishes_nothing_when_every_date_had_a_price() {
    let bus = Arc::new(SideEffectEventBus::new());
    let mut rx = bus.subscribe();
    let mut pr = MockAssetPriceRepository::new();
    pr.expect_get_all_for_asset().return_once(|_| {
        Ok(vec![AssetPrice::restore(
            "asset-id".to_string(),
            "2026-06-08".to_string(),
            50_000_000,
            AssetPriceSource::YahooFinance,
        )])
    });
    pr.expect_upsert().times(0);
    let svc = make_svc(
        MockAssetRepository::new(),
        MockAssetCategoryRepository::new(),
        pr,
    )
    .with_event_bus(bus);

    let fill = svc
        .record_missing_daily_closes("asset-id", vec![backfill_close("2026-06-08")])
        .await
        .unwrap();

    assert_eq!(
        fill,
        PriceHistoryBackfillOutcome {
            written: 0,
            already_priced: 1
        }
    );
    assert!(
        rx.drain().is_empty(),
        "no event may be published when nothing was written"
    );
}

// A price listing failure surfaces as DatabaseError before any write.
#[tokio::test]
async fn record_missing_daily_closes_surfaces_a_listing_failure() {
    let mut pr = MockAssetPriceRepository::new();
    pr.expect_get_all_for_asset()
        .return_once(|_| Err(SimulatedDbError.into()));
    pr.expect_upsert().times(0);
    let svc = make_svc(
        MockAssetRepository::new(),
        MockAssetCategoryRepository::new(),
        pr,
    );

    let err = svc
        .record_missing_daily_closes("asset-id", vec![backfill_close("2026-06-08")])
        .await
        .unwrap_err();

    assert!(matches!(err, AssetError::DatabaseError), "got: {err:?}");
}
