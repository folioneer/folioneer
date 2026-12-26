//! Asset Web Lookup orchestrator — issues HTTP calls to OpenFIGI and delegates
//! ranking, dedup, and exchange-name resolution to
//! [`primary_listing_processor`] (WEB-014, WEB-022, WEB-049, WEB-050).

use anyhow::{Context, Result};
use async_trait::async_trait;
use reqwest::StatusCode;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::result::Result as StdResult;
use std::sync::Arc;
use unicode_normalization::{char::is_combining_mark, UnicodeNormalization};

use super::error::WebLookupError;
use super::primary_listing_processor::{self, AssetLookupResult, QueryContext, RawFigiHit};
use crate::context::asset::isin::validate_isin;
use crate::core::logger::BACKEND;

// ---------------------------------------------------------------------------
// LookupMode — explicit path selector (WEB-014)
// ---------------------------------------------------------------------------

/// Explicit lookup path selector passed by the frontend (WEB-014).
///
/// `Isin` routes the query through `/v3/mapping` after ISO 6166 format
/// validation (WEB-016). `Keyword` routes through `/v3/search` with
/// diacritics normalization (WEB-015).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum LookupMode {
    /// ISIN path: validate format (WEB-016) then call `/v3/mapping`.
    Isin,
    /// Keyword path: normalize diacritics (WEB-015) then call `/v3/search`.
    Keyword,
}

/// Sentinel error raised by `ReqwestOpenFigiClient` when OpenFIGI returns
/// HTTP 429. Translation closures in `search` / `collect_keyword_hits`
/// downcast against this type to route to `WebLookupError::RateLimited`
/// (WEB-025) instead of the generic `NetworkError`.
#[derive(Debug, thiserror::Error)]
#[error("OpenFIGI rate-limit (HTTP 429)")]
struct RateLimitedError;

// ---------------------------------------------------------------------------
// OpenFigiClient trait (allows test mocking per B26)
// ---------------------------------------------------------------------------

/// Abstraction over the OpenFIGI HTTP API. Concrete production implementation
/// is [`ReqwestOpenFigiClient`]; tests use the `mockall`-generated mock.
#[cfg_attr(test, mockall::automock)]
#[async_trait]
pub trait OpenFigiClient: Send + Sync {
    /// `/v3/mapping` with `idType=ID_ISIN` (WEB-014).
    async fn map_isin(&self, isin: &str) -> Result<Vec<RawFigiHit>>;

    /// `/v3/search` keyword endpoint. No request-time securityType filter —
    /// hits are classified post-response and ranked by the priority sort.
    async fn search_keyword(&self, query: &str) -> Result<Vec<RawFigiHit>>;

    /// Batched `/v3/mapping` call with `idType=ID_BB_GLOBAL_SHARE_CLASS_LEVEL`,
    /// returning all known listings for each share class (WEB-050 step 4).
    /// Result order matches the input id order.
    async fn map_share_classes(&self, ids: &[String]) -> Result<Vec<Vec<RawFigiHit>>>;
}

// ---------------------------------------------------------------------------
// AssetWebLookupUseCase
// ---------------------------------------------------------------------------

/// Orchestrates the OpenFIGI lookup: routes the query (WEB-014), fans out to
/// the share-class-mapping endpoint on the keyword path (WEB-050), then hands
/// the raw hits to [`primary_listing_processor::process_hits`] for dedup and
/// primary-listing pick. The final result is truncated to 30 entries (WEB-022).
pub struct AssetWebLookupUseCase {
    client: Arc<dyn OpenFigiClient>,
}

impl AssetWebLookupUseCase {
    /// Creates a new use case backed by the provided [`OpenFigiClient`].
    pub fn new(client: Arc<dyn OpenFigiClient>) -> Self {
        Self { client }
    }

