use super::*;
use mockall::predicate::eq;

fn raw_hit(
    name: &str,
    exchange: Option<&str>,
    share_class: Option<&str>,
    ticker: Option<&str>,
    currency: Option<&str>,
    security_type: Option<&str>,
) -> RawFigiHit {
    RawFigiHit {
        name: name.to_string(),
        ticker: ticker.map(str::to_string),
        security_type: security_type.map(str::to_string),
        currency: currency.map(str::to_string),
        exchange_code: exchange.map(str::to_string),
        mic_code: None,
        share_class_figi: share_class.map(str::to_string),
    }
}

// ------------------------------------------------------------------
// WEB-015 query normalization (diacritics)
// ------------------------------------------------------------------

// OpenFIGI's name index is unaccented — these are the diacritics most
// likely to surface in European stock names.
#[test]
fn normalize_query_strips_french_diacritics() {
    assert_eq!(normalize_query("Société Générale"), "Societe Generale");
    assert_eq!(normalize_query("Crédit Agricole"), "Credit Agricole");
    assert_eq!(normalize_query("Pernod Ricard"), "Pernod Ricard");
}

#[test]
fn normalize_query_strips_german_umlauts_via_nfd() {
    // NFD decomposes ü to "u" + combining diaeresis; the combining mark is
    // dropped, leaving "u". OpenFIGI stores Münchener as "MUNCHENER".
    assert_eq!(normalize_query("Münchener Rück"), "Munchener Ruck");
}

#[test]
fn normalize_query_strips_spanish_tilde() {
    assert_eq!(normalize_query("España"), "Espana");
}

#[test]
fn normalize_query_is_noop_on_ascii() {
    assert_eq!(normalize_query("ASML"), "ASML");
    assert_eq!(normalize_query("FR0000130809"), "FR0000130809");
}

#[tokio::test]
async fn accented_keyword_query_is_normalized_before_search() {
    // The user types accented input; the gateway must receive the stripped form.
    let mut mock = MockOpenFigiClient::new();
    mock.expect_search_keyword()
        .with(eq("Societe Generale"))
        .times(1)
        .returning(|_| Ok(vec![]));
    mock.expect_map_isin().times(0);
    mock.expect_map_share_classes().times(0);

    let uc = AssetWebLookupUseCase::new(Arc::new(mock));
    assert!(uc
        .search("Société Générale".to_string(), LookupMode::Keyword)
        .await
        .is_ok());
}

// ------------------------------------------------------------------
// WEB-050 — keyword path triggers share-class enrichment
// ------------------------------------------------------------------

#[tokio::test]
async fn keyword_path_calls_map_share_classes_with_unique_ids() {
    let initial_hits = vec![
        raw_hit(
            "X",
            Some("UV"),
            Some("SC1"),
            None,
            None,
            Some("Common Stock"),
        ),
        raw_hit(
            "X",
            Some("XT"),
            Some("SC1"),
            None,
            None,
            Some("Common Stock"),
        ),
        raw_hit(
            "Y",
            Some("UN"),
            Some("SC2"),
            None,
            None,
            Some("Common Stock"),
        ),
        raw_hit("Z", Some("X1"), None, None, None, Some("Common Stock")), // null SC dropped
    ];

    let mut mock = MockOpenFigiClient::new();
    mock.expect_search_keyword()
        .times(1)
        .returning(move |_| Ok(initial_hits.clone()));
    mock.expect_map_share_classes()
        .withf(|ids| ids == ["SC1".to_string(), "SC2".to_string()])
        .times(1)
        .returning(|_| Ok(vec![vec![], vec![]]));
    mock.expect_map_isin().times(0);

    let uc = AssetWebLookupUseCase::new(Arc::new(mock));
    assert!(uc
        .search("anything".to_string(), LookupMode::Keyword)
        .await
        .is_ok());
}

#[tokio::test]
async fn keyword_path_skips_enrichment_when_no_share_class_present() {
    let initial_hits = vec![raw_hit(
        "X",
        Some("X1"),
        None,
        None,
        None,
        Some("Common Stock"),
    )];

    let mut mock = MockOpenFigiClient::new();
    mock.expect_search_keyword()
        .times(1)
        .returning(move |_| Ok(initial_hits.clone()));
    mock.expect_map_share_classes().times(0);

    let uc = AssetWebLookupUseCase::new(Arc::new(mock));
    assert!(uc
        .search("anything".to_string(), LookupMode::Keyword)
        .await
        .is_ok());
}

#[tokio::test]
async fn isin_path_does_not_call_map_share_classes() {
    let mut mock = MockOpenFigiClient::new();
    mock.expect_map_isin().times(1).returning(|_| {
        Ok(vec![raw_hit(
            "X",
            Some("FP"),
            Some("SC1"),
            Some("AI"),
            Some("EUR"),
            Some("Common Stock"),
        )])
    });
    mock.expect_search_keyword().times(0);
    mock.expect_map_share_classes().times(0);

    let uc = AssetWebLookupUseCase::new(Arc::new(mock));
    assert!(uc
        .search("FR0000120073".to_string(), LookupMode::Isin)
        .await
        .is_ok());
}

