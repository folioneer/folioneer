use super::*;
use crate::context::account::{
    Account, Holding, MockAccountServiceContract, Transaction, TransactionType,
};
use crate::context::asset::{
    Asset, AssetCategory, AssetClass, MockAssetServiceContract, MockPriceProvider,
    SYSTEM_CATEGORY_ID,
};
use crate::core::cash::system_cash_asset_id;
use crate::shared::domain::iso_date::day;
use crate::shared::domain::quantity::from_surface;

const ACCOUNT: &str = "acc-1";
const ASSET: &str = "asset-1";

fn today() -> NaiveDate {
    NaiveDate::from_ymd_opt(2024, 6, 30).expect("valid date")
}

fn date(iso: &str) -> NaiveDate {
    NaiveDate::parse_from_str(iso, "%Y-%m-%d").expect("valid ISO date")
}

fn make_account() -> Account {
    Account::restore(
        ACCOUNT.to_string(),
        "Portfolio".to_string(),
        String::new(),
        "EUR".to_string(),
        false,
    )
}

fn make_asset(reference: &str, archived: bool, locked: bool) -> Asset {
    Asset::restore(
        ASSET.to_string(),
        crate::context::asset::AssetKind::Custom,
        "Air Liquide".to_string(),
        AssetClass::Stocks,
        AssetCategory::from_storage(
            SYSTEM_CATEGORY_ID.to_string(),
            "generic.uncategorized".to_string(),
        ),
        "EUR".to_string(),
        1,
        reference.to_string(),
        None,
        archived,
        None,
        locked,
        false,
    )
}

fn make_transaction(asset_id: &str, date: &str) -> Transaction {
    Transaction::restore(
        format!("tx-{asset_id}-{date}"),
        ACCOUNT.to_string(),
        asset_id.to_string(),
        TransactionType::Purchase,
        day(date),
        from_surface(1_000_000),
        50_000_000,
        1_000_000,
        0,
        50_000_000,
        None,
        None,
        format!("{date}T10:00:00"),
    )
}

fn close(date: &str) -> DatedClose {
    DatedClose {
        date: date.to_string(),
        price: 10_000_000,
    }
}

/// An account whose transactions on `ASSET` are `transactions`, holding
/// `quantity` of it today.
fn account_holding(transactions: Vec<Transaction>, quantity: i64) -> MockAccountServiceContract {
    let mut account_service = MockAccountServiceContract::new();
    account_service
        .expect_get_by_id()
        .returning(|_| Ok(Some(make_account())));
    account_service
        .expect_get_all_transactions_for_account()
        .returning(move |_| Ok(transactions.clone()));
    account_service
        .expect_get_holding_by_account_asset()
        .returning(move |_, _| {
            Ok(Some(Holding::restore(
                "holding-1".to_string(),
                ACCOUNT.to_string(),
                ASSET.to_string(),
                crate::shared::domain::quantity::from_surface(quantity),
                50_000_000,
                0,
                None,
            )))
        });
    account_service
}

fn asset_service_serving(asset: Asset) -> MockAssetServiceContract {
    let mut asset_service = MockAssetServiceContract::new();
    asset_service
        .expect_get_asset_by_id()
        .returning(move |_| Ok(Some(asset.clone())));
    asset_service
}

/// Builds the use case; a test that sets no expectation of its own on the splits gets
/// a provider reporting none and a service keeping them (MKT-230).
fn make_use_case(
    account_service: MockAccountServiceContract,
    mut asset_service: MockAssetServiceContract,
    mut price_provider: MockPriceProvider,
) -> PriceHistoryBackfillUseCase {
    price_provider
        .expect_fetch_splits()
        .returning(|_, _| Ok(Vec::new()));
    asset_service
        .expect_record_reported_splits()
        .returning(|_, _, _| Ok(()));
    PriceHistoryBackfillUseCase::new(
        Arc::new(account_service),
        Arc::new(asset_service),
        Arc::new(price_provider),
        Arc::new(today),
    )
}