    /// Searches OpenFIGI for instruments matching `query` along the explicit
    /// `mode` path (WEB-014). The ISIN path validates the query against ISO 6166
    /// (WEB-016) before any HTTP call; the keyword path normalizes diacritics
    /// (WEB-015) and issues a second HTTP call (WEB-050) to enrich each unique
    /// share class with its full set of listings, so primary venues missing
    /// from `/v3/search` (notably Euronext Paris for European stocks) are
    /// surfaced.
    ///
    /// Client errors are routed by [`translate_client_error`] (WEB-025): HTTP 429
    /// → `RateLimited`, everything else → `NetworkError`. ISIN format failures
    /// surface as `InvalidIsinFormat` with no HTTP call made. The full diagnostic
    /// chain is preserved server-side via `tracing::warn!`.
    pub async fn search(
        &self,
        query: String,
        mode: LookupMode,
    ) -> StdResult<Vec<AssetLookupResult>, WebLookupError> {
        match mode {
            LookupMode::Isin => {
                let normalized_isin =
                    validate_isin(&query).map_err(|_| WebLookupError::InvalidIsinFormat)?;
                let ctx = QueryContext {
                    isin: Some(normalized_isin.clone()),
                };
                let raw_hits = self.client.map_isin(&normalized_isin).await.map_err(|e| {
                    translate_client_error(e, &normalized_isin, "search: ISIN lookup")
                })?;
                let mut results = primary_listing_processor::process_hits(raw_hits, &ctx);
                results.truncate(30);
                Ok(results)
            }
            LookupMode::Keyword => {
                let normalized = normalize_query(query.trim());
                let ctx = QueryContext { isin: None };
                let raw_hits = self.collect_keyword_hits(&normalized).await?;
                let mut results = primary_listing_processor::process_hits(raw_hits, &ctx);
                results.truncate(30);
                Ok(results)
            }
        }
    }

    /// Keyword path (WEB-050): does the initial `/v3/search` call, collects the
    /// unique non-null `share_class_figi` values, then batches them into a
    /// single `/v3/mapping` call. Listings returned by mapping replace the
    /// initial keyword hits for each share class (mapping is the authoritative
    /// list of all venues for a share class). Hits with a null share class
    /// pass through to the processor, which drops them.
    async fn collect_keyword_hits(
        &self,
        query: &str,
    ) -> StdResult<Vec<RawFigiHit>, WebLookupError> {
        let initial = self.client.search_keyword(query).await.map_err(|e| {
            translate_client_error(e, query, "collect_keyword_hits: search_keyword")
        })?;
        let mut seen: std::collections::HashSet<&str> = std::collections::HashSet::new();
        let mut share_class_ids: Vec<String> = Vec::new();
        for hit in &initial {
            if let Some(id) = hit.share_class_figi.as_deref() {
                if seen.insert(id) {
                    share_class_ids.push(id.to_string());
                }
            }
        }
        if share_class_ids.is_empty() {
            return Ok(initial);
        }
        let enriched = self
            .client
            .map_share_classes(&share_class_ids)
            .await
            .map_err(|e| {
                translate_client_error(e, query, "collect_keyword_hits: map_share_classes")
            })?;
        Ok(enriched.into_iter().flatten().collect())
    }
}

// ---------------------------------------------------------------------------
// Query normalization (WEB-015)
// ---------------------------------------------------------------------------

/// Strips Latin diacritics from a query before sending it to OpenFIGI (WEB-015).
///
/// OpenFIGI's name index is unaccented — `"Société Générale"` returns 0 hits
/// while `"Societe Generale"` returns 100. Normalizing the query upfront makes
/// the search behave the way users expect when typing names with accents.
///
/// Implementation: Unicode NFD decomposition then drop combining marks. Handles
/// the full Latin diacritic range (é/è/ê/ç/à/ô/ñ/ü/…) without a hardcoded
/// table. ISIN inputs are unaffected (no combining marks in ASCII-alphanumeric).
fn normalize_query(s: &str) -> String {
    s.nfd().filter(|c| !is_combining_mark(*c)).collect()
}

// ---------------------------------------------------------------------------
// OpenFIGI HTTP response types (private deserialization structs)
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct OpenFigiHit {
    name: String,
    ticker: Option<String>,
    #[serde(rename = "securityType")]
    security_type: Option<String>,
    currency: Option<String>,
    #[serde(rename = "exchCode")]
    exchange_code: Option<String>,
    #[serde(rename = "micCode")]
    mic_code: Option<String>,
    #[serde(rename = "shareClassFIGI")]
    share_class_figi: Option<String>,
}

/// One item in the `/v3/mapping` response array.
#[derive(Deserialize)]
struct MappingResultItem {
    data: Option<Vec<OpenFigiHit>>,
}

/// The `/v3/search` response envelope.
#[derive(Deserialize)]
struct SearchResponse {
    data: Vec<OpenFigiHit>,
}

// ---------------------------------------------------------------------------
// ReqwestOpenFigiClient — production HTTP implementation
// ---------------------------------------------------------------------------

const MAP_URL: &str = "https://api.openfigi.com/v3/mapping";
const SEARCH_URL: &str = "https://api.openfigi.com/v3/search";

/// Production [`OpenFigiClient`] backed by `reqwest` with rustls (WEB-021 — no
/// API key).
pub struct ReqwestOpenFigiClient {
    client: reqwest::Client,
    map_url: String,
    search_url: String,
}

impl Default for ReqwestOpenFigiClient {
    fn default() -> Self {
        Self::new()
    }
}