// ------------------------------------------------------------------
// WEB-022 — final 30-row truncation
// ------------------------------------------------------------------

#[tokio::test]
async fn truncates_results_to_thirty() {
    // Initial keyword response carries 35 distinct share classes; mapping
    // returns one populated hit per share class so the dedup pipeline
    // produces 35 candidate result rows. The final truncation must cap
    // them to 30.
    let initial: Vec<RawFigiHit> = (0..35)
        .map(|i| {
            raw_hit(
                &format!("Fund {i}"),
                Some("FP"),
                Some(&format!("SC{i}")),
                None,
                None,
                Some("Common Stock"),
            )
        })
        .collect();
    let enriched: Vec<Vec<RawFigiHit>> = initial
        .iter()
        .map(|h| {
            vec![raw_hit(
                &h.name,
                Some("FP"),
                h.share_class_figi.as_deref(),
                Some("TICK"),
                Some("EUR"),
                Some("Common Stock"),
            )]
        })
        .collect();

    let mut mock = MockOpenFigiClient::new();
    mock.expect_search_keyword()
        .times(1)
        .returning(move |_| Ok(initial.clone()));
    mock.expect_map_share_classes()
        .times(1)
        .returning(move |_| Ok(enriched.clone()));

    let uc = AssetWebLookupUseCase::new(Arc::new(mock));
    let results = uc
        .search("fund".to_string(), LookupMode::Keyword)
        .await
        .unwrap();
    assert_eq!(results.len(), 30);
}

#[tokio::test]
async fn empty_share_class_mapping_yields_empty_result() {
    let initial = vec![raw_hit(
        "X",
        Some("UV"),
        Some("SC1"),
        None,
        None,
        Some("Common Stock"),
    )];
    let mut mock = MockOpenFigiClient::new();
    mock.expect_search_keyword()
        .times(1)
        .returning(move |_| Ok(initial.clone()));
    mock.expect_map_share_classes()
        .times(1)
        .returning(|_| Ok(vec![vec![]]));

    let uc = AssetWebLookupUseCase::new(Arc::new(mock));
    let results = uc
        .search("anything".to_string(), LookupMode::Keyword)
        .await
        .unwrap();
    assert!(results.is_empty());
}

// ------------------------------------------------------------------
// WEB-049 — exchange code resolution end-to-end
// ------------------------------------------------------------------

#[tokio::test]
async fn resolves_known_exchange_code_to_readable_name() {
    let isin = "FR0000120073";
    let hit = raw_hit(
        "AIR LIQUIDE SA",
        Some("FP"),
        Some("SC1"),
        Some("AI"),
        Some("EUR"),
        Some("Common Stock"),
    );
    let mut mock = MockOpenFigiClient::new();
    mock.expect_map_isin()
        .with(eq(isin))
        .times(1)
        .returning(move |_| Ok(vec![hit.clone()]));

    let uc = AssetWebLookupUseCase::new(Arc::new(mock));
    let results = uc.search(isin.to_string(), LookupMode::Isin).await.unwrap();
    // exchange is now Option<Exchange>; verify the canonical code is resolved
    let exchange = results[0]
        .exchange
        .as_ref()
        .expect("exchange should be resolved for FP → XPAR");
    assert_eq!(exchange.code, "XPAR");
}

// ------------------------------------------------------------------
// WEB-046 — reference field source
// ------------------------------------------------------------------

// WEB-046 — on the ISIN path, `reference` holds the ticker from the hit
// (so the FE always pre-fills `Asset.reference` with a value Yahoo can
// resolve) and `isin` holds the normalized ISIN query.
#[tokio::test]
async fn isin_path_fills_ticker_in_reference_and_isin_in_isin() {
    let isin = "US0378331005";
    let hit = raw_hit(
        "Apple Inc.",
        Some("UN"),
        Some("SC1"),
        Some("AAPL"),
        Some("USD"),
        Some("Common Stock"),
    );
    let mut mock = MockOpenFigiClient::new();
    mock.expect_map_isin()
        .with(eq(isin))
        .times(1)
        .returning(move |_| Ok(vec![hit.clone()]));

    let uc = AssetWebLookupUseCase::new(Arc::new(mock));
    let results = uc.search(isin.to_string(), LookupMode::Isin).await.unwrap();
    assert_eq!(results[0].reference.as_deref(), Some("AAPL"));
    assert_eq!(results[0].isin.as_deref(), Some(isin));
}