fn filled(written: u32) -> PriceHistoryBackfillOutcome {
    PriceHistoryBackfillOutcome {
        written,
        already_priced: 0,
    }
}

// MKT-196 — an unknown account is rejected before the asset is looked up.
#[tokio::test]
async fn backfill_rejects_an_unknown_account() {
    let mut account_service = MockAccountServiceContract::new();
    account_service.expect_get_by_id().returning(|_| Ok(None));
    let mut asset_service = MockAssetServiceContract::new();
    asset_service.expect_get_asset_by_id().times(0);

    let error = make_use_case(account_service, asset_service, MockPriceProvider::new())
        .backfill(ACCOUNT, ASSET)
        .await
        .unwrap_err();

    assert!(
        matches!(
            &error,
            PriceHistoryBackfillError::Account(AccountError::AccountNotFound { account_id })
                if account_id == ACCOUNT
        ),
        "got: {error:?}"
    );
}

// MKT-196 — the system Cash Asset is rejected without an asset lookup.
#[tokio::test]
async fn backfill_rejects_the_system_cash_asset_without_a_lookup() {
    let mut asset_service = MockAssetServiceContract::new();
    asset_service.expect_get_asset_by_id().times(0);

    let error = make_use_case(
        account_holding(vec![], 0),
        asset_service,
        MockPriceProvider::new(),
    )
    .backfill(ACCOUNT, &system_cash_asset_id("EUR"))
    .await
    .unwrap_err();

    assert!(
        matches!(
            error,
            PriceHistoryBackfillError::Asset(AssetError::CashAssetNotEditable)
        ),
        "got: {error:?}"
    );
}

// MKT-196 — an unknown asset is rejected with its id.
#[tokio::test]
async fn backfill_rejects_an_unknown_asset() {
    let mut asset_service = MockAssetServiceContract::new();
    asset_service
        .expect_get_asset_by_id()
        .returning(|_| Ok(None));

    let error = make_use_case(
        account_holding(vec![], 0),
        asset_service,
        MockPriceProvider::new(),
    )
    .backfill(ACCOUNT, ASSET)
    .await
    .unwrap_err();

    assert!(
        matches!(
            &error,
            PriceHistoryBackfillError::Asset(AssetError::AssetNotFound { id }) if id == ASSET
        ),
        "got: {error:?}"
    );
}

// MKT-196 / AST-006 — an archived asset is rejected before any request.
#[tokio::test]
async fn backfill_rejects_an_archived_asset_without_a_request() {
    let mut price_provider = MockPriceProvider::new();
    price_provider.expect_fetch_daily_closes().times(0);
    // MKT-230 — a backfill rejected as an unresolvable ticker reads no splits.
    price_provider.expect_fetch_splits().times(0);

    let error = make_use_case(
        account_holding(vec![make_transaction(ASSET, "2024-01-10")], 1_000_000),
        asset_service_serving(make_asset("AI", true, false)),
        price_provider,
    )
    .backfill(ACCOUNT, ASSET)
    .await
    .unwrap_err();

    assert!(
        matches!(
            error,
            PriceHistoryBackfillError::Asset(AssetError::Archived)
        ),
        "got: {error:?}"
    );
}

// MKT-196 / MKT-151 — a refresh-locked asset is rejected before any request.
#[tokio::test]
async fn backfill_rejects_a_locked_asset_without_a_request() {
    let mut price_provider = MockPriceProvider::new();
    price_provider.expect_fetch_daily_closes().times(0);

    let error = make_use_case(
        account_holding(vec![make_transaction(ASSET, "2024-01-10")], 1_000_000),
        asset_service_serving(make_asset("AI", false, true)),
        price_provider,
    )
    .backfill(ACCOUNT, ASSET)
    .await
    .unwrap_err();

    assert!(
        matches!(
            error,
            PriceHistoryBackfillError::Task(PriceHistoryBackfillTask::PriceRefreshBlocked)
        ),
        "got: {error:?}"
    );
}

