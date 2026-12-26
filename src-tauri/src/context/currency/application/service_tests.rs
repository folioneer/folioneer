use super::*;
use crate::context::currency::domain::{MockCurrencyPairRepository, MockCurrencyRateRepository};

fn make_service(
    pair_repo: MockCurrencyPairRepository,
    rate_repo: MockCurrencyRateRepository,
) -> CurrencyService {
    CurrencyService::new(Box::new(pair_repo), Box::new(rate_repo))
}

fn make_rate(
    from: &str,
    to: &str,
    date: &str,
    micros: i64,
    source: CurrencyRateSource,
) -> CurrencyRate {
    CurrencyRate::from_storage(
        from.to_string(),
        to.to_string(),
        date.to_string(),
        micros,
        source,
    )
}

fn make_pair(from: &str, to: &str) -> CurrencyPair {
    CurrencyPair::from_storage(from.to_string(), to.to_string())
}

// -------------------------------------------------------------------------
// declare_currency_pair
// -------------------------------------------------------------------------

// FXR-054 — declare_currency_pair returns the pair on first declaration
#[tokio::test]
async fn declare_currency_pair_returns_pair_on_first_declaration() {
    let mut pair_repo = MockCurrencyPairRepository::new();
    pair_repo.expect_upsert_pair().returning(Ok);
    let rate_repo = MockCurrencyRateRepository::new();

    let svc = make_service(pair_repo, rate_repo);
    let result = svc
        .declare_currency_pair("USD".to_string(), "EUR".to_string())
        .await;

    let pair = result.expect("declare_currency_pair should succeed");
    assert_eq!(pair.from_currency, "USD");
    assert_eq!(pair.to_currency, "EUR");
}

// FXR-054 — declare_currency_pair is idempotent: calling again returns the existing pair
#[tokio::test]
async fn declare_currency_pair_is_idempotent() {
    let mut pair_repo = MockCurrencyPairRepository::new();
    // Simulates the upsert returning the existing pair on a second call.
    pair_repo
        .expect_upsert_pair()
        .times(2)
        .returning(|_| Ok(make_pair("USD", "EUR")));
    let rate_repo = MockCurrencyRateRepository::new();
    let svc = make_service(pair_repo, rate_repo);

    svc.declare_currency_pair("USD".to_string(), "EUR".to_string())
        .await
        .unwrap();
    let result = svc
        .declare_currency_pair("USD".to_string(), "EUR".to_string())
        .await;

    let pair = result.expect("second declare should also succeed");
    assert_eq!(pair.from_currency, "USD");
    assert_eq!(pair.to_currency, "EUR");
}

// FXR-023 — declare_currency_pair rejects an invalid currency code
#[tokio::test]
async fn declare_currency_pair_rejects_invalid_currency() {
    let pair_repo = MockCurrencyPairRepository::new();
    let rate_repo = MockCurrencyRateRepository::new();
    let svc = make_service(pair_repo, rate_repo);

    let err = svc
        .declare_currency_pair("XX".to_string(), "EUR".to_string())
        .await
        .unwrap_err();

    assert!(
        matches!(&err, CurrencyError::InvalidCurrency { currency } if currency == "XX"),
        "got: {err:?}"
    );
}

// FXR-011 — declare_currency_pair rejects an identity pair
#[tokio::test]
async fn declare_currency_pair_rejects_identity_pair() {
    let pair_repo = MockCurrencyPairRepository::new();
    let rate_repo = MockCurrencyRateRepository::new();
    let svc = make_service(pair_repo, rate_repo);

    let err = svc
        .declare_currency_pair("EUR".to_string(), "EUR".to_string())
        .await
        .unwrap_err();

    assert!(matches!(err, CurrencyError::IdentityPair), "got: {err:?}");
}

// DatabaseError — declare_currency_pair maps repo failure to DatabaseError
#[tokio::test]
async fn declare_currency_pair_maps_repo_failure_to_database_error() {
    let mut pair_repo = MockCurrencyPairRepository::new();
    pair_repo
        .expect_upsert_pair()
        .returning(|_| Err(anyhow::anyhow!("db exploded")));
    let rate_repo = MockCurrencyRateRepository::new();
    let svc = make_service(pair_repo, rate_repo);

    let err = svc
        .declare_currency_pair("USD".to_string(), "EUR".to_string())
        .await
        .unwrap_err();

    assert!(matches!(err, CurrencyError::DatabaseError), "got: {err:?}");
}

// -------------------------------------------------------------------------
// record_currency_rate
// -------------------------------------------------------------------------

// FXR-025/101 — record_currency_rate upserts with source=Manual
#[tokio::test]
async fn record_currency_rate_upserts_with_source_manual() {
    let mut pair_repo = MockCurrencyPairRepository::new();
    pair_repo.expect_upsert_pair().returning(Ok);
    let mut rate_repo = MockCurrencyRateRepository::new();
    rate_repo.expect_upsert_rate().returning(Ok);

    let svc = make_service(pair_repo, rate_repo);
    let result = svc
        .record_currency_rate(
            "USD".to_string(),
            "EUR".to_string(),
            "2026-01-01".to_string(),
            920_000,
        )
        .await;

    let rate = result.expect("record_currency_rate should succeed");
    assert_eq!(rate.source, CurrencyRateSource::Manual);
    assert_eq!(rate.rate, 920_000);
}

// FXR-013 — record_currency_rate ensures the pair exists before writing the rate.
// The mock's expect_upsert_pair() with times(1) assertion confirms the pair-ensure call occurs.
#[tokio::test]
async fn record_currency_rate_ensures_pair_exists_before_writing_rate() {
    let mut pair_repo = MockCurrencyPairRepository::new();
    pair_repo.expect_upsert_pair().times(1).returning(Ok);
    let mut rate_repo = MockCurrencyRateRepository::new();
    rate_repo.expect_upsert_rate().returning(Ok);

    let svc = make_service(pair_repo, rate_repo);
    svc.record_currency_rate(
        "USD".to_string(),
        "EUR".to_string(),
        "2026-01-01".to_string(),
        920_000,
    )
    .await
    .unwrap();
    // mockall validates the times(1) expectation on drop — test fails if
    // upsert_pair was not called exactly once.
}

// FXR-025 — record_currency_rate publishes CurrencyRateUpdated on success
#[tokio::test]
async fn record_currency_rate_publishes_currency_rate_updated_event() {
    let mut pair_repo = MockCurrencyPairRepository::new();
    pair_repo.expect_upsert_pair().returning(Ok);
    let mut rate_repo = MockCurrencyRateRepository::new();
    rate_repo.expect_upsert_rate().returning(Ok);

    let bus = Arc::new(SideEffectEventBus::new());
    let mut rx = bus.subscribe();
    let svc = make_service(pair_repo, rate_repo).with_event_bus(Arc::clone(&bus));

    svc.record_currency_rate(
        "USD".to_string(),
        "EUR".to_string(),
        "2026-01-01".to_string(),
        920_000,
    )
    .await
    .unwrap();

    let event = rx.drain().pop().expect("an event");
    assert_eq!(event, Event::CurrencyRateUpdated);
}

// FXR-021 — record_currency_rate rejects a non-positive rate
#[tokio::test]
async fn record_currency_rate_rejects_non_positive_rate() {
    let pair_repo = MockCurrencyPairRepository::new();
    let rate_repo = MockCurrencyRateRepository::new();
    let svc = make_service(pair_repo, rate_repo);

    let err = svc
        .record_currency_rate(
            "USD".to_string(),
            "EUR".to_string(),
            "2026-01-01".to_string(),
            0,
        )
        .await
        .unwrap_err();

    assert!(matches!(err, CurrencyError::NotPositive), "got: {err:?}");
}

// FXR-022 — record_currency_rate rejects a future date
#[tokio::test]
async fn record_currency_rate_rejects_future_date() {
    let pair_repo = MockCurrencyPairRepository::new();
    let rate_repo = MockCurrencyRateRepository::new();
    let svc = make_service(pair_repo, rate_repo);

    let err = svc
        .record_currency_rate(
            "USD".to_string(),
            "EUR".to_string(),
            "2099-12-31".to_string(),
            920_000,
        )
        .await
        .unwrap_err();

    assert!(matches!(err, CurrencyError::DateInFuture), "got: {err:?}");
}