// WEB-046 — on the keyword path, `isin` stays None because OpenFIGI's
// `/v3/search` response does not expose ISIN.
#[tokio::test]
async fn isin_is_none_on_keyword_path() {
    let initial = vec![raw_hit(
        "Apple Inc.",
        Some("UN"),
        Some("SC1"),
        Some("AAPL"),
        Some("USD"),
        Some("Common Stock"),
    )];
    let enriched = vec![vec![raw_hit(
        "Apple Inc.",
        Some("UN"),
        Some("SC1"),
        Some("AAPL"),
        Some("USD"),
        Some("Common Stock"),
    )]];
    let mut mock = MockOpenFigiClient::new();
    mock.expect_search_keyword()
        .times(1)
        .returning(move |_| Ok(initial.clone()));
    mock.expect_map_share_classes()
        .times(1)
        .returning(move |_| Ok(enriched.clone()));

    let uc = AssetWebLookupUseCase::new(Arc::new(mock));
    let results = uc
        .search("apple".to_string(), LookupMode::Keyword)
        .await
        .unwrap();
    assert!(results[0].isin.is_none());
}

#[tokio::test]
async fn reference_is_ticker_on_keyword_path_when_present() {
    let initial = vec![raw_hit(
        "Apple Inc.",
        Some("UN"),
        Some("SC1"),
        Some("AAPL"),
        Some("USD"),
        Some("Common Stock"),
    )];
    let enriched = vec![vec![raw_hit(
        "Apple Inc.",
        Some("UN"),
        Some("SC1"),
        Some("AAPL"),
        Some("USD"),
        Some("Common Stock"),
    )]];
    let mut mock = MockOpenFigiClient::new();
    mock.expect_search_keyword()
        .times(1)
        .returning(move |_| Ok(initial.clone()));
    mock.expect_map_share_classes()
        .times(1)
        .returning(move |_| Ok(enriched.clone()));

    let uc = AssetWebLookupUseCase::new(Arc::new(mock));
    let results = uc
        .search("apple".to_string(), LookupMode::Keyword)
        .await
        .unwrap();
    assert_eq!(results[0].reference.as_deref(), Some("AAPL"));
}

// ------------------------------------------------------------------
// WEB-025 — error propagation
// ------------------------------------------------------------------

#[tokio::test]
async fn search_keyword_failure_translates_to_network_error() {
    let mut mock = MockOpenFigiClient::new();
    mock.expect_search_keyword()
        .times(1)
        .returning(|_| Err(anyhow::anyhow!("connection refused")));

    let uc = AssetWebLookupUseCase::new(Arc::new(mock));
    let err = uc
        .search("AAPL".to_string(), LookupMode::Keyword)
        .await
        .unwrap_err();
    assert!(matches!(err, WebLookupError::NetworkError), "got: {err:?}");
}

#[tokio::test]
async fn map_share_classes_failure_translates_to_network_error() {
    let initial = vec![raw_hit(
        "X",
        Some("UV"),
        Some("SC1"),
        None,
        None,
        Some("Common Stock"),
    )];
    let mut mock = MockOpenFigiClient::new();
    mock.expect_search_keyword()
        .times(1)
        .returning(move |_| Ok(initial.clone()));
    mock.expect_map_share_classes()
        .times(1)
        .returning(|_| Err(anyhow::anyhow!("rate limited")));

    let uc = AssetWebLookupUseCase::new(Arc::new(mock));
    let err = uc
        .search("anything".to_string(), LookupMode::Keyword)
        .await
        .unwrap_err();
    assert!(matches!(err, WebLookupError::NetworkError), "got: {err:?}");
}

#[tokio::test]
async fn map_isin_failure_translates_to_network_error() {
    let mut mock = MockOpenFigiClient::new();
    mock.expect_map_isin()
        .times(1)
        .returning(|_| Err(anyhow::anyhow!("HTTP 500")));

    let uc = AssetWebLookupUseCase::new(Arc::new(mock));
    let err = uc
        .search("FR0000120073".to_string(), LookupMode::Isin)
        .await
        .unwrap_err();
    assert!(matches!(err, WebLookupError::NetworkError), "got: {err:?}");
}

// ------------------------------------------------------------------
// WEB-025 — 429 routes to RateLimited (distinct from NetworkError)
// ------------------------------------------------------------------

#[tokio::test]
async fn map_isin_rate_limit_translates_to_rate_limited() {
    let mut mock = MockOpenFigiClient::new();
    mock.expect_map_isin()
        .times(1)
        .returning(|_| Err(anyhow::Error::from(RateLimitedError)));

    let uc = AssetWebLookupUseCase::new(Arc::new(mock));
    let err = uc
        .search("FR0000120073".to_string(), LookupMode::Isin)
        .await
        .unwrap_err();
    assert!(matches!(err, WebLookupError::RateLimited), "got: {err:?}");
}