// MKT-196 — an account with no transaction on the asset never held it; a
// transaction on another asset does not count.
#[tokio::test]
async fn backfill_rejects_an_asset_the_account_never_held() {
    let mut price_provider = MockPriceProvider::new();
    price_provider.expect_fetch_daily_closes().times(0);

    let error = make_use_case(
        account_holding(vec![make_transaction("other-asset", "2024-01-10")], 0),
        asset_service_serving(make_asset("AI", false, false)),
        price_provider,
    )
    .backfill(ACCOUNT, ASSET)
    .await
    .unwrap_err();

    assert!(
        matches!(
            error,
            PriceHistoryBackfillError::Task(PriceHistoryBackfillTask::AssetNeverHeld)
        ),
        "got: {error:?}"
    );
}

// MKT-196 / MKT-110 — a reference no provider symbol derives from is rejected
// as an unresolvable ticker before any request.
#[tokio::test]
async fn backfill_rejects_a_reference_with_no_provider_symbol() {
    let mut price_provider = MockPriceProvider::new();
    price_provider.expect_fetch_daily_closes().times(0);

    let error = make_use_case(
        account_holding(vec![make_transaction(ASSET, "2024-01-10")], 1_000_000),
        asset_service_serving(make_asset("ZZ NOPE", false, false)),
        price_provider,
    )
    .backfill(ACCOUNT, ASSET)
    .await
    .unwrap_err();

    assert!(
        matches!(
            error,
            PriceHistoryBackfillError::Task(PriceHistoryBackfillTask::TickerNotResolved)
        ),
        "got: {error:?}"
    );
}

// MKT-196 — a symbol the provider reports unknown is rejected as an
// unresolvable ticker, and nothing is recorded.
#[tokio::test]
async fn backfill_rejects_a_symbol_the_provider_reports_unknown() {
    let mut price_provider = MockPriceProvider::new();
    price_provider
        .expect_fetch_daily_closes()
        .times(1)
        .returning(|_, _, _| Ok(None));
    price_provider.expect_fetch_splits().times(0);
    let mut asset_service = asset_service_serving(make_asset("AI", false, false));
    asset_service.expect_record_missing_daily_closes().times(0);

    let error = make_use_case(
        account_holding(vec![make_transaction(ASSET, "2024-05-01")], 1_000_000),
        asset_service,
        price_provider,
    )
    .backfill(ACCOUNT, ASSET)
    .await
    .unwrap_err();

    assert!(
        matches!(
            error,
            PriceHistoryBackfillError::Task(PriceHistoryBackfillTask::TickerNotResolved)
        ),
        "got: {error:?}"
    );
}

// MKT-196 — a known symbol served no close over a held period of a week or more
// has no history with the provider: rejected as an unresolvable ticker.
#[tokio::test]
async fn backfill_rejects_a_known_symbol_without_any_close_over_a_week() {
    let mut price_provider = MockPriceProvider::new();
    price_provider
        .expect_fetch_daily_closes()
        .times(1)
        .returning(|_, _, _| Ok(Some(vec![])));
    price_provider.expect_fetch_splits().times(0);
    let mut asset_service = asset_service_serving(make_asset("AI", false, false));
    asset_service.expect_record_missing_daily_closes().times(0);

    let error = make_use_case(
        account_holding(vec![make_transaction(ASSET, "2024-06-20")], 1_000_000),
        asset_service,
        price_provider,
    )
    .backfill(ACCOUNT, ASSET)
    .await
    .unwrap_err();

    assert!(
        matches!(
            error,
            PriceHistoryBackfillError::Task(PriceHistoryBackfillTask::TickerNotResolved)
        ),
        "got: {error:?}"
    );
}