// FXR-022 — record_currency_rate rejects a malformed date
#[tokio::test]
async fn record_currency_rate_rejects_malformed_date() {
    let pair_repo = MockCurrencyPairRepository::new();
    let rate_repo = MockCurrencyRateRepository::new();
    let svc = make_service(pair_repo, rate_repo);

    let err = svc
        .record_currency_rate(
            "USD".to_string(),
            "EUR".to_string(),
            "not-a-date".to_string(),
            920_000,
        )
        .await
        .unwrap_err();

    assert!(
        matches!(&err, CurrencyError::InvalidDateFormat { date } if date == "not-a-date"),
        "got: {err:?}"
    );
}

// -------------------------------------------------------------------------
// update_currency_rate
// -------------------------------------------------------------------------

// FXR-052 — update_currency_rate same-date: in-place overwrite succeeds
#[tokio::test]
async fn update_currency_rate_same_date_succeeds() {
    let pair_repo = MockCurrencyPairRepository::new();
    let mut rate_repo = MockCurrencyRateRepository::new();
    rate_repo.expect_get_by_key().returning(|_, _, _| {
        Ok(Some(make_rate(
            "USD",
            "EUR",
            "2026-01-01",
            920_000,
            CurrencyRateSource::Manual,
        )))
    });
    // delete_rate must NOT be called when the date is unchanged
    rate_repo.expect_upsert_rate().returning(Ok);

    let svc = make_service(pair_repo, rate_repo);
    let result = svc
        .update_currency_rate(
            "USD".to_string(),
            "EUR".to_string(),
            "2026-01-01".to_string(),
            "2026-01-01".to_string(),
            950_000,
        )
        .await;

    assert!(
        result.is_ok(),
        "same-date update should succeed: {result:?}"
    );
}

// FXR-052 — update_currency_rate changed-date: original record deleted, new one upserted
#[tokio::test]
async fn update_currency_rate_changed_date_deletes_original_and_upserts_new() {
    let pair_repo = MockCurrencyPairRepository::new();
    let mut rate_repo = MockCurrencyRateRepository::new();
    rate_repo.expect_get_by_key().returning(|_, _, _| {
        Ok(Some(make_rate(
            "USD",
            "EUR",
            "2026-01-01",
            920_000,
            CurrencyRateSource::Manual,
        )))
    });
    rate_repo
        .expect_delete_rate()
        .times(1)
        .returning(|_, _, _| Ok(()));
    rate_repo.expect_upsert_rate().times(1).returning(Ok);

    let svc = make_service(pair_repo, rate_repo);
    let result = svc
        .update_currency_rate(
            "USD".to_string(),
            "EUR".to_string(),
            "2026-01-01".to_string(),
            "2026-01-02".to_string(),
            950_000,
        )
        .await;

    assert!(
        result.is_ok(),
        "changed-date update should succeed: {result:?}"
    );
}

// FXR-052 — update_currency_rate returns RateNotFound when the original does not exist
#[tokio::test]
async fn update_currency_rate_returns_rate_not_found_for_missing_original() {
    let pair_repo = MockCurrencyPairRepository::new();
    let mut rate_repo = MockCurrencyRateRepository::new();
    rate_repo.expect_get_by_key().returning(|_, _, _| Ok(None));

    let svc = make_service(pair_repo, rate_repo);
    let err = svc
        .update_currency_rate(
            "USD".to_string(),
            "EUR".to_string(),
            "2026-01-01".to_string(),
            "2026-01-02".to_string(),
            950_000,
        )
        .await
        .unwrap_err();

    assert!(
        matches!(
            &err,
            CurrencyError::RateNotFound { from_currency, to_currency, date }
                if from_currency == "USD" && to_currency == "EUR" && date == "2026-01-01"
        ),
        "got: {err:?}"
    );
}

// FXR-101 — update_currency_rate sets source=Manual regardless of original source
#[tokio::test]
async fn update_currency_rate_sets_source_to_manual() {
    let pair_repo = MockCurrencyPairRepository::new();
    let mut rate_repo = MockCurrencyRateRepository::new();
    rate_repo.expect_get_by_key().returning(|_, _, _| {
        Ok(Some(make_rate(
            "USD",
            "EUR",
            "2026-01-01",
            920_000,
            CurrencyRateSource::Frankfurter,
        )))
    });
    rate_repo.expect_upsert_rate().returning(|r| {
        // The upserted rate must carry source=Manual even though the original was Frankfurter.
        assert_eq!(r.source, CurrencyRateSource::Manual);
        Ok(r)
    });

    let svc = make_service(pair_repo, rate_repo);
    svc.update_currency_rate(
        "USD".to_string(),
        "EUR".to_string(),
        "2026-01-01".to_string(),
        "2026-01-01".to_string(),
        950_000,
    )
    .await
    .unwrap();
}

// FXR-052 — update_currency_rate publishes CurrencyRateUpdated on success
#[tokio::test]
async fn update_currency_rate_publishes_currency_rate_updated_event() {
    let pair_repo = MockCurrencyPairRepository::new();
    let mut rate_repo = MockCurrencyRateRepository::new();
    rate_repo.expect_get_by_key().returning(|_, _, _| {
        Ok(Some(make_rate(
            "USD",
            "EUR",
            "2026-01-01",
            920_000,
            CurrencyRateSource::Manual,
        )))
    });
    rate_repo.expect_upsert_rate().returning(Ok);

    let bus = Arc::new(SideEffectEventBus::new());
    let mut rx = bus.subscribe();
    let svc = make_service(pair_repo, rate_repo).with_event_bus(Arc::clone(&bus));

    svc.update_currency_rate(
        "USD".to_string(),
        "EUR".to_string(),
        "2026-01-01".to_string(),
        "2026-01-01".to_string(),
        950_000,
    )
    .await
    .unwrap();

    let event = rx.drain().pop().expect("an event");
    assert_eq!(event, Event::CurrencyRateUpdated);
}

// -------------------------------------------------------------------------
// delete_currency_rate
// -------------------------------------------------------------------------

// FXR-053 — delete_currency_rate succeeds when the rate exists
#[tokio::test]
async fn delete_currency_rate_succeeds_when_rate_exists() {
    let pair_repo = MockCurrencyPairRepository::new();
    let mut rate_repo = MockCurrencyRateRepository::new();
    rate_repo.expect_get_by_key().returning(|_, _, _| {
        Ok(Some(make_rate(
            "USD",
            "EUR",
            "2026-01-01",
            920_000,
            CurrencyRateSource::Manual,
        )))
    });
    rate_repo.expect_delete_rate().returning(|_, _, _| Ok(()));

    let svc = make_service(pair_repo, rate_repo);
    let result = svc
        .delete_currency_rate(
            "USD".to_string(),
            "EUR".to_string(),
            "2026-01-01".to_string(),
        )
        .await;

    assert!(result.is_ok(), "delete should succeed: {result:?}");
}

// FXR-053 — delete_currency_rate returns RateNotFound when absent
#[tokio::test]
async fn delete_currency_rate_returns_rate_not_found_when_absent() {
    let pair_repo = MockCurrencyPairRepository::new();
    let mut rate_repo = MockCurrencyRateRepository::new();
    rate_repo.expect_get_by_key().returning(|_, _, _| Ok(None));

    let svc = make_service(pair_repo, rate_repo);
    let err = svc
        .delete_currency_rate(
            "USD".to_string(),
            "EUR".to_string(),
            "2026-01-01".to_string(),
        )
        .await
        .unwrap_err();

    assert!(
        matches!(
            &err,
            CurrencyError::RateNotFound { from_currency, to_currency, date }
                if from_currency == "USD" && to_currency == "EUR" && date == "2026-01-01"
        ),
        "got: {err:?}"
    );
}

