//! # Primary Listing Processor
//!
//! ## Purpose
//!
//! Reduces OpenFIGI's noisy multi-venue response into a clean per-share-class
//! result list, surfacing the most "primary" listing(s) per company. This is
//! the implementation of WEB-049 (exchange-code resolution) and WEB-050
//! (primary-listing surfacing).
//!
//! ## Why this lives in its own file
//!
//! OpenFIGI's free API does **not** expose an "is_primary" field — Bloomberg
//! keeps that mapping in their commercial product. To reconstruct it we
//! combine three signals, each backed by a hardcoded table:
//!
//! 1. **ISIN country prefix** (deterministic when the query is an ISIN) —
//!    `ISIN_COUNTRY_TO_PRIMARY_VENUES` maps the 2-letter ISO 3166-1 country
//!    code to an ordered list of primary venue `exchCode` values.
//! 2. **Composite-FIGI relationship** — per the FIGI Allocation Rules, when
//!    `figi == compositeFIGI` the entry is "the primary security in that
//!    country/region". This is informational rather than load-bearing for the
//!    current pipeline (Euronext stocks roll up to a multi-country `EO` Euro
//!    composite, so the country prefix is still needed to pinpoint a venue).
//! 3. **Global venue priority list** — `GLOBAL_VENUE_PRIORITY` provides a
//!    deterministic fallback ordering for the keyword path when no ISIN
//!    country signal is available.
//!
//! All three tables and the pipeline that consumes them live in this single
//! file so the algorithm is auditable and unit-testable in isolation. The
//! orchestrator stays thin: it does HTTP + WEB-014 routing and delegates
//! ranking/dedup decisions to [`process_hits`].
//!
//! ## Pipeline (WEB-050)
//!
//! 1. Drop hits whose `share_class_figi` is `None` (trade-reporting noise).
//! 2. Group remaining hits by `share_class_figi`.
//! 3. For each group, walk `GLOBAL_VENUE_PRIORITY` and keep up to
//!    `MAX_ENTRIES_PER_SHARE_CLASS_{KEYWORD,ISIN}` entries whose `exchange_code` is on the
//!    list, in priority order. If none match, keep the first entry as a
//!    fallback so the share class isn't lost.
//! 4. ISIN path: when `QueryContext::isin` is `Some(_)`, the country prefix
//!    is used to bring matching country-primary venues to the head of the
//!    priority order before the walk.
//! 5. Resolve each picked entry's venue identifiers to a canonical
//!    [`Exchange`] via [`resolve_canonical_exchange`] (WEB-049) — `micCode`
//!    first, then `exchCode` through the OpenFIGI mapper.
//!
//! Final cap (WEB-022, 30 results) is applied by the caller, not here.

use crate::context::asset::openfigi_exchange_mapper::{
    openfigi_exchcode_to_exchange, openfigi_mic_to_exchange,
};
use crate::context::asset::{AssetClass, Exchange};
use serde::Serialize;
use specta::Type;

// ---------------------------------------------------------------------------
// Public types
// ---------------------------------------------------------------------------

/// Raw fields extracted from a single OpenFIGI result entry.
///
/// Defined here rather than in `orchestrator.rs` because the processor's
/// public API operates on this type. The orchestrator constructs values
/// from HTTP responses and feeds them in.
#[derive(Debug, Clone)]
pub struct RawFigiHit {
    /// Instrument name as returned by OpenFIGI.
    pub name: String,
    /// Ticker symbol, if present.
    pub ticker: Option<String>,
    /// `securityType` field, if present.
    pub security_type: Option<String>,
    /// ISO 4217 currency, if present.
    pub currency: Option<String>,
    /// Short exchange identifier (`exchCode`, e.g. `"UW"`, `"FP"`).
    pub exchange_code: Option<String>,
    /// ISO 10383 MIC code (`micCode`), when OpenFIGI includes it.
    /// Primary venue signal for WEB-049 canonical exchange resolution.
    pub mic_code: Option<String>,
    /// Bloomberg share class FIGI — same value across all listings of the
    /// same global share class. Used for dedup grouping (step 2 of WEB-050).
    pub share_class_figi: Option<String>,
}