// MKT-196 — a known symbol served no close over a held period shorter than a
// week (a weekend) is not a rejection: no close is recorded and both counts are
// zero. MKT-230 (#609) — its reported splits are still read and kept.
#[tokio::test]
async fn backfill_of_a_period_without_a_close_succeeds_with_nothing_to_fill() {
    let mut price_provider = MockPriceProvider::new();
    price_provider
        .expect_fetch_daily_closes()
        .times(1)
        .returning(|_, _, _| Ok(Some(vec![])));
    price_provider
        .expect_fetch_splits()
        .times(1)
        .returning(|_, _| {
            Ok(vec![crate::context::asset::DatedSplitFactor {
                date: "2024-06-29".into(),
                new: 2,
                old: 1,
            }])
        });
    let mut asset_service = asset_service_serving(make_asset("AI", false, false));
    asset_service
        .expect_record_reported_splits()
        .withf(|asset_id, _, splits| asset_id == ASSET && splits.len() == 1)
        .times(1)
        .returning(|_, _, _| Ok(()));
    asset_service.expect_record_missing_daily_closes().times(0);

    let outcome = make_use_case(
        account_holding(vec![make_transaction(ASSET, "2024-06-29")], 1_000_000),
        asset_service,
        price_provider,
    )
    .backfill(ACCOUNT, ASSET)
    .await
    .unwrap();

    assert_eq!(
        outcome,
        PriceHistoryBackfillOutcome {
            written: 0,
            already_priced: 0
        }
    );
}

// MKT-191 — an active holding is backfilled from its earliest transaction
// through yesterday, never today.
#[tokio::test]
async fn backfill_of_an_active_holding_runs_from_its_first_transaction_through_yesterday() {
    let mut price_provider = MockPriceProvider::new();
    price_provider
        .expect_fetch_daily_closes()
        .withf(|symbol, from, to| symbol == "AI" && from == "2024-02-01" && to == "2024-06-29")
        .times(1)
        .returning(|_, _, _| Ok(Some(vec![close("2024-02-02")])));
    let mut asset_service = asset_service_serving(make_asset("AI", false, false));
    asset_service
        .expect_record_missing_daily_closes()
        .times(1)
        .returning(|_, _| Ok(filled(1)));

    let outcome = make_use_case(
        account_holding(
            vec![
                make_transaction(ASSET, "2024-05-01"),
                make_transaction(ASSET, "2024-02-01"),
            ],
            1_000_000,
        ),
        asset_service,
        price_provider,
    )
    .backfill(ACCOUNT, ASSET)
    .await
    .unwrap();

    assert_eq!(outcome, filled(1));
}

// MKT-191 — a closed holding is backfilled through its latest transaction,
// not through today.
#[tokio::test]
async fn backfill_of_a_closed_holding_ends_on_its_latest_transaction() {
    let mut price_provider = MockPriceProvider::new();
    price_provider
        .expect_fetch_daily_closes()
        .withf(|_, from, to| from == "2024-01-10" && to == "2024-03-05")
        .times(1)
        .returning(|_, _, _| Ok(Some(vec![close("2024-01-11")])));
    let mut asset_service = asset_service_serving(make_asset("AI", false, false));
    asset_service
        .expect_record_missing_daily_closes()
        .returning(|_, _| Ok(filled(1)));

    let outcome = make_use_case(
        account_holding(
            vec![
                make_transaction(ASSET, "2024-01-10"),
                make_transaction(ASSET, "2024-03-05"),
            ],
            0,
        ),
        asset_service,
        price_provider,
    )
    .backfill(ACCOUNT, ASSET)
    .await
    .unwrap();

    assert_eq!(outcome, filled(1));
}