// FXR-053 — delete_currency_rate publishes CurrencyRateUpdated on success
#[tokio::test]
async fn delete_currency_rate_publishes_currency_rate_updated_event() {
    let pair_repo = MockCurrencyPairRepository::new();
    let mut rate_repo = MockCurrencyRateRepository::new();
    rate_repo.expect_get_by_key().returning(|_, _, _| {
        Ok(Some(make_rate(
            "USD",
            "EUR",
            "2026-01-01",
            920_000,
            CurrencyRateSource::Manual,
        )))
    });
    rate_repo.expect_delete_rate().returning(|_, _, _| Ok(()));

    let bus = Arc::new(SideEffectEventBus::new());
    let mut rx = bus.subscribe();
    let svc = make_service(pair_repo, rate_repo).with_event_bus(Arc::clone(&bus));

    svc.delete_currency_rate(
        "USD".to_string(),
        "EUR".to_string(),
        "2026-01-01".to_string(),
    )
    .await
    .unwrap();

    let event = rx.drain().pop().expect("an event");
    assert_eq!(event, Event::CurrencyRateUpdated);
}

// -------------------------------------------------------------------------
// list_currency_rates
// -------------------------------------------------------------------------

// FXR-050 — list_currency_rates returns rates ordered by date descending
#[tokio::test]
async fn list_currency_rates_returns_rates_ordered_by_date_descending() {
    let pair_repo = MockCurrencyPairRepository::new();
    let mut rate_repo = MockCurrencyRateRepository::new();
    rate_repo.expect_list_rates_for_pair().returning(|_, _| {
        Ok(vec![
            make_rate(
                "USD",
                "EUR",
                "2026-01-03",
                930_000,
                CurrencyRateSource::Manual,
            ),
            make_rate(
                "USD",
                "EUR",
                "2026-01-02",
                920_000,
                CurrencyRateSource::Manual,
            ),
            make_rate(
                "USD",
                "EUR",
                "2026-01-01",
                910_000,
                CurrencyRateSource::Manual,
            ),
        ])
    });

    let svc = make_service(pair_repo, rate_repo);
    let rates = svc
        .list_currency_rates("USD".to_string(), "EUR".to_string())
        .await
        .unwrap();

    assert_eq!(rates.len(), 3);
    assert_eq!(rates[0].date, "2026-01-03");
    assert_eq!(rates[1].date, "2026-01-02");
    assert_eq!(rates[2].date, "2026-01-01");
}

// FXR-050 — list_currency_rates returns empty list for an unknown pair (never RateNotFound)
#[tokio::test]
async fn list_currency_rates_returns_empty_list_for_unknown_pair() {
    let pair_repo = MockCurrencyPairRepository::new();
    let mut rate_repo = MockCurrencyRateRepository::new();
    rate_repo
        .expect_list_rates_for_pair()
        .returning(|_, _| Ok(vec![]));

    let svc = make_service(pair_repo, rate_repo);
    let result = svc
        .list_currency_rates("USD".to_string(), "EUR".to_string())
        .await;

    let rates = result.expect("should return Ok(empty vec) for unknown pair");
    assert!(rates.is_empty());
}

// -------------------------------------------------------------------------
// list_currency_pairs
// -------------------------------------------------------------------------

// FXR-051 — list_currency_pairs delegates to list_pairs_with_latest_rate
#[tokio::test]
async fn list_currency_pairs_returns_all_pairs_with_latest_rate() {
    let mut pair_repo = MockCurrencyPairRepository::new();
    pair_repo
        .expect_list_pairs_with_latest_rate()
        .returning(|| {
            Ok(vec![
                CurrencyPairSummary {
                    from_currency: "USD".to_string(),
                    to_currency: "EUR".to_string(),
                    latest_rate: Some(920_000),
                    latest_rate_date: Some("2026-01-01".to_string()),
                    latest_rate_source: Some(CurrencyRateSource::Manual),
                },
                CurrencyPairSummary {
                    from_currency: "GBP".to_string(),
                    to_currency: "EUR".to_string(),
                    latest_rate: None,
                    latest_rate_date: None,
                    latest_rate_source: None,
                },
            ])
        });
    let rate_repo = MockCurrencyRateRepository::new();

    let svc = make_service(pair_repo, rate_repo);
    let summaries = svc.list_currency_pairs().await.unwrap();

    assert_eq!(summaries.len(), 2);
    assert_eq!(summaries[0].from_currency, "USD");
    assert_eq!(summaries[0].latest_rate, Some(920_000));
    assert!(summaries[1].latest_rate.is_none());
}

// -------------------------------------------------------------------------
// Infrastructure-failure translation (every map_err → DatabaseError branch)
// -------------------------------------------------------------------------

fn db_err() -> anyhow::Error {
    anyhow::anyhow!("db exploded")
}

// record_currency_rate: pair upsert failure → DatabaseError
#[tokio::test]
async fn record_currency_rate_maps_pair_upsert_failure_to_database_error() {
    let mut pair_repo = MockCurrencyPairRepository::new();
    pair_repo.expect_upsert_pair().returning(|_| Err(db_err()));
    let rate_repo = MockCurrencyRateRepository::new();

    let err = make_service(pair_repo, rate_repo)
        .record_currency_rate("USD".into(), "EUR".into(), "2026-01-01".into(), 920_000)
        .await
        .unwrap_err();
    assert!(matches!(err, CurrencyError::DatabaseError), "got: {err:?}");
}

// record_currency_rate: rate upsert failure → DatabaseError
#[tokio::test]
async fn record_currency_rate_maps_rate_upsert_failure_to_database_error() {
    let mut pair_repo = MockCurrencyPairRepository::new();
    pair_repo.expect_upsert_pair().returning(Ok);
    let mut rate_repo = MockCurrencyRateRepository::new();
    rate_repo.expect_upsert_rate().returning(|_| Err(db_err()));

    let err = make_service(pair_repo, rate_repo)
        .record_currency_rate("USD".into(), "EUR".into(), "2026-01-01".into(), 920_000)
        .await
        .unwrap_err();
    assert!(matches!(err, CurrencyError::DatabaseError), "got: {err:?}");
}

// update_currency_rate: get_by_key failure → DatabaseError
#[tokio::test]
async fn update_currency_rate_maps_get_by_key_failure_to_database_error() {
    let pair_repo = MockCurrencyPairRepository::new();
    let mut rate_repo = MockCurrencyRateRepository::new();
    rate_repo
        .expect_get_by_key()
        .returning(|_, _, _| Err(db_err()));

    let err = make_service(pair_repo, rate_repo)
        .update_currency_rate(
            "USD".into(),
            "EUR".into(),
            "2026-01-01".into(),
            "2026-01-01".into(),
            950_000,
        )
        .await
        .unwrap_err();
    assert!(matches!(err, CurrencyError::DatabaseError), "got: {err:?}");
}

// update_currency_rate: upsert failure → DatabaseError (same-date path)
#[tokio::test]
async fn update_currency_rate_maps_upsert_failure_to_database_error() {
    let pair_repo = MockCurrencyPairRepository::new();
    let mut rate_repo = MockCurrencyRateRepository::new();
    rate_repo.expect_get_by_key().returning(|_, _, _| {
        Ok(Some(make_rate(
            "USD",
            "EUR",
            "2026-01-01",
            920_000,
            CurrencyRateSource::Manual,
        )))
    });
    rate_repo.expect_upsert_rate().returning(|_| Err(db_err()));

    let err = make_service(pair_repo, rate_repo)
        .update_currency_rate(
            "USD".into(),
            "EUR".into(),
            "2026-01-01".into(),
            "2026-01-01".into(),
            950_000,
        )
        .await
        .unwrap_err();
    assert!(matches!(err, CurrencyError::DatabaseError), "got: {err:?}");
}