/// Transient value object returned by the orchestrator's `search` method.
/// Mirrors the shape exposed at the Tauri boundary.
#[derive(Debug, Clone, Serialize, Type, PartialEq, Eq)]
pub struct AssetLookupResult {
    /// Full instrument name (e.g. `"AIR LIQUIDE SA"`).
    pub name: String,
    /// Ticker symbol returned by OpenFIGI; `None` when no ticker is available
    /// (WEB-046). Consistent across both lookup paths so the FE always pre-fills
    /// `Asset.reference` with a value market-data providers (Yahoo, etc.) can
    /// resolve.
    pub reference: Option<String>,
    /// ISIN (ISO 6166, 12 chars normalized). Populated only on the ISIN path
    /// with the validated query (WEB-046); `None` on the keyword path because
    /// OpenFIGI's `/v3/search` response does not expose ISIN.
    pub isin: Option<String>,
    /// ISO 4217 currency forwarded from OpenFIGI (WEB-024).
    pub currency: Option<String>,
    /// Asset class derived from `securityType` (WEB-023).
    pub asset_class: Option<AssetClass>,
    /// Canonical exchange resolved via WEB-049 mapper; absent when the venue
    /// is not in the curated set.
    pub exchange: Option<Exchange>,
}

/// Context describing how the query was issued. The processor uses it to
/// choose between the deterministic ISIN-country path and the heuristic
/// keyword path.
#[derive(Debug, Clone, Default)]
pub struct QueryContext {
    /// `Some(isin)` when WEB-014 routed to the ISIN path. The 2-letter prefix
    /// drives the country-aware primary-venue lookup. `None` for keyword.
    pub isin: Option<String>,
}

/// Per-share-class cap on the keyword path (WEB-050e, browsing intent).
///
/// 10 venues lets a single-company query like `ASML` surface all of its
/// notable listings (Amsterdam, London, Xetra, Milan, …) so the user can
/// pick the one they want. A multi-company query (e.g. `Apple`) still
/// stays diverse because the final 30-result cap (WEB-022) lets at most
/// 3 distinct share classes fill the dropdown when each takes the full
/// per-class allowance.
const MAX_ENTRIES_PER_SHARE_CLASS_KEYWORD: usize = 10;

/// Per-share-class cap on the ISIN path (WEB-050e, selection intent).
///
/// 3 venues — country home venue (prepended by `priority_for` when the ISIN's
/// country prefix has a curated entry) plus two global fallbacks. The user
/// has already pinpointed the specific instrument via the ISIN and just
/// needs to choose a venue from a clean shortlist.
const MAX_ENTRIES_PER_SHARE_CLASS_ISIN: usize = 3;

// ---------------------------------------------------------------------------
// Public entry point
// ---------------------------------------------------------------------------

/// Runs the WEB-050 dedup + primary-pick pipeline.
///
/// Pure function: no I/O, no allocation beyond the returned `Vec`.
///
/// Caller is responsible for the final 30-row truncation (WEB-022).
pub fn process_hits(raw_hits: Vec<RawFigiHit>, ctx: &QueryContext) -> Vec<AssetLookupResult> {
    let groups = group_by_share_class(raw_hits);
    let priority = priority_for(ctx);
    let cap = if ctx.isin.is_some() {
        MAX_ENTRIES_PER_SHARE_CLASS_ISIN
    } else {
        MAX_ENTRIES_PER_SHARE_CLASS_KEYWORD
    };

    let mut results: Vec<AssetLookupResult> = Vec::new();
    for group in groups {
        for hit in pick_primary_entries(&group, &priority, cap) {
            results.push(to_result(hit, ctx));
        }
    }
    results
}

// ---------------------------------------------------------------------------
// Pipeline steps
// ---------------------------------------------------------------------------

/// Step 1 + 2 of WEB-050: drop null-share-class noise and group the rest by
/// `share_class_figi`. Group order matches the order the share class first
/// appeared in the input (preserving OpenFIGI's relevance ranking across
/// distinct companies in a multi-match keyword search).
fn group_by_share_class(hits: Vec<RawFigiHit>) -> Vec<Vec<RawFigiHit>> {
    let mut groups: Vec<Vec<RawFigiHit>> = Vec::new();
    let mut indices: Vec<String> = Vec::new();
    for hit in hits {
        let Some(key) = hit.share_class_figi.as_deref() else {
            continue;
        };
        if let Some(group) = indices
            .iter()
            .position(|k| k == key)
            .and_then(|pos| groups.get_mut(pos))
        {
            group.push(hit);
        } else {
            indices.push(key.to_string());
            groups.push(vec![hit]);
        }
    }
    groups
}

/// Steps 3 + 4 of WEB-050: walk the priority list and keep up to `cap` matching
/// entries (`MAX_ENTRIES_PER_SHARE_CLASS_KEYWORD` or `MAX_ENTRIES_PER_SHARE_CLASS_ISIN`
/// per WEB-050e). Falls back to the first raw entry of the group when none match.
fn pick_primary_entries<'a>(
    group: &'a [RawFigiHit],
    priority: &[&str],
    cap: usize,
) -> Vec<&'a RawFigiHit> {
    let mut picked: Vec<&RawFigiHit> = Vec::new();
    for venue in priority {
        if picked.len() >= cap {
            break;
        }
        if let Some(hit) = group
            .iter()
            .find(|h| h.exchange_code.as_deref() == Some(*venue))
        {
            picked.push(hit);
        }
    }
    if picked.is_empty() {
        if let Some(first) = group.first() {
            picked.push(first);
        }
    }
    picked
}