impl ReqwestOpenFigiClient {
    /// Creates a new client using the system's default TLS configuration.
    pub fn new() -> Self {
        Self {
            client: reqwest::Client::new(),
            map_url: MAP_URL.to_string(),
            search_url: SEARCH_URL.to_string(),
        }
    }
}

/// WEB-025 — the answer of OpenFIGI when it can be read: a 429 is the rate limit, any
/// other status that is not a success is a failure naming `what` was asked.
fn readable(response: reqwest::Response, what: &str) -> Result<reqwest::Response> {
    if response.status() == StatusCode::TOO_MANY_REQUESTS {
        return Err(anyhow::Error::from(RateLimitedError));
    }
    if !response.status().is_success() {
        anyhow::bail!("OpenFIGI {what} returned {}", response.status());
    }
    Ok(response)
}

#[async_trait]
impl OpenFigiClient for ReqwestOpenFigiClient {
    async fn map_isin(&self, isin: &str) -> Result<Vec<RawFigiHit>> {
        let body = serde_json::json!([{"idType": "ID_ISIN", "idValue": isin}]);
        let resp = self
            .client
            .post(&self.map_url)
            .json(&body)
            .send()
            .await
            .with_context(|| format!("OpenFIGI ISIN mapping request failed for ISIN: {isin}"))?;

        let resp = readable(resp, "mapping")?;

        let items: Vec<MappingResultItem> = resp
            .json()
            .await
            .context("failed to deserialize OpenFIGI mapping response")?;
        Ok(items
            .into_iter()
            .flat_map(|item| item.data.unwrap_or_default())
            .map(hit_to_raw)
            .collect())
    }

    async fn search_keyword(&self, query: &str) -> Result<Vec<RawFigiHit>> {
        // OpenFIGI's search accepts only a single securityType string (not an
        // array), so post-classification via map_security_type plus the
        // priority sort handles the broader asset-class coverage instead of
        // a request-time filter.
        let body = serde_json::json!({
            "query": query,
        });
        let resp = self
            .client
            .post(&self.search_url)
            .json(&body)
            .send()
            .await
            .context("OpenFIGI keyword search request failed")?;

        let resp = readable(resp, "search")?;

        let search_resp: SearchResponse = resp
            .json()
            .await
            .context("failed to deserialize OpenFIGI search response")?;
        Ok(search_resp.data.into_iter().map(hit_to_raw).collect())
    }

    async fn map_share_classes(&self, ids: &[String]) -> Result<Vec<Vec<RawFigiHit>>> {
        let body: Vec<_> = ids
            .iter()
            .map(|id| {
                serde_json::json!({
                    "idType": "ID_BB_GLOBAL_SHARE_CLASS_LEVEL",
                    "idValue": id,
                })
            })
            .collect();
        let resp = self
            .client
            .post(&self.map_url)
            .json(&body)
            .send()
            .await
            .context("OpenFIGI share-class mapping request failed")?;

        let resp = readable(resp, "share-class mapping")?;

        let items: Vec<MappingResultItem> = resp
            .json()
            .await
            .context("failed to deserialize OpenFIGI share-class mapping response")?;
        Ok(items
            .into_iter()
            .map(|item| {
                item.data
                    .unwrap_or_default()
                    .into_iter()
                    .map(hit_to_raw)
                    .collect()
            })
            .collect())
    }
}

fn hit_to_raw(h: OpenFigiHit) -> RawFigiHit {
    RawFigiHit {
        name: h.name,
        ticker: h.ticker,
        security_type: h.security_type,
        currency: h.currency,
        exchange_code: h.exchange_code,
        mic_code: h.mic_code,
        share_class_figi: h.share_class_figi,
    }
}

// ---------------------------------------------------------------------------
// Application-layer translation
// ---------------------------------------------------------------------------

/// Routes a client error to the right [`WebLookupError`] variant
/// (WEB-025): `RateLimitedError` → `RateLimited` (transient, user-recoverable);
/// every other error → `NetworkError`. The full diagnostic chain is preserved
/// server-side via `tracing::warn!`.
fn translate_client_error(err: anyhow::Error, query: &str, site: &str) -> WebLookupError {
    if err.downcast_ref::<RateLimitedError>().is_some() {
        tracing::warn!(
            target: BACKEND,
            site, query = %query,
            "web lookup rate-limited (WEB-025)",
        );
        WebLookupError::RateLimited
    } else {
        tracing::warn!(
            target: BACKEND,
            site, query = %query,
            err = ?err,
            "web lookup failed (WEB-025)",
        );
        WebLookupError::NetworkError
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "orchestrator_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "orchestrator_openfigi_client_tests.rs"]
mod openfigi_client_tests;