// update_currency_rate: delete failure (changed-date path) → DatabaseError
#[tokio::test]
async fn update_currency_rate_maps_delete_failure_to_database_error() {
    let pair_repo = MockCurrencyPairRepository::new();
    let mut rate_repo = MockCurrencyRateRepository::new();
    rate_repo.expect_get_by_key().returning(|_, _, _| {
        Ok(Some(make_rate(
            "USD",
            "EUR",
            "2026-01-01",
            920_000,
            CurrencyRateSource::Manual,
        )))
    });
    rate_repo
        .expect_delete_rate()
        .returning(|_, _, _| Err(db_err()));

    let err = make_service(pair_repo, rate_repo)
        .update_currency_rate(
            "USD".into(),
            "EUR".into(),
            "2026-01-01".into(),
            "2026-01-02".into(),
            950_000,
        )
        .await
        .unwrap_err();
    assert!(matches!(err, CurrencyError::DatabaseError), "got: {err:?}");
}

// delete_currency_rate: get_by_key failure → DatabaseError
#[tokio::test]
async fn delete_currency_rate_maps_get_by_key_failure_to_database_error() {
    let pair_repo = MockCurrencyPairRepository::new();
    let mut rate_repo = MockCurrencyRateRepository::new();
    rate_repo
        .expect_get_by_key()
        .returning(|_, _, _| Err(db_err()));

    let err = make_service(pair_repo, rate_repo)
        .delete_currency_rate("USD".into(), "EUR".into(), "2026-01-01".into())
        .await
        .unwrap_err();
    assert!(matches!(err, CurrencyError::DatabaseError), "got: {err:?}");
}

// delete_currency_rate: delete failure → DatabaseError
#[tokio::test]
async fn delete_currency_rate_maps_delete_failure_to_database_error() {
    let pair_repo = MockCurrencyPairRepository::new();
    let mut rate_repo = MockCurrencyRateRepository::new();
    rate_repo.expect_get_by_key().returning(|_, _, _| {
        Ok(Some(make_rate(
            "USD",
            "EUR",
            "2026-01-01",
            920_000,
            CurrencyRateSource::Manual,
        )))
    });
    rate_repo
        .expect_delete_rate()
        .returning(|_, _, _| Err(db_err()));

    let err = make_service(pair_repo, rate_repo)
        .delete_currency_rate("USD".into(), "EUR".into(), "2026-01-01".into())
        .await
        .unwrap_err();
    assert!(matches!(err, CurrencyError::DatabaseError), "got: {err:?}");
}

// list_currency_pairs: repo failure → DatabaseError
#[tokio::test]
async fn list_currency_pairs_maps_repo_failure_to_database_error() {
    let mut pair_repo = MockCurrencyPairRepository::new();
    pair_repo
        .expect_list_pairs_with_latest_rate()
        .returning(|| Err(db_err()));
    let rate_repo = MockCurrencyRateRepository::new();

    let err = make_service(pair_repo, rate_repo)
        .list_currency_pairs()
        .await
        .unwrap_err();
    assert!(matches!(err, CurrencyError::DatabaseError), "got: {err:?}");
}

// list_currency_rates: repo failure → DatabaseError
#[tokio::test]
async fn list_currency_rates_maps_repo_failure_to_database_error() {
    let pair_repo = MockCurrencyPairRepository::new();
    let mut rate_repo = MockCurrencyRateRepository::new();
    rate_repo
        .expect_list_rates_for_pair()
        .returning(|_, _| Err(db_err()));

    let err = make_service(pair_repo, rate_repo)
        .list_currency_rates("USD".into(), "EUR".into())
        .await
        .unwrap_err();
    assert!(matches!(err, CurrencyError::DatabaseError), "got: {err:?}");
}

// -------------------------------------------------------------------------
// resolve_rate_micros — FXR-011 / FXR-034 / FXR-035
// -------------------------------------------------------------------------

// FXR-011 — identity pair (from == to) returns Ok(Some(1_000_000)) without
// consulting the repository (0 calls to latest_rate_on_or_before)
#[tokio::test]
async fn resolve_rate_micros_identity_pair_returns_one_without_repo_call() {
    let pair_repo = MockCurrencyPairRepository::new();
    let mut rate_repo = MockCurrencyRateRepository::new();
    // The mock will fail the test if latest_rate_on_or_before is called at all.
    rate_repo
        .expect_latest_rate_on_or_before()
        .times(0)
        .returning(|_, _, _| Ok(None));

    let svc = make_service(pair_repo, rate_repo);
    let result = svc.resolve_rate_micros("EUR", "EUR", "2026-06-01").await;

    assert_eq!(
        result.expect("identity resolve should succeed"),
        Some(1_000_000)
    );
}

// FXR-035 — rate found: returns Ok(Some(rate.rate))
#[tokio::test]
async fn resolve_rate_micros_returns_rate_when_found() {
    let pair_repo = MockCurrencyPairRepository::new();
    let mut rate_repo = MockCurrencyRateRepository::new();
    rate_repo
        .expect_latest_rate_on_or_before()
        .returning(|_, _, _| {
            Ok(Some(make_rate(
                "USD",
                "EUR",
                "2026-05-30",
                1_080_000,
                CurrencyRateSource::Manual,
            )))
        });

    let svc = make_service(pair_repo, rate_repo);
    let result = svc.resolve_rate_micros("USD", "EUR", "2026-06-01").await;

    assert_eq!(result.expect("resolve should succeed"), Some(1_080_000));
}

// FXR-034 — repo returns Ok(None): resolve_rate_micros returns Ok(None)
#[tokio::test]
async fn resolve_rate_micros_returns_none_when_no_rate_found() {
    let pair_repo = MockCurrencyPairRepository::new();
    let mut rate_repo = MockCurrencyRateRepository::new();
    rate_repo
        .expect_latest_rate_on_or_before()
        .returning(|_, _, _| Ok(None));

    let svc = make_service(pair_repo, rate_repo);
    let result = svc.resolve_rate_micros("USD", "EUR", "2026-06-01").await;

    assert_eq!(result.expect("resolve should succeed"), None);
}

// repo returns Err → mapped to Err(CurrencyError::DatabaseError)
#[tokio::test]
async fn resolve_rate_micros_maps_repo_failure_to_database_error() {
    let pair_repo = MockCurrencyPairRepository::new();
    let mut rate_repo = MockCurrencyRateRepository::new();
    rate_repo
        .expect_latest_rate_on_or_before()
        .returning(|_, _, _| Err(db_err()));

    let svc = make_service(pair_repo, rate_repo);
    let err = svc
        .resolve_rate_micros("USD", "EUR", "2026-06-01")
        .await
        .unwrap_err();

    assert!(matches!(err, CurrencyError::DatabaseError), "got: {err:?}");
}

// -------------------------------------------------------------------------
// resolve_rate — FXR-035 / FXR-090 (carries the rate observation date)
// -------------------------------------------------------------------------

// FXR-090 — a found rate carries its micros AND its observation date.
#[tokio::test]
async fn resolve_rate_returns_rate_and_date_when_found() {
    let pair_repo = MockCurrencyPairRepository::new();
    let mut rate_repo = MockCurrencyRateRepository::new();
    rate_repo
        .expect_latest_rate_on_or_before()
        .returning(|_, _, _| {
            Ok(Some(make_rate(
                "USD",
                "EUR",
                "2026-05-30",
                1_080_000,
                CurrencyRateSource::Manual,
            )))
        });

    let svc = make_service(pair_repo, rate_repo);
    let resolved = svc
        .resolve_rate("USD", "EUR", "2026-06-01")
        .await
        .expect("resolve should succeed")
        .expect("a rate should be found");

    assert_eq!(resolved.rate_micros, 1_080_000);
    assert_eq!(resolved.rate_date.as_deref(), Some("2026-05-30"));
}

// FXR-090 — an identity pair resolves to 1.0 with no observation date and
// without touching the repository.
#[tokio::test]
async fn resolve_rate_identity_pair_returns_one_with_none_date() {
    let pair_repo = MockCurrencyPairRepository::new();
    let mut rate_repo = MockCurrencyRateRepository::new();
    rate_repo
        .expect_latest_rate_on_or_before()
        .times(0)
        .returning(|_, _, _| Ok(None));

    let svc = make_service(pair_repo, rate_repo);
    let resolved = svc
        .resolve_rate("EUR", "EUR", "2026-06-01")
        .await
        .expect("identity resolve should succeed")
        .expect("identity resolves to a rate");

    assert_eq!(resolved.rate_micros, 1_000_000);
    assert_eq!(resolved.rate_date, None);
}