/// Builds the priority list used for a given query. ISIN-path queries put the
/// country's primary venues at the head of the list so they win the walk;
/// remaining global priorities follow as a fallback.
fn priority_for(ctx: &QueryContext) -> Vec<&'static str> {
    let mut list: Vec<&'static str> = Vec::new();
    if let Some(country) = ctx.isin.as_deref().and_then(isin_country) {
        if let Some(venues) = primary_venues_for_country(country) {
            list.extend(venues);
        }
    }
    // Linear `contains` is intentional: the priority list is bounded to
    // GLOBAL_VENUE_PRIORITY.len() (~28) plus at most 2 country-prepended
    // venues, so a HashSet would add complexity without measurable benefit.
    for v in GLOBAL_VENUE_PRIORITY {
        if !list.contains(v) {
            list.push(v);
        }
    }
    list
}

/// Step 5 of WEB-050: convert a chosen `RawFigiHit` into the public
/// `AssetLookupResult`. Performs `securityType` → `AssetClass` mapping
/// (WEB-023), `exchCode` → human-readable resolution (WEB-049), and
/// reference/ISIN field selection (WEB-046).
///
/// Per WEB-046: `reference` is the ticker symbol on BOTH paths (so the FE
/// always pre-fills `Asset.reference` with a value market-data providers
/// understand); `isin` is populated only on the ISIN path with the normalized
/// query carried in `ctx.isin`.
fn to_result(hit: &RawFigiHit, ctx: &QueryContext) -> AssetLookupResult {
    let reference = hit.ticker.clone().filter(|t| !t.is_empty());
    AssetLookupResult {
        name: hit.name.clone(),
        reference,
        isin: ctx.isin.clone(),
        currency: hit.currency.clone(),
        asset_class: hit.security_type.as_deref().and_then(map_security_type),
        exchange: resolve_canonical_exchange(hit),
    }
}

