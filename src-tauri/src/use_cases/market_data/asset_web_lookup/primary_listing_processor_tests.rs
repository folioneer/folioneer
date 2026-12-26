use super::*;

fn hit(
    name: &str,
    share_class: Option<&str>,
    exchange: Option<&str>,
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

fn hit_with_mic(
    name: &str,
    share_class: Option<&str>,
    exchange_code: Option<&str>,
    mic_code: Option<&str>,
    ticker: Option<&str>,
    currency: Option<&str>,
    security_type: Option<&str>,
) -> RawFigiHit {
    RawFigiHit {
        name: name.to_string(),
        ticker: ticker.map(str::to_string),
        security_type: security_type.map(str::to_string),
        currency: currency.map(str::to_string),
        exchange_code: exchange_code.map(str::to_string),
        mic_code: mic_code.map(str::to_string),
        share_class_figi: share_class.map(str::to_string),
    }
}

#[test]
fn map_security_type_unrecognised_returns_none() {
    // Real OpenFIGI values that the project intentionally does not map.
    assert_eq!(map_security_type("ADR"), None);
    assert_eq!(map_security_type("Calendar Spread Option"), None);
    assert_eq!(map_security_type("EURO MTN"), None);
    assert_eq!(map_security_type(""), None);
}

// ------------------------------------------------------------------
// ISIN country prefix
// ------------------------------------------------------------------

#[test]
fn isin_country_extracts_two_letter_prefix() {
    assert_eq!(isin_country("FR0000120073"), Some("FR"));
    assert_eq!(isin_country("US0378331005"), Some("US"));
    assert_eq!(isin_country("GB00B16GWD56"), Some("GB"));
}

#[test]
fn isin_country_rejects_short_input() {
    assert_eq!(isin_country("F"), None);
}

#[test]
fn primary_venues_for_known_country_returns_list() {
    assert_eq!(primary_venues_for_country("FR"), Some(&["FP"][..]));
    assert_eq!(primary_venues_for_country("US"), Some(&["UN", "UW"][..]));
    assert_eq!(primary_venues_for_country("CN"), Some(&["CG", "CS"][..]));
}

#[test]
fn primary_venues_for_unknown_country_returns_none() {
    assert_eq!(primary_venues_for_country("XY"), None);
}

// ------------------------------------------------------------------
// Dedup by share class (WEB-050 step 1 + 2)
// ------------------------------------------------------------------

#[test]
fn drops_hits_with_null_share_class_figi() {
    let hits = vec![
        hit(
            "AIR LIQUIDE SA",
            None,
            Some("X1"),
            Some("AINOK"),
            None,
            None,
        ),
        hit(
            "AIR LIQUIDE SA",
            Some("BBG001S77RY7"),
            Some("FP"),
            Some("AI"),
            Some("EUR"),
            Some("Common Stock"),
        ),
    ];
    let groups = group_by_share_class(hits);
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].len(), 1);
    assert_eq!(groups[0][0].exchange_code.as_deref(), Some("FP"));
}

#[test]
fn groups_hits_with_same_share_class_together() {
    let hits = vec![
        hit("X", Some("SC1"), Some("UV"), None, None, None),
        hit("X", Some("SC1"), Some("FP"), None, None, None),
        hit("Y", Some("SC2"), Some("UN"), None, None, None),
        hit("X", Some("SC1"), Some("XT"), None, None, None),
    ];
    let groups = group_by_share_class(hits);
    assert_eq!(groups.len(), 2);
    assert_eq!(groups[0].len(), 3);
    assert_eq!(groups[1].len(), 1);
}

// ------------------------------------------------------------------
// Primary pick (WEB-050 step 3)
// ------------------------------------------------------------------

#[test]
fn keyword_path_picks_first_priority_match() {
    let group = vec![
        hit("X", Some("SC1"), Some("UV"), None, None, None),
        hit("X", Some("SC1"), Some("XT"), None, None, None),
        hit("X", Some("SC1"), Some("FP"), None, None, None),
    ];
    let priority = priority_for(&QueryContext::default());
    let picked = pick_primary_entries(&group, &priority, MAX_ENTRIES_PER_SHARE_CLASS_KEYWORD);
    // FP is in the priority list, UV/XT are not — FP wins solo.
    assert_eq!(picked.len(), 1);
    assert_eq!(picked[0].exchange_code.as_deref(), Some("FP"));
}