// MKT-191 — a closed holding whose latest transaction is today still ends
// yesterday.
#[tokio::test]
async fn backfill_of_a_holding_closed_today_ends_yesterday() {
    let mut price_provider = MockPriceProvider::new();
    price_provider
        .expect_fetch_daily_closes()
        .withf(|_, from, to| from == "2024-06-10" && to == "2024-06-29")
        .times(1)
        .returning(|_, _, _| Ok(Some(vec![close("2024-06-11")])));
    let mut asset_service = asset_service_serving(make_asset("AI", false, false));
    asset_service
        .expect_record_missing_daily_closes()
        .returning(|_, _| Ok(filled(1)));

    let outcome = make_use_case(
        account_holding(
            vec![
                make_transaction(ASSET, "2024-06-10"),
                make_transaction(ASSET, "2024-06-30"),
            ],
            0,
        ),
        asset_service,
        price_provider,
    )
    .backfill(ACCOUNT, ASSET)
    .await
    .unwrap();

    assert_eq!(outcome, filled(1));
}

// MKT-191/194 — a holding opened today has an empty held period: nothing is
// requested or recorded, and both counts are zero.
#[tokio::test]
async fn backfill_of_a_holding_opened_today_requests_nothing() {
    let mut price_provider = MockPriceProvider::new();
    price_provider.expect_fetch_daily_closes().times(0);
    let mut asset_service = asset_service_serving(make_asset("AI", false, false));
    asset_service.expect_record_missing_daily_closes().times(0);

    let outcome = make_use_case(
        account_holding(vec![make_transaction(ASSET, "2024-06-30")], 1_000_000),
        asset_service,
        price_provider,
    )
    .backfill(ACCOUNT, ASSET)
    .await
    .unwrap();

    assert_eq!(
        outcome,
        PriceHistoryBackfillOutcome {
            written: 0,
            already_priced: 0
        }
    );
}

// MKT-192/193 — the asset service receives only the closes inside the held
// period, one per date, in date order.
#[tokio::test]
async fn backfill_hands_only_the_period_closes_to_the_asset_service_in_date_order() {
    let mut price_provider = MockPriceProvider::new();
    price_provider
        .expect_fetch_daily_closes()
        .returning(|_, _, _| {
            Ok(Some(vec![
                close("2024-06-01"),
                close("2024-04-30"),
                close("2024-05-02"),
                close("2024-05-02"),
            ]))
        });
    let mut asset_service = asset_service_serving(make_asset("AI", false, false));
    asset_service
        .expect_record_missing_daily_closes()
        .withf(|asset_id, closes| {
            let dates: Vec<&str> = closes.iter().map(|close| close.date.as_str()).collect();
            asset_id == ASSET && dates == ["2024-05-02", "2024-06-01"]
        })
        .times(1)
        .returning(|_, _| Ok(filled(2)));

    let outcome = make_use_case(
        account_holding(vec![make_transaction(ASSET, "2024-05-01")], 1_000_000),
        asset_service,
        price_provider,
    )
    .backfill(ACCOUNT, ASSET)
    .await
    .unwrap();

    assert_eq!(outcome, filled(2));
}

// MKT-195 — a failed request rejects the backfill and nothing is recorded.
#[tokio::test]
async fn backfill_rejects_a_failed_request_and_records_nothing() {
    let mut price_provider = MockPriceProvider::new();
    price_provider
        .expect_fetch_daily_closes()
        .returning(|_, _, _| Err(anyhow::anyhow!("connection reset")));
    let mut asset_service = asset_service_serving(make_asset("AI", false, false));
    asset_service.expect_record_missing_daily_closes().times(0);

    let error = make_use_case(
        account_holding(vec![make_transaction(ASSET, "2024-05-01")], 1_000_000),
        asset_service,
        price_provider,
    )
    .backfill(ACCOUNT, ASSET)
    .await
    .unwrap_err();

    assert!(
        matches!(
            error,
            PriceHistoryBackfillError::Task(PriceHistoryBackfillTask::ProviderUnreachable)
        ),
        "got: {error:?}"
    );
}