// FXR-034 — no usable rate: resolve_rate returns Ok(None).
#[tokio::test]
async fn resolve_rate_returns_none_when_no_rate_found() {
    let pair_repo = MockCurrencyPairRepository::new();
    let mut rate_repo = MockCurrencyRateRepository::new();
    rate_repo
        .expect_latest_rate_on_or_before()
        .returning(|_, _, _| Ok(None));

    let svc = make_service(pair_repo, rate_repo);
    let resolved = svc
        .resolve_rate("USD", "EUR", "2026-06-01")
        .await
        .expect("resolve should succeed");

    assert!(resolved.is_none());
}

// repo failure → Err(CurrencyError::DatabaseError).
#[tokio::test]
async fn resolve_rate_maps_repo_failure_to_database_error() {
    let pair_repo = MockCurrencyPairRepository::new();
    let mut rate_repo = MockCurrencyRateRepository::new();
    rate_repo
        .expect_latest_rate_on_or_before()
        .returning(|_, _, _| Err(db_err()));

    let svc = make_service(pair_repo, rate_repo);
    let err = svc
        .resolve_rate("USD", "EUR", "2026-06-01")
        .await
        .unwrap_err();

    assert!(matches!(err, CurrencyError::DatabaseError), "got: {err:?}");
}

// -------------------------------------------------------------------------
// refresh_all_rates — FXR-071/072/073/074/102
// -------------------------------------------------------------------------

fn make_service_with_provider(
    pair_repo: MockCurrencyPairRepository,
    rate_repo: MockCurrencyRateRepository,
    provider: Arc<dyn crate::context::currency::domain::rate_provider::RateProvider>,
) -> CurrencyService {
    CurrencyService::new(Box::new(pair_repo), Box::new(rate_repo)).with_rate_provider(provider)
}

// FXR-072 — empty persisted-pair set (scope_pairs empty, list returns empty) →
// provider's fetch_eur_snapshot expected 0 times; Ok returned
#[tokio::test]
async fn refresh_all_rates_empty_pair_set_does_not_call_provider() {
    use crate::context::currency::domain::rate_provider::MockRateProvider;

    let mut pair_repo = MockCurrencyPairRepository::new();
    pair_repo
        .expect_list_pairs_with_latest_rate()
        .times(1)
        .returning(|| Ok(vec![]));
    let rate_repo = MockCurrencyRateRepository::new();

    let mut mock_provider = MockRateProvider::new();
    mock_provider.expect_fetch_eur_snapshot().times(0);

    let svc = make_service_with_provider(
        pair_repo,
        rate_repo,
        Arc::new(mock_provider)
            as Arc<dyn crate::context::currency::domain::rate_provider::RateProvider>,
    );

    let result = svc.refresh_all_rates(vec![]).await;
    assert!(result.is_ok(), "empty scope must return Ok: {result:?}");
}

// FXR-071/074/102 — happy path: scope_pairs=[USD→EUR], list returns [USD→EUR];
// provider returns snapshot {USD:1_164_600, date:"2026-06-01", source:Frankfurter};
// upsert_rate called once with CurrencyRate(USD,EUR,"2026-06-01",858_663,Frankfurter);
// CurrencyRateUpdated published.
#[tokio::test]
async fn refresh_all_rates_happy_path_upserts_rate_and_publishes_event() {
    use crate::context::currency::domain::rate_provider::{EurSnapshot, MockRateProvider};
    use std::collections::HashMap;

    let mut pair_repo = MockCurrencyPairRepository::new();
    pair_repo.expect_upsert_pair().returning(Ok);
    pair_repo
        .expect_list_pairs_with_latest_rate()
        .times(1)
        .returning(|| {
            Ok(vec![CurrencyPairSummary {
                from_currency: "USD".to_string(),
                to_currency: "EUR".to_string(),
                latest_rate: None,
                latest_rate_date: None,
                latest_rate_source: None,
            }])
        });
    let mut rate_repo = MockCurrencyRateRepository::new();
    rate_repo
        .expect_upsert_rate()
        .times(1)
        .withf(|r: &CurrencyRate| {
            r.from_currency == "USD"
                && r.to_currency == "EUR"
                && r.date == "2026-06-01"
                && r.rate == 858_663
                && r.source == CurrencyRateSource::Frankfurter
        })
        .returning(Ok);

    let mut mock_provider = MockRateProvider::new();
    mock_provider
        .expect_fetch_eur_snapshot()
        .times(1)
        .returning(|| {
            Ok(EurSnapshot {
                date: "2026-06-01".to_string(),
                rates: HashMap::from([("USD".to_string(), 1_164_600i64)]),
                source: CurrencyRateSource::Frankfurter,
            })
        });

    let bus = Arc::new(SideEffectEventBus::new());
    let mut rx = bus.subscribe();

    let svc = CurrencyService::new(Box::new(pair_repo), Box::new(rate_repo))
        .with_event_bus(Arc::clone(&bus))
        .with_rate_provider(Arc::new(mock_provider)
            as Arc<dyn crate::context::currency::domain::rate_provider::RateProvider>);

    let result = svc.refresh_all_rates(vec![make_pair("USD", "EUR")]).await;
    assert!(result.is_ok(), "happy path must return Ok: {result:?}");

    assert_eq!(
        rx.drain(),
        vec![Event::CurrencyRateUpdated],
        "expected CurrencyRateUpdated event on the bus"
    );
}

// FXR-073/083 — missing-leg skip: pair JPY→KRW but snapshot lacks KRW →
// upsert_rate NOT called for that pair; no error returned
#[tokio::test]
async fn refresh_all_rates_missing_leg_skips_pair_without_error() {
    use crate::context::currency::domain::rate_provider::{EurSnapshot, MockRateProvider};
    use std::collections::HashMap;

    let mut pair_repo = MockCurrencyPairRepository::new();
    pair_repo.expect_upsert_pair().returning(Ok);
    pair_repo
        .expect_list_pairs_with_latest_rate()
        .times(1)
        .returning(|| {
            Ok(vec![CurrencyPairSummary {
                from_currency: "JPY".to_string(),
                to_currency: "KRW".to_string(),
                latest_rate: None,
                latest_rate_date: None,
                latest_rate_source: None,
            }])
        });
    let mut rate_repo = MockCurrencyRateRepository::new();
    // upsert_rate must NOT be called because KRW is absent from the snapshot
    rate_repo.expect_upsert_rate().times(0);

    let mut mock_provider = MockRateProvider::new();
    mock_provider
        .expect_fetch_eur_snapshot()
        .times(1)
        .returning(|| {
            Ok(EurSnapshot {
                date: "2026-06-01".to_string(),
                // KRW is absent; JPY is present but the KRW leg is missing
                rates: HashMap::from([("JPY".to_string(), 185_740_000i64)]),
                source: CurrencyRateSource::Frankfurter,
            })
        });

    let svc = make_service_with_provider(
        pair_repo,
        rate_repo,
        Arc::new(mock_provider)
            as Arc<dyn crate::context::currency::domain::rate_provider::RateProvider>,
    );

    let result = svc.refresh_all_rates(vec![make_pair("JPY", "KRW")]).await;
    assert!(
        result.is_ok(),
        "missing-leg skip must not surface as error: {result:?}"
    );
}