#[test]
fn dual_listed_share_class_returns_multiple_priority_matches() {
    let group = vec![
        hit(
            "TOTALENERGIES SE",
            Some("SC1"),
            Some("UV"),
            None,
            None,
            None,
        ),
        hit(
            "TOTALENERGIES SE",
            Some("SC1"),
            Some("UN"),
            Some("TTE"),
            Some("USD"),
            Some("Common Stock"),
        ),
        hit(
            "TOTALENERGIES SE",
            Some("SC1"),
            Some("FP"),
            Some("TTE"),
            Some("EUR"),
            Some("Common Stock"),
        ),
        hit(
            "TOTALENERGIES SE",
            Some("SC1"),
            Some("GY"),
            Some("TOTB"),
            Some("EUR"),
            Some("Common Stock"),
        ),
    ];
    let priority = priority_for(&QueryContext::default());
    let picked = pick_primary_entries(&group, &priority, MAX_ENTRIES_PER_SHARE_CLASS_KEYWORD);
    // Up to MAX_ENTRIES_PER_SHARE_CLASS hits returned — UN, FP, GY all qualify.
    assert_eq!(picked.len(), 3);
    // Order follows GLOBAL_VENUE_PRIORITY: UN before FP before GY.
    assert_eq!(picked[0].exchange_code.as_deref(), Some("UN"));
    assert_eq!(picked[1].exchange_code.as_deref(), Some("FP"));
    assert_eq!(picked[2].exchange_code.as_deref(), Some("GY"));
}

#[test]
fn group_with_no_priority_match_falls_back_to_first_entry() {
    let group = vec![
        hit("X", Some("SC1"), Some("UV"), None, None, None),
        hit("X", Some("SC1"), Some("XT"), None, None, None),
    ];
    let priority = priority_for(&QueryContext::default());
    let picked = pick_primary_entries(&group, &priority, MAX_ENTRIES_PER_SHARE_CLASS_KEYWORD);
    assert_eq!(picked.len(), 1);
    assert_eq!(picked[0].exchange_code.as_deref(), Some("UV"));
}

// ------------------------------------------------------------------
// ISIN-aware priority order (WEB-050 step 4)
// ------------------------------------------------------------------

#[test]
fn isin_path_promotes_country_primary_to_top() {
    let group = vec![
        hit("AIR LIQUIDE SA", Some("SC1"), Some("UN"), None, None, None),
        hit("AIR LIQUIDE SA", Some("SC1"), Some("FP"), None, None, None),
        hit("AIR LIQUIDE SA", Some("SC1"), Some("GY"), None, None, None),
    ];
    let ctx = QueryContext {
        isin: Some("FR0000120073".to_string()),
    };
    let priority = priority_for(&ctx);
    let picked = pick_primary_entries(&group, &priority, MAX_ENTRIES_PER_SHARE_CLASS_ISIN);
    // FR ISIN promotes FP to position 0; UN and GY remain selectable.
    assert_eq!(picked[0].exchange_code.as_deref(), Some("FP"));
}

#[test]
fn isin_path_ie_ucits_etf_falls_through_to_lo_na_gy_in_order() {
    // IE00B53L3W79 (iShares Core S&P 500 UCITS ETF): Irish-domiciled but
    // no Dublin listing — trades primarily on LSE / Amsterdam / Xetra.
    let group = vec![
        hit(
            "ISHARES CORE SP500 UCITS",
            Some("SC1"),
            Some("GY"),
            None,
            None,
            None,
        ),
        hit(
            "ISHARES CORE SP500 UCITS",
            Some("SC1"),
            Some("NA"),
            None,
            None,
            None,
        ),
        hit(
            "ISHARES CORE SP500 UCITS",
            Some("SC1"),
            Some("LO"),
            None,
            None,
            None,
        ),
    ];
    let ctx = QueryContext {
        isin: Some("IE00B53L3W79".to_string()),
    };
    let priority = priority_for(&ctx);
    let picked = pick_primary_entries(&group, &priority, MAX_ENTRIES_PER_SHARE_CLASS_ISIN);
    // ID is prepended but has no hit; LO/NA/GY follow in that prepended order.
    assert_eq!(picked.len(), 3);
    assert_eq!(picked[0].exchange_code.as_deref(), Some("LO"));
    assert_eq!(picked[1].exchange_code.as_deref(), Some("NA"));
    assert_eq!(picked[2].exchange_code.as_deref(), Some("GY"));
}