// An account lookup failure propagates the account context's DatabaseError.
#[tokio::test]
async fn backfill_propagates_an_account_lookup_failure() {
    let mut account_service = MockAccountServiceContract::new();
    account_service
        .expect_get_by_id()
        .returning(|_| Err(AccountError::DatabaseError));

    let error = make_use_case(
        account_service,
        MockAssetServiceContract::new(),
        MockPriceProvider::new(),
    )
    .backfill(ACCOUNT, ASSET)
    .await
    .unwrap_err();

    assert!(
        matches!(
            error,
            PriceHistoryBackfillError::Account(AccountError::DatabaseError)
        ),
        "got: {error:?}"
    );
}

// MKT-195 — a recording failure propagates the asset context's DatabaseError.
#[tokio::test]
async fn backfill_propagates_a_recording_failure() {
    let mut price_provider = MockPriceProvider::new();
    price_provider
        .expect_fetch_daily_closes()
        .returning(|_, _, _| Ok(Some(vec![close("2024-05-02")])));
    let mut asset_service = asset_service_serving(make_asset("AI", false, false));
    asset_service
        .expect_record_missing_daily_closes()
        .returning(|_, _| Err(AssetError::DatabaseError));

    let error = make_use_case(
        account_holding(vec![make_transaction(ASSET, "2024-05-01")], 1_000_000),
        asset_service,
        price_provider,
    )
    .backfill(ACCOUNT, ASSET)
    .await
    .unwrap_err();

    assert!(
        matches!(
            error,
            PriceHistoryBackfillError::Asset(AssetError::DatabaseError)
        ),
        "got: {error:?}"
    );
}

// MKT-193 — a period shorter than a year is one window.
#[test]
fn held_period_windows_keeps_a_short_period_in_one_window() {
    assert_eq!(
        held_period_windows(date("2024-01-10"), date("2024-03-05")),
        vec![(date("2024-01-10"), date("2024-03-05"))]
    );
}

// MKT-193 — a longer period is split into consecutive windows of 365 days,
// the last one ending on the period's last day.
#[test]
fn held_period_windows_splits_a_long_period_into_consecutive_year_windows() {
    assert_eq!(
        held_period_windows(date("2022-01-01"), date("2024-06-30")),
        vec![
            (date("2022-01-01"), date("2022-12-31")),
            (date("2023-01-01"), date("2023-12-31")),
            (date("2024-01-01"), date("2024-06-30")),
        ]
    );
}

// MKT-193 — a period of a single day is one window of that day.
#[test]
fn held_period_windows_of_a_single_day_is_that_day() {
    assert_eq!(
        held_period_windows(date("2024-06-30"), date("2024-06-30")),
        vec![(date("2024-06-30"), date("2024-06-30"))]
    );
}

// MKT-230 (#529) — the splits the provider reports from the held period's start are
// read and kept as the asset's reported splits, beside the closes.
#[tokio::test]
async fn mkt_230_a_backfill_keeps_the_splits_reported_since_the_held_period_starts() {
    let mut price_provider = MockPriceProvider::new();
    price_provider
        .expect_fetch_daily_closes()
        .returning(|_, _, _| Ok(Some(vec![close("2024-02-02")])));
    price_provider
        .expect_fetch_splits()
        .withf(|symbol, from| symbol == "AI" && from == "2024-02-01")
        .times(1)
        .returning(|_, _| {
            Ok(vec![crate::context::asset::DatedSplitFactor {
                date: "2024-04-02".into(),
                new: 2,
                old: 1,
            }])
        });
    let mut asset_service = asset_service_serving(make_asset("AI", false, false));
    asset_service
        .expect_record_reported_splits()
        .withf(|asset_id, from, splits| {
            asset_id == ASSET
                && from == "2024-02-01"
                && splits.len() == 1
                && splits[0].date == "2024-04-02"
                && (splits[0].new, splits[0].old) == (2, 1)
        })
        .times(1)
        .returning(|_, _, _| Ok(()));
    asset_service
        .expect_record_missing_daily_closes()
        .times(1)
        .returning(|_, _| Ok(filled(1)));

    make_use_case(
        account_holding(vec![make_transaction(ASSET, "2024-02-01")], 1_000_000),
        asset_service,
        price_provider,
    )
    .backfill(ACCOUNT, ASSET)
    .await
    .unwrap();
}