// FXR-073 — a cross rate past the largest amount is not stored; the
// pair is skipped without an error.
#[tokio::test]
async fn refresh_all_rates_skips_a_rate_past_the_limit() {
    use crate::context::currency::domain::rate_provider::{EurSnapshot, MockRateProvider};
    use std::collections::HashMap;

    let mut pair_repo = MockCurrencyPairRepository::new();
    pair_repo.expect_upsert_pair().returning(Ok);
    pair_repo
        .expect_list_pairs_with_latest_rate()
        .returning(|| {
            Ok(vec![CurrencyPairSummary {
                from_currency: "JPY".to_string(),
                to_currency: "KRW".to_string(),
                latest_rate: None,
                latest_rate_date: None,
                latest_rate_source: None,
            }])
        });
    let mut rate_repo = MockCurrencyRateRepository::new();
    rate_repo.expect_upsert_rate().times(0);
    let mut mock_provider = MockRateProvider::new();
    mock_provider.expect_fetch_eur_snapshot().returning(|| {
        Ok(EurSnapshot {
            date: "2026-06-01".to_string(),
            // 1 JPY for 2 × 10¹² KRW: a cross rate of 2 × 10¹⁸ micro-units.
            rates: HashMap::from([
                ("JPY".to_string(), 1i64),
                ("KRW".to_string(), 2_000_000_000_000i64),
            ]),
            source: CurrencyRateSource::Frankfurter,
        })
    });
    let svc = make_service_with_provider(
        pair_repo,
        rate_repo,
        Arc::new(mock_provider)
            as Arc<dyn crate::context::currency::domain::rate_provider::RateProvider>,
    );

    let result = svc.refresh_all_rates(vec![make_pair("JPY", "KRW")]).await;
    assert!(result.is_ok(), "{result:?}");
}

// FXR-070 — provider failure: fetch_eur_snapshot returns Err →
// upsert_rate is never called; method returns Ok (total-failure degrade)
#[tokio::test]
async fn refresh_all_rates_provider_failure_returns_ok_without_upsert() {
    use crate::context::currency::domain::rate_provider::MockRateProvider;

    let mut pair_repo = MockCurrencyPairRepository::new();
    pair_repo.expect_upsert_pair().returning(Ok);
    pair_repo
        .expect_list_pairs_with_latest_rate()
        .times(1)
        .returning(|| {
            Ok(vec![CurrencyPairSummary {
                from_currency: "USD".to_string(),
                to_currency: "EUR".to_string(),
                latest_rate: None,
                latest_rate_date: None,
                latest_rate_source: None,
            }])
        });
    let mut rate_repo = MockCurrencyRateRepository::new();
    rate_repo.expect_upsert_rate().times(0);

    let mut mock_provider = MockRateProvider::new();
    mock_provider
        .expect_fetch_eur_snapshot()
        .times(1)
        .returning(|| Err(anyhow::anyhow!("provider unreachable")));

    let svc = make_service_with_provider(
        pair_repo,
        rate_repo,
        Arc::new(mock_provider)
            as Arc<dyn crate::context::currency::domain::rate_provider::RateProvider>,
    );

    let result = svc.refresh_all_rates(vec![make_pair("USD", "EUR")]).await;
    assert!(
        result.is_ok(),
        "provider failure must degrade gracefully (Ok): {result:?}"
    );
}

// FXR-071/013 — pair-ensure: scope_pairs=[CHF→EUR] → upsert_pair called for it
// before listing (the ensure step runs first per FXR-071)
#[tokio::test]
async fn refresh_all_rates_ensures_scope_pairs_before_listing() {
    use crate::context::currency::domain::rate_provider::MockRateProvider;

    let mut pair_repo = MockCurrencyPairRepository::new();
    pair_repo
        .expect_upsert_pair()
        .times(1)
        .withf(|p: &CurrencyPair| p.from_currency == "CHF" && p.to_currency == "EUR")
        .returning(Ok);
    pair_repo
        .expect_list_pairs_with_latest_rate()
        .times(1)
        .returning(|| Ok(vec![]));
    let rate_repo = MockCurrencyRateRepository::new();

    let mut mock_provider = MockRateProvider::new();
    mock_provider.expect_fetch_eur_snapshot().times(0);

    let svc = make_service_with_provider(
        pair_repo,
        rate_repo,
        Arc::new(mock_provider)
            as Arc<dyn crate::context::currency::domain::rate_provider::RateProvider>,
    );

    let result = svc.refresh_all_rates(vec![make_pair("CHF", "EUR")]).await;
    assert!(
        result.is_ok(),
        "pair-ensure path must return Ok: {result:?}"
    );
    // mockall validates the times(1) expectation on drop — test fails if
    // upsert_pair was not called exactly once with CHF→EUR.
}

// No provider configured (CRUD-only construction) → refresh is a no-op: pairs
// are listed but no fetch/upsert happens. Guards the `else` arm of the provider
// lookup so a misconfigured service degrades quietly rather than panicking.
#[tokio::test]
async fn refresh_all_rates_without_provider_is_noop() {
    let mut pair_repo = MockCurrencyPairRepository::new();
    pair_repo
        .expect_list_pairs_with_latest_rate()
        .times(1)
        .returning(|| {
            Ok(vec![CurrencyPairSummary {
                from_currency: "USD".to_string(),
                to_currency: "EUR".to_string(),
                latest_rate: None,
                latest_rate_date: None,
                latest_rate_source: None,
            }])
        });
    let mut rate_repo = MockCurrencyRateRepository::new();
    rate_repo.expect_upsert_rate().times(0);

    // Built WITHOUT with_rate_provider — no external tier attached.
    let svc = make_service(pair_repo, rate_repo);

    let result = svc.refresh_all_rates(vec![]).await;
    assert!(
        result.is_ok(),
        "no-provider refresh must be a quiet no-op: {result:?}"
    );
}

// FXR-073 — a per-pair upsert failure is logged and skipped; the task still
// returns Ok rather than aborting the remaining pairs.
#[tokio::test]
async fn refresh_all_rates_skips_pair_when_upsert_fails() {
    use crate::context::currency::domain::rate_provider::{EurSnapshot, MockRateProvider};
    use std::collections::HashMap;

    let mut pair_repo = MockCurrencyPairRepository::new();
    pair_repo.expect_upsert_pair().returning(Ok);
    pair_repo
        .expect_list_pairs_with_latest_rate()
        .times(1)
        .returning(|| {
            Ok(vec![CurrencyPairSummary {
                from_currency: "USD".to_string(),
                to_currency: "EUR".to_string(),
                latest_rate: None,
                latest_rate_date: None,
                latest_rate_source: None,
            }])
        });
    let mut rate_repo = MockCurrencyRateRepository::new();
    rate_repo
        .expect_upsert_rate()
        .times(1)
        .returning(|_| Err(db_err()));

    let mut mock_provider = MockRateProvider::new();
    mock_provider
        .expect_fetch_eur_snapshot()
        .times(1)
        .returning(|| {
            Ok(EurSnapshot {
                date: "2026-06-01".to_string(),
                rates: HashMap::from([("USD".to_string(), 1_164_600i64)]),
                source: CurrencyRateSource::Frankfurter,
            })
        });

    let svc = make_service_with_provider(
        pair_repo,
        rate_repo,
        Arc::new(mock_provider)
            as Arc<dyn crate::context::currency::domain::rate_provider::RateProvider>,
    );

    let result = svc.refresh_all_rates(vec![make_pair("USD", "EUR")]).await;
    assert!(
        result.is_ok(),
        "a per-pair upsert failure must be skipped, not surfaced: {result:?}"
    );
}

// -------------------------------------------------------------------------
// refresh_all_rates_range — SPF-035/036/037/038/039
// -------------------------------------------------------------------------

fn make_service_with_history_provider(
    pair_repo: MockCurrencyPairRepository,
    rate_repo: MockCurrencyRateRepository,
    history_provider: Arc<dyn RateHistoryProvider>,
) -> CurrencyService {
    CurrencyService::new(Box::new(pair_repo), Box::new(rate_repo))
        .with_rate_history_provider(history_provider)
}