#[tokio::test]
async fn search_keyword_rate_limit_translates_to_rate_limited() {
    let mut mock = MockOpenFigiClient::new();
    mock.expect_search_keyword()
        .times(1)
        .returning(|_| Err(anyhow::Error::from(RateLimitedError)));

    let uc = AssetWebLookupUseCase::new(Arc::new(mock));
    let err = uc
        .search("AAPL".to_string(), LookupMode::Keyword)
        .await
        .unwrap_err();
    assert!(matches!(err, WebLookupError::RateLimited), "got: {err:?}");
}

#[tokio::test]
async fn map_share_classes_rate_limit_translates_to_rate_limited() {
    let initial = vec![raw_hit(
        "X",
        Some("UV"),
        Some("SC1"),
        None,
        None,
        Some("Common Stock"),
    )];
    let mut mock = MockOpenFigiClient::new();
    mock.expect_search_keyword()
        .times(1)
        .returning(move |_| Ok(initial.clone()));
    mock.expect_map_share_classes()
        .times(1)
        .returning(|_| Err(anyhow::Error::from(RateLimitedError)));

    let uc = AssetWebLookupUseCase::new(Arc::new(mock));
    let err = uc
        .search("anything".to_string(), LookupMode::Keyword)
        .await
        .unwrap_err();
    assert!(matches!(err, WebLookupError::RateLimited), "got: {err:?}");
}

// ------------------------------------------------------------------
// WEB-014 (amended) — explicit LookupMode routing
// ------------------------------------------------------------------

/// `LookupMode::Isin` with a valid ISIN must call `map_isin` with the
/// normalized form and never call `search_keyword` (WEB-014).
#[tokio::test]
async fn lookup_with_isin_mode_validates_and_calls_map_isin() {
    let isin = "IE00B53L3W79";
    let mut mock = MockOpenFigiClient::new();
    mock.expect_map_isin()
        .with(eq(isin))
        .times(1)
        .returning(|_| Ok(vec![]));
    mock.expect_search_keyword().times(0);
    mock.expect_map_share_classes().times(0);

    let uc = AssetWebLookupUseCase::new(Arc::new(mock));
    assert!(uc.search(isin.to_string(), LookupMode::Isin).await.is_ok());
}

/// `LookupMode::Keyword` must call `search_keyword` and never call
/// `map_isin`, even when the query happens to look like an ISIN (WEB-014).
#[tokio::test]
async fn lookup_with_keyword_mode_calls_search_keyword() {
    let query = "IE00B53L3W79"; // looks like an ISIN, but mode forces keyword
    let mut mock = MockOpenFigiClient::new();
    mock.expect_search_keyword()
        .with(eq(query))
        .times(1)
        .returning(|_| Ok(vec![]));
    mock.expect_map_isin().times(0);
    mock.expect_map_share_classes().times(0);

    let uc = AssetWebLookupUseCase::new(Arc::new(mock));
    assert!(uc
        .search(query.to_string(), LookupMode::Keyword)
        .await
        .is_ok());
}

/// `LookupMode::Isin` with an invalid ISIN format must return
/// `Err(InvalidIsinFormat)` without making any HTTP calls (WEB-016, WEB-025).
#[tokio::test]
async fn lookup_with_isin_mode_rejects_invalid_format() {
    let mut mock = MockOpenFigiClient::new();
    mock.expect_map_isin().times(0);
    mock.expect_search_keyword().times(0);
    mock.expect_map_share_classes().times(0);

    let uc = AssetWebLookupUseCase::new(Arc::new(mock));
    let err = uc
        .search("NOTANISIN".to_string(), LookupMode::Isin)
        .await
        .unwrap_err();
    assert!(
        matches!(err, WebLookupError::InvalidIsinFormat),
        "got: {err:?}"
    );
}

/// `LookupMode::Isin` with a lowercase/whitespace ISIN must normalize the
/// input; the `AssetLookupResult.isin` field on every returned result must
/// contain the uppercased+trimmed ISIN (WEB-046).
#[tokio::test]
async fn lookup_with_isin_mode_forwards_normalized_isin_in_isin_field() {
    let normalized = "IE00B53L3W79";
    let hit = raw_hit(
        "iShares Core S&P 500 UCITS ETF",
        Some("ID"),
        Some("SC1"),
        Some("CSPX"),
        Some("USD"),
        Some("Common Stock"),
    );
    let mut mock = MockOpenFigiClient::new();
    mock.expect_map_isin()
        .with(eq(normalized))
        .times(1)
        .returning(move |_| Ok(vec![hit.clone()]));

    let uc = AssetWebLookupUseCase::new(Arc::new(mock));
    let results = uc
        .search("  ie00b53l3w79  ".to_string(), LookupMode::Isin)
        .await
        .unwrap();
    assert_eq!(results[0].isin.as_deref(), Some(normalized));
}