#[test]
fn isin_path_ie_equity_still_picks_dublin_first() {
    // IE-prefixed equity (e.g. Kerry Group, CRH) with a real Dublin
    // listing — Dublin must still win even after IE was extended to
    // also cover UCITS-ETF fallthrough venues.
    let group = vec![
        hit("KERRY GROUP PLC", Some("SC1"), Some("LO"), None, None, None),
        hit("KERRY GROUP PLC", Some("SC1"), Some("ID"), None, None, None),
        hit("KERRY GROUP PLC", Some("SC1"), Some("GY"), None, None, None),
    ];
    let ctx = QueryContext {
        isin: Some("IE0004906560".to_string()),
    };
    let priority = priority_for(&ctx);
    let picked = pick_primary_entries(&group, &priority, MAX_ENTRIES_PER_SHARE_CLASS_ISIN);
    assert_eq!(picked[0].exchange_code.as_deref(), Some("ID"));
}

// ------------------------------------------------------------------
// process_hits end-to-end
// ------------------------------------------------------------------

#[test]
fn process_hits_returns_keyword_path_air_liquide_on_fp() {
    let hits = vec![
        hit(
            "AIR LIQUIDE SA",
            Some("SC1"),
            Some("UV"),
            Some("AIQUF"),
            Some("USD"),
            Some("Common Stock"),
        ),
        hit(
            "AIR LIQUIDE SA",
            Some("SC1"),
            Some("FP"),
            Some("AI"),
            Some("EUR"),
            Some("Common Stock"),
        ),
        hit(
            "AIR LIQUIDE SA",
            Some("SC1"),
            Some("XT"),
            Some("AINOK"),
            None,
            Some("Common Stock"),
        ),
    ];
    let results = process_hits(hits, &QueryContext::default());
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].name, "AIR LIQUIDE SA");
    assert_eq!(results[0].reference.as_deref(), Some("AI"));
    assert_eq!(results[0].currency.as_deref(), Some("EUR"));
    assert_eq!(results[0].asset_class, Some(AssetClass::Stocks));
    // exchange is now Option<Exchange>; FP should resolve to XPAR via resolve_canonical_exchange
    let exchange = results[0]
        .exchange
        .as_ref()
        .expect("exchange should be Some for FP");
    assert_eq!(exchange.code, "XPAR");
}

// WEB-046 — on the ISIN path, the result's `reference` field carries the
// ticker from the hit (here, "AI") and `isin` carries the normalized ISIN
// forwarded via `QueryContext.isin`.
#[test]
fn process_hits_isin_path_fills_ticker_in_reference_and_isin_in_isin() {
    let hits = vec![hit(
        "AIR LIQUIDE SA",
        Some("SC1"),
        Some("FP"),
        Some("AI"),
        Some("EUR"),
        Some("Common Stock"),
    )];
    let ctx = QueryContext {
        isin: Some("FR0000120073".to_string()),
    };
    let results = process_hits(hits, &ctx);
    assert_eq!(results[0].reference.as_deref(), Some("AI"));
    assert_eq!(results[0].isin.as_deref(), Some("FR0000120073"));
}

#[test]
fn process_hits_returns_two_rows_for_dual_listed_totalenergies() {
    let hits = vec![
        hit(
            "TOTALENERGIES SE",
            Some("SC1"),
            Some("UV"),
            Some("TTE"),
            Some("USD"),
            Some("Common Stock"),
        ),
        hit(
            "TOTALENERGIES SE",
            Some("SC1"),
            Some("UN"),
            Some("TTE"),
            Some("USD"),
            Some("Common Stock"),
        ),
        hit(
            "TOTALENERGIES SE",
            Some("SC1"),
            Some("FP"),
            Some("TTE"),
            Some("EUR"),
            Some("Common Stock"),
        ),
    ];
    let results = process_hits(hits, &QueryContext::default());
    assert_eq!(results.len(), 2);
    // exchange is now Option<Exchange>; UN → XNYS, FP → XPAR
    let exchange_0 = results[0]
        .exchange
        .as_ref()
        .expect("first result should have exchange");
    assert_eq!(exchange_0.code, "XNYS");
    assert_eq!(results[0].currency.as_deref(), Some("USD"));
    let exchange_1 = results[1]
        .exchange
        .as_ref()
        .expect("second result should have exchange");
    assert_eq!(exchange_1.code, "XPAR");
    assert_eq!(results[1].currency.as_deref(), Some("EUR"));
}