// SPF-035/036 — a 2-day history for a persisted pair writes one dated rate
// per published day.
#[tokio::test]
async fn refresh_all_rates_range_writes_one_dated_rate_per_published_day() {
    use crate::context::currency::domain::rate_provider::MockRateHistoryProvider;

    let mut pair_repo = MockCurrencyPairRepository::new();
    pair_repo.expect_upsert_pair().returning(Ok);
    pair_repo
        .expect_list_pairs_with_latest_rate()
        .times(1)
        .returning(|| {
            Ok(vec![CurrencyPairSummary {
                from_currency: "USD".to_string(),
                to_currency: "EUR".to_string(),
                latest_rate: None,
                latest_rate_date: None,
                latest_rate_source: None,
            }])
        });
    let mut rate_repo = MockCurrencyRateRepository::new();
    rate_repo
        .expect_upsert_rate()
        .times(2)
        .withf(|r: &CurrencyRate| {
            r.from_currency == "USD"
                && r.to_currency == "EUR"
                && (r.date == "2026-06-29" || r.date == "2026-06-30")
        })
        .returning(Ok);

    let mut history_provider = MockRateHistoryProvider::new();
    history_provider
        .expect_fetch_eur_range()
        .times(1)
        .returning(|_, _| {
            Ok(vec![
                make_snapshot("2026-06-29", 1_140_000),
                make_snapshot("2026-06-30", 1_141_000),
            ])
        });

    let svc = make_service_with_history_provider(
        pair_repo,
        rate_repo,
        Arc::new(history_provider) as Arc<dyn RateHistoryProvider>,
    );

    let result = svc
        .refresh_all_rates_range(vec![make_pair("USD", "EUR")], "2026-06-29", "2026-06-30")
        .await;
    assert!(result.is_ok(), "happy path must return Ok: {result:?}");
}

// SPF-037 — a day absent from the provider's history writes nothing for
// that day; only the published days produce a row.
#[tokio::test]
async fn refresh_all_rates_range_writes_nothing_for_an_absent_day() {
    use crate::context::currency::domain::rate_provider::MockRateHistoryProvider;

    let mut pair_repo = MockCurrencyPairRepository::new();
    pair_repo.expect_upsert_pair().returning(Ok);
    pair_repo
        .expect_list_pairs_with_latest_rate()
        .times(1)
        .returning(|| {
            Ok(vec![CurrencyPairSummary {
                from_currency: "USD".to_string(),
                to_currency: "EUR".to_string(),
                latest_rate: None,
                latest_rate_date: None,
                latest_rate_source: None,
            }])
        });
    let mut rate_repo = MockCurrencyRateRepository::new();
    // Only ONE published day in the range → exactly one upsert.
    rate_repo.expect_upsert_rate().times(1).returning(Ok);

    let mut history_provider = MockRateHistoryProvider::new();
    history_provider
        .expect_fetch_eur_range()
        .times(1)
        .returning(|_, _| Ok(vec![make_snapshot("2026-06-29", 1_140_000)]));

    let svc = make_service_with_history_provider(
        pair_repo,
        rate_repo,
        Arc::new(history_provider) as Arc<dyn RateHistoryProvider>,
    );

    let result = svc
        .refresh_all_rates_range(vec![make_pair("USD", "EUR")], "2026-06-27", "2026-06-29")
        .await;
    assert!(result.is_ok(), "got: {result:?}");
}

// SPF-038 — a pair whose EUR leg is missing on a given day is silently
// skipped for that day; the run continues.
#[tokio::test]
async fn refresh_all_rates_range_skips_pair_missing_eur_leg() {
    use crate::context::currency::domain::rate_provider::{EurSnapshot, MockRateHistoryProvider};
    use std::collections::HashMap;

    let mut pair_repo = MockCurrencyPairRepository::new();
    pair_repo.expect_upsert_pair().returning(Ok);
    pair_repo
        .expect_list_pairs_with_latest_rate()
        .times(1)
        .returning(|| {
            Ok(vec![CurrencyPairSummary {
                from_currency: "JPY".to_string(),
                to_currency: "KRW".to_string(),
                latest_rate: None,
                latest_rate_date: None,
                latest_rate_source: None,
            }])
        });
    let mut rate_repo = MockCurrencyRateRepository::new();
    rate_repo.expect_upsert_rate().times(0);

    let mut history_provider = MockRateHistoryProvider::new();
    history_provider
        .expect_fetch_eur_range()
        .times(1)
        .returning(|_, _| {
            Ok(vec![EurSnapshot {
                date: "2026-06-29".to_string(),
                rates: HashMap::from([("JPY".to_string(), 185_740_000i64)]),
                source: CurrencyRateSource::Frankfurter,
            }])
        });

    let svc = make_service_with_history_provider(
        pair_repo,
        rate_repo,
        Arc::new(history_provider) as Arc<dyn RateHistoryProvider>,
    );

    let result = svc
        .refresh_all_rates_range(vec![make_pair("JPY", "KRW")], "2026-06-29", "2026-06-29")
        .await;
    assert!(
        result.is_ok(),
        "missing-leg skip must not surface as error: {result:?}"
    );
}

// SPF-038 — a pair whose rate that day passes the limit is skipped for that
// day; the run continues.
#[tokio::test]
async fn refresh_all_rates_range_skips_a_rate_past_the_limit() {
    use crate::context::currency::domain::rate_provider::{EurSnapshot, MockRateHistoryProvider};
    use std::collections::HashMap;

    let mut pair_repo = MockCurrencyPairRepository::new();
    pair_repo.expect_upsert_pair().returning(Ok);
    pair_repo
        .expect_list_pairs_with_latest_rate()
        .times(1)
        .returning(|| {
            Ok(vec![CurrencyPairSummary {
                from_currency: "JPY".to_string(),
                to_currency: "KRW".to_string(),
                latest_rate: None,
                latest_rate_date: None,
                latest_rate_source: None,
            }])
        });
    let mut rate_repo = MockCurrencyRateRepository::new();
    rate_repo.expect_upsert_rate().times(0);

    let mut history_provider = MockRateHistoryProvider::new();
    history_provider
        .expect_fetch_eur_range()
        .times(1)
        .returning(|_, _| {
            Ok(vec![EurSnapshot {
                date: "2026-06-29".to_string(),
                // 1 JPY for 2 × 10¹² KRW: a cross rate of 2 × 10¹⁸ micro-units.
                rates: HashMap::from([
                    ("JPY".to_string(), 1i64),
                    ("KRW".to_string(), 2_000_000_000_000i64),
                ]),
                source: CurrencyRateSource::Frankfurter,
            }])
        });

    let svc = make_service_with_history_provider(
        pair_repo,
        rate_repo,
        Arc::new(history_provider) as Arc<dyn RateHistoryProvider>,
    );

    let result = svc
        .refresh_all_rates_range(vec![make_pair("JPY", "KRW")], "2026-06-29", "2026-06-29")
        .await;
    assert!(result.is_ok(), "{result:?}");
}

// SPF-039 — a total history-provider failure degrades to Ok (never fails
// the caller's run); mirrors refresh_all_rates's FXR-070 degrade path.
#[tokio::test]
async fn refresh_all_rates_range_provider_failure_returns_ok() {
    use crate::context::currency::domain::rate_provider::MockRateHistoryProvider;

    let mut pair_repo = MockCurrencyPairRepository::new();
    pair_repo.expect_upsert_pair().returning(Ok);
    pair_repo
        .expect_list_pairs_with_latest_rate()
        .times(1)
        .returning(|| {
            Ok(vec![CurrencyPairSummary {
                from_currency: "USD".to_string(),
                to_currency: "EUR".to_string(),
                latest_rate: None,
                latest_rate_date: None,
                latest_rate_source: None,
            }])
        });
    let mut rate_repo = MockCurrencyRateRepository::new();
    rate_repo.expect_upsert_rate().times(0);

    let mut history_provider = MockRateHistoryProvider::new();
    history_provider
        .expect_fetch_eur_range()
        .times(1)
        .returning(|_, _| Err(anyhow::anyhow!("provider unreachable")));

    let svc = make_service_with_history_provider(
        pair_repo,
        rate_repo,
        Arc::new(history_provider) as Arc<dyn RateHistoryProvider>,
    );

    let result = svc
        .refresh_all_rates_range(vec![make_pair("USD", "EUR")], "2026-06-01", "2026-06-30")
        .await;
    assert!(
        result.is_ok(),
        "provider failure must degrade gracefully (Ok): {result:?}"
    );
}

// -------------------------------------------------------------------------
// backfill_rates_range — FXR-110/112/114 (strict, user-triggered variant)
// -------------------------------------------------------------------------