/// Resolves a canonical `Exchange` from a `RawFigiHit` using the WEB-049
/// precedence rule:
///   1. `mic_code` present → try `openfigi_mic_to_exchange`; return Some if in
///      curated set, else fall through to step 2.
///   2. `exchange_code` present → try `openfigi_exchcode_to_exchange`; return
///      Some if in curated set, else `None`.
///   3. Both absent, or both lookups miss the curated set → `None`.
///
/// Hits whose venue is outside the curated set carry `exchange = None` in
/// `AssetLookupResult`.
pub fn resolve_canonical_exchange(hit: &RawFigiHit) -> Option<Exchange> {
    if let Some(mic) = hit.mic_code.as_deref() {
        if let Some(exchange) = openfigi_mic_to_exchange(mic) {
            return Some(exchange);
        }
    }
    if let Some(code) = hit.exchange_code.as_deref() {
        if let Some(exchange) = openfigi_exchcode_to_exchange(code) {
            return Some(exchange);
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Public helpers (used by the orchestrator's HTTP layer)
// ---------------------------------------------------------------------------

/// Maps an OpenFIGI `securityType` string to an `AssetClass` variant. The
/// recognised values are the subset of OpenFIGI's `/v3/mapping/values/securityType`
/// vocabulary that the project surfaces as a typed asset class. Returns `None`
/// for anything else (Structured Product, Certificate, ADR, MTN, futures
/// sub-types not listed here, etc.).
pub fn map_security_type(s: &str) -> Option<AssetClass> {
    match s {
        "Common Stock" => Some(AssetClass::Stocks),
        // OpenFIGI uses "ETP" as the umbrella for ETF + ETN + ETC; the
        // structural distinction isn't exposed at the securityType level.
        "ETP" => Some(AssetClass::ETP),
        "Mutual Fund" | "Open-End Fund" | "Closed-End Fund" | "Fund of Funds" | "Pvt Eqty Fund" => {
            Some(AssetClass::MutualFunds)
        }
        "Bond" | "Conv Bond" => Some(AssetClass::Bonds),
        "Crypto" => Some(AssetClass::DigitalAsset),
        "REIT" => Some(AssetClass::RealEstate),
        "Warrant"
        | "Equity Option"
        | "Index Option"
        | "SINGLE STOCK FUTURE"
        | "SINGLE STOCK DIVIDEND FUTURE" => Some(AssetClass::Derivatives),
        _ => None,
    }
}

/// Returns the 2-letter ISO 3166-1 country prefix of an ISIN, or `None` if
/// the input is too short or has non-alphabetic prefix characters.
fn isin_country(isin: &str) -> Option<&str> {
    let prefix = isin.get(..2)?;
    if prefix.chars().all(|c| c.is_ascii_alphabetic()) {
        Some(prefix)
    } else {
        None
    }
}

/// Returns the ordered list of primary venue `exchCode` values for a given
/// ISO 3166-1 country code, or `None` if the country is unknown.
fn primary_venues_for_country(country: &str) -> Option<&'static [&'static str]> {
    ISIN_COUNTRY_TO_PRIMARY_VENUES
        .iter()
        .find(|(c, _)| *c == country)
        .map(|(_, venues)| *venues)
}

// ---------------------------------------------------------------------------
// Tables
// ---------------------------------------------------------------------------

/// Ordered list of primary venue `exchCode` values, walked top-to-bottom on
/// the keyword path when no ISIN-country signal is available. Order reflects
/// global trading volume and primary-listing density. Per WEB-050 the walk
/// keeps up to `MAX_ENTRIES_PER_SHARE_CLASS_{KEYWORD,ISIN}` matches, so dual-listed
/// names such as TotalEnergies (UN + FP) surface both rows.
const GLOBAL_VENUE_PRIORITY: &[&str] = &[
    // Major primaries
    "UN", // New York Stock Exchange
    "UW", // Nasdaq Global Select Market
    "LO", // London Stock Exchange
    "JT", // Tokyo Stock Exchange
    "FP", // Euronext Paris
    "GY", // Xetra
    "HK", // Hong Kong Stock Exchange
    "SE", // SIX Swiss Exchange
    "AT", // Australian Securities Exchange
    "CT", // Toronto Stock Exchange
    "IM", // Borsa Italiana
    "NA", // Euronext Amsterdam
    "SQ", // BME (Spain)
    // Secondary primaries
    "BB", // Euronext Brussels
    "ID", // Euronext Dublin
    "PL", // Euronext Lisbon
    "AV", // Vienna
    "DC", // Copenhagen
    "FH", // Helsinki
    "NO", // Oslo
    "SS", // Nasdaq Stockholm
    "KP", // Korea Exchange
    "TT", // Taiwan Stock Exchange
    "IS", // NSE India
    "SP", // Singapore Exchange
    "BS", // B3 Sao Paulo
    "MF", // BMV Mexico
    "IT", // Tel Aviv
];

/// ISIN country prefix → ordered list of primary venue `exchCode` values.
/// Used on the ISIN path so the country's own primary venues outrank the
/// global ordering. Each list is ordered by likelihood of being the
/// instrument's home venue.
const ISIN_COUNTRY_TO_PRIMARY_VENUES: &[(&str, &[&str])] = &[
    ("FR", &["FP"]),
    ("US", &["UN", "UW"]),
    ("DE", &["GY"]),
    ("GB", &["LO"]),
    ("NL", &["NA"]),
    ("BE", &["BB"]),
    ("IT", &["IM"]),
    ("ES", &["SQ"]),
    ("PT", &["PL"]),
    // Dublin (ID) wins for Irish equities (Ryanair, CRH, Kerry Group). UCITS
    // ETFs are also domiciled in Ireland for tax/regulatory reasons but trade
    // primarily on LSE / Amsterdam / Xetra — falling through in that order
    // surfaces a coherent default when Dublin has no entry.
    ("IE", &["ID", "LO", "NA", "GY"]),
    ("CH", &["SE"]),
    ("AT", &["AV"]),
    ("DK", &["DC"]),
    ("FI", &["FH"]),
    ("NO", &["NO"]),
    ("SE", &["SS"]),
    ("IS", &["IR"]),
    ("PL", &["PC"]),
    ("CZ", &["CD"]),
    ("HU", &["HB"]),
    ("GR", &["GA"]),
    ("TR", &["TI"]),
    ("JP", &["JT"]),
    ("HK", &["HK"]),
    ("KR", &["KP"]),
    ("CN", &["CG", "CS"]),
    ("TW", &["TT"]),
    ("IN", &["IS", "IB"]),
    ("SG", &["SP"]),
    ("AU", &["AT"]),
    ("NZ", &["NZ"]),
    ("CA", &["CT"]),
    ("BR", &["BS"]),
    ("MX", &["MF"]),
    ("IL", &["IT"]),
    // ZA (South Africa) intentionally omitted: OpenFIGI's free dictionary
    // exposes only A2X codes ("AJ", "SJ") for South African venues. The JSE
    // primary listing is not addressable as a 2-letter exchCode in the free
    // API, so a ZA-prefixed ISIN falls back to GLOBAL_VENUE_PRIORITY.
];

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "primary_listing_processor_tests.rs"]
mod tests;