/// WEB-050e — keyword path keeps up to 10 entries per share class.
/// 11 priority venues, all on the same share class → cap of 10 keeps 10.
#[test]
fn keyword_path_caps_per_share_class_at_ten() {
    let hits = vec![
        hit(
            "X",
            Some("SC1"),
            Some("UN"),
            None,
            None,
            Some("Common Stock"),
        ),
        hit(
            "X",
            Some("SC1"),
            Some("UW"),
            None,
            None,
            Some("Common Stock"),
        ),
        hit(
            "X",
            Some("SC1"),
            Some("LO"),
            None,
            None,
            Some("Common Stock"),
        ),
        hit(
            "X",
            Some("SC1"),
            Some("JT"),
            None,
            None,
            Some("Common Stock"),
        ),
        hit(
            "X",
            Some("SC1"),
            Some("FP"),
            None,
            None,
            Some("Common Stock"),
        ),
        hit(
            "X",
            Some("SC1"),
            Some("GY"),
            None,
            None,
            Some("Common Stock"),
        ),
        hit(
            "X",
            Some("SC1"),
            Some("HK"),
            None,
            None,
            Some("Common Stock"),
        ),
        hit(
            "X",
            Some("SC1"),
            Some("SE"),
            None,
            None,
            Some("Common Stock"),
        ),
        hit(
            "X",
            Some("SC1"),
            Some("AT"),
            None,
            None,
            Some("Common Stock"),
        ),
        hit(
            "X",
            Some("SC1"),
            Some("CT"),
            None,
            None,
            Some("Common Stock"),
        ),
        hit(
            "X",
            Some("SC1"),
            Some("IM"),
            None,
            None,
            Some("Common Stock"),
        ),
    ];
    let results = process_hits(hits, &QueryContext::default());
    assert_eq!(results.len(), 10);
}

/// WEB-050e — ISIN path keeps at most 3 entries per share class.
///
/// Same 15-venue setup as the keyword test, but with a `QueryContext`
/// that carries an ISIN.  With the dual-cap rule the result must be
/// exactly 3 (not 10).
#[test]
fn isin_path_caps_per_share_class_at_three() {
    // 15 venues all belonging to the same share class — more than both caps.
    // These exchange codes appear in GLOBAL_VENUE_PRIORITY so they all
    // qualify as priority matches.
    let hits = vec![
        hit(
            "X",
            Some("SC1"),
            Some("UN"),
            None,
            None,
            Some("Common Stock"),
        ),
        hit(
            "X",
            Some("SC1"),
            Some("UW"),
            None,
            None,
            Some("Common Stock"),
        ),
        hit(
            "X",
            Some("SC1"),
            Some("LO"),
            None,
            None,
            Some("Common Stock"),
        ),
        hit(
            "X",
            Some("SC1"),
            Some("JT"),
            None,
            None,
            Some("Common Stock"),
        ),
        hit(
            "X",
            Some("SC1"),
            Some("FP"),
            None,
            None,
            Some("Common Stock"),
        ),
        hit(
            "X",
            Some("SC1"),
            Some("GY"),
            None,
            None,
            Some("Common Stock"),
        ),
        hit(
            "X",
            Some("SC1"),
            Some("HK"),
            None,
            None,
            Some("Common Stock"),
        ),
        hit(
            "X",
            Some("SC1"),
            Some("SE"),
            None,
            None,
            Some("Common Stock"),
        ),
        hit(
            "X",
            Some("SC1"),
            Some("AT"),
            None,
            None,
            Some("Common Stock"),
        ),
        hit(
            "X",
            Some("SC1"),
            Some("CT"),
            None,
            None,
            Some("Common Stock"),
        ),
        hit(
            "X",
            Some("SC1"),
            Some("IM"),
            None,
            None,
            Some("Common Stock"),
        ),
        hit(
            "X",
            Some("SC1"),
            Some("NA"),
            None,
            None,
            Some("Common Stock"),
        ),
        hit(
            "X",
            Some("SC1"),
            Some("SQ"),
            None,
            None,
            Some("Common Stock"),
        ),
        hit(
            "X",
            Some("SC1"),
            Some("BB"),
            None,
            None,
            Some("Common Stock"),
        ),
        hit(
            "X",
            Some("SC1"),
            Some("ID"),
            None,
            None,
            Some("Common Stock"),
        ),
    ];
    let ctx = QueryContext {
        isin: Some("IE00B53L3W79".to_string()),
    };
    let results = process_hits(hits, &ctx);
    // With the ISIN path cap of 3 (WEB-050e), at most 3 entries per share
    // class are retained regardless of how many venues qualify.
    assert_eq!(
        results.len(),
        3,
        "ISIN path must cap per-share-class entries at 3, got {}",
        results.len()
    );
}