// FXR-114 — a total provider failure is surfaced as ProviderUnreachable,
// unlike the silent refresh_all_rates_range path.
#[tokio::test]
async fn backfill_rates_range_surfaces_provider_unreachable() {
    use crate::context::currency::domain::rate_provider::MockRateHistoryProvider;

    let mut pair_repo = MockCurrencyPairRepository::new();
    pair_repo
        .expect_list_pairs_with_latest_rate()
        .times(1)
        .returning(|| {
            Ok(vec![CurrencyPairSummary {
                from_currency: "USD".to_string(),
                to_currency: "EUR".to_string(),
                latest_rate: None,
                latest_rate_date: None,
                latest_rate_source: None,
            }])
        });
    let mut rate_repo = MockCurrencyRateRepository::new();
    rate_repo.expect_upsert_rate().times(0);

    let mut history_provider = MockRateHistoryProvider::new();
    history_provider
        .expect_fetch_eur_range()
        .times(1)
        .returning(|_, _| Err(anyhow::anyhow!("provider unreachable")));

    let svc = make_service_with_history_provider(
        pair_repo,
        rate_repo,
        Arc::new(history_provider) as Arc<dyn RateHistoryProvider>,
    );

    let error = svc
        .backfill_rates_range(vec![], "2019-01-01", "2026-07-14")
        .await
        .unwrap_err();
    assert!(
        matches!(error, CurrencyError::ProviderUnreachable),
        "got: {error:?}"
    );
}

// FXR-112 — the backfill writes one dated row per published day per pair
// and returns the written count.
// FXR-074 — "Update rates" publishes one CurrencyRateUpdated when it wrote a rate,
// so every view valuing foreign holdings re-fetches.
#[tokio::test]
async fn backfill_rates_range_announces_the_update_once() {
    use crate::context::currency::domain::rate_provider::MockRateHistoryProvider;
    use std::collections::HashMap;

    let mut pair_repo = MockCurrencyPairRepository::new();
    pair_repo
        .expect_list_pairs_with_latest_rate()
        .returning(|| {
            Ok(vec![CurrencyPairSummary {
                from_currency: "USD".to_string(),
                to_currency: "EUR".to_string(),
                latest_rate: None,
                latest_rate_date: None,
                latest_rate_source: None,
            }])
        });
    let mut rate_repo = MockCurrencyRateRepository::new();
    rate_repo.expect_upsert_rate().returning(Ok);
    let mut history_provider = MockRateHistoryProvider::new();
    history_provider.expect_fetch_eur_range().returning(|_, _| {
        Ok(vec![EurSnapshot {
            date: "2019-01-02".to_string(),
            rates: HashMap::from([("USD".to_string(), 1_140_000_i64)]),
            source: CurrencyRateSource::Frankfurter,
        }])
    });
    let bus = Arc::new(SideEffectEventBus::new());
    let mut rx = bus.subscribe();
    let svc = make_service_with_history_provider(
        pair_repo,
        rate_repo,
        Arc::new(history_provider) as Arc<dyn RateHistoryProvider>,
    )
    .with_event_bus(Arc::clone(&bus));

    let written = svc
        .backfill_rates_range(vec![], "2019-01-01", "2019-01-02")
        .await
        .unwrap();

    assert_eq!(written, 1);
    assert_eq!(
        rx.drain(),
        vec![Event::CurrencyRateUpdated],
        "the update must be announced"
    );
}

#[tokio::test]
async fn backfill_rates_range_returns_written_count() {
    use crate::context::currency::domain::rate_provider::MockRateHistoryProvider;
    use std::collections::HashMap;

    let mut pair_repo = MockCurrencyPairRepository::new();
    pair_repo
        .expect_list_pairs_with_latest_rate()
        .times(1)
        .returning(|| {
            Ok(vec![CurrencyPairSummary {
                from_currency: "USD".to_string(),
                to_currency: "EUR".to_string(),
                latest_rate: None,
                latest_rate_date: None,
                latest_rate_source: None,
            }])
        });
    let mut rate_repo = MockCurrencyRateRepository::new();
    rate_repo.expect_upsert_rate().times(2).returning(Ok);

    let mut history_provider = MockRateHistoryProvider::new();
    history_provider
        .expect_fetch_eur_range()
        .times(1)
        .withf(|from, to| from == "2019-01-01" && to == "2026-07-14")
        .returning(|_, _| {
            Ok(vec![
                EurSnapshot {
                    date: "2019-01-02".to_string(),
                    rates: HashMap::from([("USD".to_string(), 1_140_000_i64)]),
                    source: CurrencyRateSource::Frankfurter,
                },
                EurSnapshot {
                    date: "2019-01-03".to_string(),
                    rates: HashMap::from([("USD".to_string(), 1_142_000_i64)]),
                    source: CurrencyRateSource::Frankfurter,
                },
            ])
        });

    let svc = make_service_with_history_provider(
        pair_repo,
        rate_repo,
        Arc::new(history_provider) as Arc<dyn RateHistoryProvider>,
    );

    let written = svc
        .backfill_rates_range(vec![], "2019-01-01", "2026-07-14")
        .await
        .unwrap();
    assert_eq!(written, 2);
}

// FXR-111 — no persisted pair means nothing to backfill: quiet zero.
#[tokio::test]
async fn backfill_rates_range_with_no_pairs_is_a_quiet_zero() {
    use crate::context::currency::domain::rate_provider::MockRateHistoryProvider;

    let mut pair_repo = MockCurrencyPairRepository::new();
    pair_repo
        .expect_list_pairs_with_latest_rate()
        .times(1)
        .returning(|| Ok(vec![]));
    let rate_repo = MockCurrencyRateRepository::new();
    let mut history_provider = MockRateHistoryProvider::new();
    history_provider.expect_fetch_eur_range().times(0);

    let svc = make_service_with_history_provider(
        pair_repo,
        rate_repo,
        Arc::new(history_provider) as Arc<dyn RateHistoryProvider>,
    );

    let written = svc
        .backfill_rates_range(vec![], "2019-01-01", "2026-07-14")
        .await
        .unwrap();
    assert_eq!(written, 0);
}

// FXR-054 — declaring a pair announces it, so a view listing pairs can refresh.
#[tokio::test]
async fn declare_currency_pair_publishes_currency_pair_updated() {
    let mut pair_repo = MockCurrencyPairRepository::new();
    pair_repo.expect_upsert_pair().returning(Ok);
    let bus = Arc::new(SideEffectEventBus::new());
    let mut rx = bus.subscribe();
    let svc =
        make_service(pair_repo, MockCurrencyRateRepository::new()).with_event_bus(Arc::clone(&bus));

    svc.declare_currency_pair("USD".to_string(), "EUR".to_string())
        .await
        .expect("FXR-054: declaring a valid pair succeeds");

    let event = rx
        .drain()
        .pop()
        .expect("CurrencyPairUpdated not received within 200ms");
    assert_eq!(event, Event::CurrencyPairUpdated);
}

// FXR-054 — a rejected pair announces nothing: the bus never fires.
#[tokio::test]
async fn declare_currency_pair_publishes_nothing_when_rejected() {
    let bus = Arc::new(SideEffectEventBus::new());
    let mut rx = bus.subscribe();
    let svc = make_service(
        MockCurrencyPairRepository::new(),
        MockCurrencyRateRepository::new(),
    )
    .with_event_bus(Arc::clone(&bus));

    svc.declare_currency_pair("EUR".to_string(), "EUR".to_string())
        .await
        .expect_err("FXR-054: an identity pair is rejected");

    // 50 ms on purpose: this waits for a notice that must never come.
    assert!(
        rx.drain().is_empty(),
        "a rejected declaration must not announce a pair"
    );
}

fn make_snapshot(
    date: &str,
    usd_rate: i64,
) -> crate::context::currency::domain::rate_provider::EurSnapshot {
    crate::context::currency::domain::rate_provider::EurSnapshot {
        date: date.to_string(),
        rates: std::collections::HashMap::from([("USD".to_string(), usd_rate)]),
        source: CurrencyRateSource::Frankfurter,
    }
}