// MKT-230 (#609) — a failed split reading over a period with no close rejects the
// backfill as the provider being unreachable.
#[tokio::test]
async fn mkt_230_a_failed_split_reading_without_a_close_rejects_the_backfill() {
    let mut price_provider = MockPriceProvider::new();
    price_provider
        .expect_fetch_daily_closes()
        .returning(|_, _, _| Ok(Some(vec![])));
    price_provider
        .expect_fetch_splits()
        .times(1)
        .returning(|_, _| Err(anyhow::anyhow!("split request failed")));
    let mut asset_service = asset_service_serving(make_asset("AI", false, false));
    asset_service.expect_record_reported_splits().times(0);

    let error = make_use_case(
        account_holding(vec![make_transaction(ASSET, "2024-06-29")], 1_000_000),
        asset_service,
        price_provider,
    )
    .backfill(ACCOUNT, ASSET)
    .await
    .unwrap_err();

    assert!(
        matches!(
            error,
            PriceHistoryBackfillError::Task(PriceHistoryBackfillTask::ProviderUnreachable)
        ),
        "got: {error:?}"
    );
}

// MKT-230 / MKT-193B (#529) — a failed split reading rejects the backfill as a failed
// close request does, and nothing of the reading is kept.
#[tokio::test]
async fn mkt_230_a_failed_split_reading_rejects_the_backfill_and_keeps_nothing() {
    let mut price_provider = MockPriceProvider::new();
    price_provider
        .expect_fetch_daily_closes()
        .returning(|_, _, _| Ok(Some(vec![close("2024-02-02")])));
    price_provider
        .expect_fetch_splits()
        .times(1)
        .returning(|_, _| Err(anyhow::anyhow!("split request failed")));
    let mut asset_service = asset_service_serving(make_asset("AI", false, false));
    asset_service.expect_record_reported_splits().times(0);
    asset_service.expect_record_missing_daily_closes().times(0);

    let error = make_use_case(
        account_holding(vec![make_transaction(ASSET, "2024-02-01")], 1_000_000),
        asset_service,
        price_provider,
    )
    .backfill(ACCOUNT, ASSET)
    .await
    .unwrap_err();

    assert!(matches!(
        error,
        PriceHistoryBackfillError::Task(PriceHistoryBackfillTask::ProviderUnreachable)
    ));
}

// MKT-232 (#529) — a failure to keep the splits rejects the backfill, no close recorded.
#[tokio::test]
async fn mkt_232_a_failure_to_keep_the_splits_rejects_the_backfill() {
    let mut price_provider = MockPriceProvider::new();
    price_provider
        .expect_fetch_daily_closes()
        .returning(|_, _, _| Ok(Some(vec![close("2024-02-02")])));
    let mut asset_service = asset_service_serving(make_asset("AI", false, false));
    asset_service
        .expect_record_reported_splits()
        .times(1)
        .returning(|_, _, _| Err(crate::context::asset::AssetError::DatabaseError));
    asset_service.expect_record_missing_daily_closes().times(0);

    let error = make_use_case(
        account_holding(vec![make_transaction(ASSET, "2024-02-01")], 1_000_000),
        asset_service,
        price_provider,
    )
    .backfill(ACCOUNT, ASSET)
    .await
    .unwrap_err();

    assert!(matches!(
        error,
        PriceHistoryBackfillError::Asset(crate::context::asset::AssetError::DatabaseError)
    ));
}