#[test]
fn process_hits_drops_null_share_class_entries() {
    let hits = vec![
        hit("X", None, Some("X1"), None, None, None),
        hit("X", None, Some("X2"), None, None, None),
        hit(
            "X",
            Some("SC1"),
            Some("FP"),
            None,
            None,
            Some("Common Stock"),
        ),
    ];
    let results = process_hits(hits, &QueryContext::default());
    assert_eq!(results.len(), 1);
    // The exchange field is now Option<Exchange>, not Option<String>.
    // After implementation, this will be Some(Exchange { code: "XPAR", .. }).
    // For now we verify the result is present (exchange may be None until
    // resolve_canonical_exchange is implemented — the compile failure is expected).
    assert_eq!(results.len(), 1);
}

// ------------------------------------------------------------------
// resolve_canonical_exchange (WEB-049 precedence rule)
// ------------------------------------------------------------------

// WEB-049 (a) — micCode present and canonical → returns Some(Exchange)
#[test]
fn resolve_canonical_exchange_uses_mic_code_when_present_and_canonical() {
    let hit = hit_with_mic(
        "AIR LIQUIDE SA",
        Some("SC1"),
        Some("FP"),   // exchCode present but should NOT be consulted
        Some("XPAR"), // micCode present and canonical → wins
        Some("AI"),
        Some("EUR"),
        Some("Common Stock"),
    );
    let result = resolve_canonical_exchange(&hit);
    assert!(
        result.is_some(),
        "resolve_canonical_exchange should return Some when micCode is canonical"
    );
    let exchange = result.unwrap();
    assert_eq!(exchange.code, "XPAR");
}

// WEB-049 (b) — micCode present but NOT in curated set → falls through to exchCode
#[test]
fn resolve_canonical_exchange_falls_back_to_exchcode_when_mic_not_canonical() {
    let hit = hit_with_mic(
        "SOME STOCK",
        Some("SC1"),
        Some("FP"),   // exchCode maps to XPAR
        Some("XBOG"), // micCode present but not in curated set → fall through
        Some("TICK"),
        Some("EUR"),
        Some("Common Stock"),
    );
    let result = resolve_canonical_exchange(&hit);
    // Implementation should fall through to exchCode "FP" → XPAR
    assert!(
        result.is_some(),
        "should fall back to exchCode when micCode is not canonical"
    );
    let exchange = result.unwrap();
    assert_eq!(exchange.code, "XPAR");
}

// WEB-049 (c) — micCode absent, exchCode maps to canonical via openfigi mapper
#[test]
fn resolve_canonical_exchange_uses_exchcode_when_mic_absent() {
    let hit = hit_with_mic(
        "APPLE INC",
        Some("SC1"),
        Some("UN"), // exchCode for NYSE → XNYS
        None,       // micCode absent
        Some("AAPL"),
        Some("USD"),
        Some("Common Stock"),
    );
    let result = resolve_canonical_exchange(&hit);
    assert!(
        result.is_some(),
        "should use exchCode fallback when micCode is absent"
    );
    let exchange = result.unwrap();
    assert_eq!(exchange.code, "XNYS");
}

// WEB-049 (d) — neither micCode nor exchCode resolves → None
#[test]
fn resolve_canonical_exchange_returns_none_when_neither_resolves() {
    let hit = hit_with_mic(
        "OBSCURE STOCK",
        Some("SC1"),
        Some("ZZ"), // exchCode unknown
        None,       // micCode absent
        Some("TICK"),
        Some("USD"),
        Some("Common Stock"),
    );
    let result = resolve_canonical_exchange(&hit);
    assert!(
        result.is_none(),
        "should return None when neither micCode nor exchCode resolves to a canonical exchange"
    );
}

// WEB-049 — both absent → None
#[test]
fn resolve_canonical_exchange_returns_none_when_both_absent() {
    let hit = hit_with_mic(
        "SOME STOCK",
        Some("SC1"),
        None, // exchCode absent
        None, // micCode absent
        None,
        None,
        Some("Common Stock"),
    );
    let result = resolve_canonical_exchange(&hit);
    assert!(
        result.is_none(),
        "should return None when both micCode and exchCode are absent"
    );
}
