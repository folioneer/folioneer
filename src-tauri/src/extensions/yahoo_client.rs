use crate::context::asset::{DatedClose, DatedSplitFactor, PriceProvider, Quote};
use anyhow::{anyhow, Context, Result};
use async_trait::async_trait;
use std::time::Duration;

/// Yahoo Finance chart endpoint (ADR-024). Keyless, no proof-of-work; returns
/// JSON with the latest price in `chart.result[0].meta`. The `/v8/chart/` path
/// does not require the cookie/"crumb" handshake of Yahoo's `/v7/quote` endpoint.
const YAHOO_CHART_URL: &str = "https://query1.finance.yahoo.com/v8/finance/chart/";
/// Yahoo rejects the default reqwest user agent; present a browser-like one.
const USER_AGENT: &str = "Mozilla/5.0";
const REQUEST_TIMEOUT_SECS: u64 = 10;
const SECONDS_PER_DAY: i64 = 86_400;
const MICROS_PER_UNIT: f64 = 1_000_000.0;
/// Minor-unit divisor for pence/cents/agorot quotes (MKT-125).
const MINOR_UNIT_DIVISOR: f64 = 100.0;
/// The largest term of a split ratio taken as data; anything larger is provider garbage.
const MAX_SPLIT_TERM: f64 = 1_000_000.0;

/// Production [`PriceProvider`] backed by the keyless Yahoo Finance chart endpoint
/// (ADR-024).
pub(super) struct ReqwestYahooClient {
    client: reqwest::Client,
}

impl ReqwestYahooClient {
    /// Creates a new client with a 10-second per-request timeout. Fails only if
    /// the TLS backend cannot be initialised — an unrecoverable environment
    /// fault surfaced at startup rather than panicked on.
    pub(super) fn new() -> Result<Self> {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(REQUEST_TIMEOUT_SECS))
            .build()
            .context("building the Yahoo Finance HTTP client")?;
        Ok(Self { client })
    }
}

#[async_trait]
impl PriceProvider for ReqwestYahooClient {
    async fn fetch_price(&self, symbol: &str) -> Result<Option<Quote>> {
        let url = format!("{YAHOO_CHART_URL}{symbol}?interval=1d&range=1d");
        let response = self
            .client
            .get(&url)
            .header(reqwest::header::USER_AGENT, USER_AGENT)
            .send()
            .await
            .with_context(|| format!("Yahoo fetch request failed for symbol: {symbol}"))?;
        // Yahoo returns 200 with a JSON `chart.error` for an unknown symbol; only a
        // genuine transport failure is a non-success status.
        if !response.status().is_success() {
            anyhow::bail!("Yahoo returned status {} for {symbol}", response.status());
        }
        let body = crate::shared::infrastructure::http::read_capped_text(response)
            .await
            .with_context(|| format!("Yahoo response read failed for symbol: {symbol}"))?;
        parse_quote(&body)
            .with_context(|| format!("Yahoo response parse failed for symbol: {symbol}"))
    }

    /// Fetches the daily-close series for the scheduled-fetch backfill window
    /// (SPF-030/031) via `/v8/chart/?period1=…&period2=…&interval=1d`. Yahoo's `close`
    /// is divided by every later split, so the splits since `from` are requested too and
    /// each close is multiplied back to its price as traded (MKT-193A).
    async fn fetch_daily_closes(
        &self,
        symbol: &str,
        from: &str,
        to: &str,
    ) -> anyhow::Result<Option<Vec<DatedClose>>> {
        let period1 = utc_day_start_epoch_seconds(from)?;
        // period2 is the end of `to` (23:59:59 UTC) so the range is inclusive.
        let period2 = utc_day_start_epoch_seconds(to)? + SECONDS_PER_DAY - 1;
        let url =
            format!("{YAHOO_CHART_URL}{symbol}?period1={period1}&period2={period2}&interval=1d");
        let response = self
            .client
            .get(&url)
            .header(reqwest::header::USER_AGENT, USER_AGENT)
            .send()
            .await
            .with_context(|| format!("Yahoo daily-close request failed for symbol: {symbol}"))?;
        // Yahoo returns 200 with a JSON `chart.error` for an unknown symbol; only a
        // genuine transport failure is a non-success status.
        if !response.status().is_success() {
            anyhow::bail!("Yahoo returned status {} for {symbol}", response.status());
        }
        let body = crate::shared::infrastructure::http::read_capped_text(response)
            .await
            .with_context(|| {
                format!("Yahoo daily-close response read failed for symbol: {symbol}")
            })?;
        let Some(closes) = parse_daily_closes(&body).with_context(|| {
            format!("Yahoo daily-close response parse failed for symbol: {symbol}")
        })?
        else {
            return Ok(None);
        };
        if closes.is_empty() {
            return Ok(Some(closes));
        }
        let splits = self.fetch_splits_since(symbol, period1).await?;
        unadjust_for_later_splits(closes, &splits)
            .map(Some)
            .with_context(|| format!("Yahoo split adjustment failed for symbol: {symbol}"))
    }

    /// MKT-230 — the splits Yahoo reports from `from` through today, oldest first, as
    /// split factors new : old.
    async fn fetch_splits(&self, symbol: &str, from: &str) -> Result<Vec<DatedSplitFactor>> {
        let period1 = utc_day_start_epoch_seconds(from)?;
        let splits = self.fetch_splits_since(symbol, period1).await?;
        Ok(splits.iter().map(dated_split_factor).collect())
    }
}

/// A split Yahoo reports as the core's split factor (MKT-230): both terms are capped at
/// [`MAX_SPLIT_TERM`] when read, so they fit.
fn dated_split_factor(split: &YahooSplit) -> DatedSplitFactor {
    DatedSplitFactor {
        date: split.date.clone(),
        new: split.numerator as i64,
        old: split.denominator as i64,
    }
}

impl ReqwestYahooClient {
    /// The splits Yahoo reports from `period1` to now, in one request of monthly bars:
    /// a close is adjusted for every later split, those after the window included, and
    /// a daily series up to now would outgrow the response cap.
    async fn fetch_splits_since(&self, symbol: &str, period1: i64) -> Result<Vec<YahooSplit>> {
        let period2 = chrono::Utc::now().timestamp();
        let url = format!(
            "{YAHOO_CHART_URL}{symbol}?period1={period1}&period2={period2}&interval=1mo&events=splits"
        );
        let response = self
            .client
            .get(&url)
            .header(reqwest::header::USER_AGENT, USER_AGENT)
            .send()
            .await
            .with_context(|| format!("Yahoo split request failed for symbol: {symbol}"))?;
        if !response.status().is_success() {
            anyhow::bail!("Yahoo returned status {} for {symbol}", response.status());
        }
        let body = crate::shared::infrastructure::http::read_capped_text(response)
            .await
            .with_context(|| format!("Yahoo split response read failed for symbol: {symbol}"))?;
        parse_splits(&body)
            .with_context(|| format!("Yahoo split response parse failed for symbol: {symbol}"))
    }
}

/// A split Yahoo reports: its exchange-local date and its ratio, `numerator` new shares
/// for `denominator` old ones (20-for-1 is 20/1, a 1-for-10 reverse split 1/10).
#[derive(Debug, Clone, PartialEq, Eq)]
struct YahooSplit {
    date: String,
    numerator: i128,
    denominator: i128,
}

/// Yahoo `/v8/chart/` response shape — only the fields we consume.
#[derive(serde::Deserialize)]
struct ChartEnvelope {
    chart: Chart,
}

#[derive(serde::Deserialize)]
struct Chart {
    result: Option<Vec<ChartResult>>,
    // Present (non-null) for an unknown / delisted symbol; its presence alone is
    // the skip signal (MKT-114), so the inner `{code, description}` is not modeled.
    error: Option<serde_json::Value>,
}

#[derive(serde::Deserialize)]
struct ChartResult {
    meta: Meta,
    /// UNIX timestamps, one per trading day in the requested range (SPF-030/031).
    /// Absent for the single-quote `parse_quote` request shape.
    timestamp: Option<Vec<i64>>,
    /// Parallel `close[]` series lives under `indicators.quote[0]`.
    indicators: Option<Indicators>,
    /// Present with `events=splits`: the splits in the requested range.
    events: Option<Events>,
}

#[derive(serde::Deserialize)]
struct Events {
    /// Keyed by the split's timestamp; the value carries it again.
    #[serde(default)]
    splits: std::collections::HashMap<String, SplitEvent>,
}

#[derive(serde::Deserialize)]
struct SplitEvent {
    date: i64,
    numerator: f64,
    denominator: f64,
}

#[derive(serde::Deserialize)]
struct Indicators {
    quote: Vec<QuoteSeries>,
}

#[derive(serde::Deserialize)]
struct QuoteSeries {
    /// Daily close, parallel to `ChartResult::timestamp`. `null` for a
    /// non-trading day within the requested range (SPF-032). Absent entirely
    /// (`"quote":[{}]`) for a thinly-traded listing with no bars in the
    /// window — the meta price is still usable, so the field must not make
    /// deserialization fail.
    #[serde(default)]
    close: Vec<Option<f64>>,
}

#[derive(serde::Deserialize)]
struct Meta {
    #[serde(rename = "regularMarketPrice")]
    regular_market_price: Option<f64>,
    currency: Option<String>,
    #[serde(rename = "regularMarketTime")]
    regular_market_time: Option<i64>,
    gmtoffset: Option<i64>,
}

/// Parses the latest quote from a Yahoo chart JSON body.
///
/// - `Ok(Some(quote))` — usable price (normalized to the major ISO unit per
///   MKT-125) with its observation date.
/// - `Ok(None)` — symbol not found (`chart.error` present) or no price in the
///   response; a quiet per-asset skip (MKT-114).
/// - `Err(_)` — malformed JSON or an anomalous (non-finite / non-positive) price.
fn parse_quote(body: &str) -> Result<Option<Quote>> {
    let envelope: ChartEnvelope =
        serde_json::from_str(body).context("Yahoo chart JSON parse failed")?;
    // Unknown / delisted symbol — Yahoo populates `error` and nulls `result`.
    if envelope.chart.error.is_some() {
        return Ok(None);
    }
    let Some(meta) = envelope
        .chart
        .result
        .and_then(|mut results| results.drain(..).next())
        .map(|r| r.meta)
    else {
        return Ok(None);
    };
    let Some(raw_price) = meta.regular_market_price else {
        return Ok(None);
    };
    // MKT-125 — pence/cents/agorot quotes are divided by 100 to the major ISO unit.
    let price = normalize_minor_unit(raw_price, meta.currency.as_deref());
    if !price.is_finite() || price <= 0.0 {
        return Err(anyhow!(
            "Yahoo price is non-finite or non-positive: {price}"
        ));
    }
    // Observation date (MKT-117): the regular-market timestamp shifted to the
    // exchange-local calendar date via gmtoffset. Validation/fallback is the
    // dispatcher's job (MKT-118); this forwards the raw date or `None`.
    let date = match meta.regular_market_time {
        Some(ts) => chrono::DateTime::from_timestamp(ts + meta.gmtoffset.unwrap_or(0), 0)
            .map(|dt| dt.naive_utc().date().format("%Y-%m-%d").to_string()),
        None => None,
    };
    Ok(Some(Quote {
        price: (price * MICROS_PER_UNIT).round() as i64,
        date,
    }))
}

/// MKT-125 — converts a price quoted in a currency's minor unit to its major ISO
/// unit. Yahoo reports London in `GBp` (pence), Johannesburg in `ZAc` (cents),
/// Tel Aviv in `ILA` (agorot). Any other currency is treated as already major.
fn normalize_minor_unit(price: f64, currency: Option<&str>) -> f64 {
    match currency {
        Some("GBp") | Some("ZAc") | Some("ILA") => price / MINOR_UNIT_DIVISOR,
        _ => price,
    }
}

/// Parses the daily-close series from a Yahoo chart JSON body covering a date
/// range (SPF-030/031).
///
/// - `Ok(Some(closes))` — the symbol is known: one [`DatedClose`] per completed
///   trading day in the response (MKT-125 sub-unit normalization applied);
///   non-trading days are simply absent from `timestamp[]`/`close[]` (SPF-032),
///   so a window without a trading day yields an empty series (MKT-196).
/// - `Ok(None)` — unknown/delisted symbol (`chart.error` present, MKT-114, MKT-196).
/// - `Err(_)` — malformed JSON.
fn parse_daily_closes(body: &str) -> Result<Option<Vec<DatedClose>>> {
    let envelope: ChartEnvelope =
        serde_json::from_str(body).context("Yahoo chart JSON parse failed")?;
    // Unknown / delisted symbol — Yahoo populates `error` and nulls `result` (MKT-114).
    if envelope.chart.error.is_some() {
        return Ok(None);
    }
    let Some(result) = envelope
        .chart
        .result
        .and_then(|mut results| results.drain(..).next())
    else {
        return Ok(Some(Vec::new()));
    };
    // Dates are the exchange-local calendar day via gmtoffset, UTC when absent
    // (same convention as `parse_quote`, MKT-117).
    let gmtoffset = result.meta.gmtoffset.unwrap_or(0);
    let currency = result.meta.currency;
    let timestamps = result.timestamp.unwrap_or_default();
    let close_series = result
        .indicators
        .and_then(|indicators| indicators.quote.into_iter().next())
        .map(|series| series.close)
        .unwrap_or_default();
    let mut daily_closes = Vec::new();
    for (timestamp, close) in timestamps.into_iter().zip(close_series) {
        // SPF-032 — a null close (non-trading day) produces no row.
        let Some(raw_close) = close else {
            continue;
        };
        // A non-finite or non-positive close is provider garbage, not data —
        // skipped like a null close (same guard as `parse_quote`, MKT-021).
        if !raw_close.is_finite() || raw_close <= 0.0 {
            continue;
        }
        // MKT-125 — pence/cents/agorot quotes are divided by 100 to the major ISO unit.
        let price = normalize_minor_unit(raw_close, currency.as_deref());
        let Some(date) = chrono::DateTime::from_timestamp(timestamp + gmtoffset, 0)
            .map(|datetime| datetime.naive_utc().date().format("%Y-%m-%d").to_string())
        else {
            continue;
        };
        daily_closes.push(DatedClose {
            date,
            price: (price * MICROS_PER_UNIT).round() as i64,
        });
    }
    Ok(Some(daily_closes))
}

/// Parses the splits of a Yahoo chart JSON body requested with `events=splits`. An answer that
/// carries an error, or no result, is a failed request and never "no split"; a range without a
/// split reports none. A ratio that is not two whole numbers from 1 to [`MAX_SPLIT_TERM`] is
/// provider garbage: the series fails rather than leave the closes before it adjusted
/// (MKT-193B).
fn parse_splits(body: &str) -> Result<Vec<YahooSplit>> {
    let envelope: ChartEnvelope =
        serde_json::from_str(body).context("Yahoo chart JSON parse failed")?;
    if let Some(error) = envelope.chart.error {
        anyhow::bail!("Yahoo answered a split request with an error: {error}");
    }
    let result = envelope
        .chart
        .result
        .and_then(|mut results| results.drain(..).next())
        .context("Yahoo answered a split request with no result")?;
    let gmtoffset = result.meta.gmtoffset.unwrap_or(0);
    let mut splits: Vec<YahooSplit> = result
        .events
        .into_iter()
        .flat_map(|events| events.splits.into_values())
        .map(|event| {
            let whole = |v: f64| {
                (v.is_finite() && (1.0..=MAX_SPLIT_TERM).contains(&v) && v.fract() == 0.0)
                    .then_some(v as i128)
                    .ok_or_else(|| anyhow!("Yahoo split ratio out of range: {v}"))
            };
            let date = chrono::DateTime::from_timestamp(event.date + gmtoffset, 0)
                .ok_or_else(|| anyhow!("Yahoo split date out of range: {}", event.date))?
                .naive_utc()
                .date()
                .format("%Y-%m-%d")
                .to_string();
            Ok(YahooSplit {
                date,
                numerator: whole(event.numerator)?,
                denominator: whole(event.denominator)?,
            })
        })
        .collect::<Result<_>>()?;
    splits.sort_by(|a, b| a.date.cmp(&b.date));
    Ok(splits)
}

/// MKT-193A — each close back to its price as traded: multiplied by the ratio of every
/// split dated after it, two splits compounding. A close on or after a split's date is
/// already in post-split terms and is left as it is. A factor or a result that does
/// not fit fails the series rather than store a wrong price.
fn unadjust_for_later_splits(
    closes: Vec<DatedClose>,
    splits: &[YahooSplit],
) -> Result<Vec<DatedClose>> {
    closes
        .into_iter()
        .map(|close| {
            let overflow = || anyhow!("split factor overflows the close of {}", close.date);
            let (numerator, denominator) = splits
                .iter()
                .filter(|split| split.date > close.date)
                .try_fold((1_i128, 1_i128), |(n, d), split| {
                    Some((
                        n.checked_mul(split.numerator)?,
                        d.checked_mul(split.denominator)?,
                    ))
                })
                .ok_or_else(overflow)?;
            let scaled = (close.price as i128)
                .checked_mul(numerator)
                .ok_or_else(overflow)?;
            // Rounded half up to the micro: the closes are positive.
            let price = scaled.checked_add(denominator / 2).ok_or_else(overflow)? / denominator;
            let price = i64::try_from(price).map_err(|_| overflow())?;
            Ok(DatedClose {
                date: close.date,
                price,
            })
        })
        .collect()
}

/// Epoch seconds at 00:00:00 UTC on the given ISO `yyyy-mm-dd` date.
fn utc_day_start_epoch_seconds(date: &str) -> Result<i64> {
    let parsed = chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d")
        .with_context(|| format!("invalid ISO date: {date}"))?;
    Ok(parsed
        .and_time(chrono::NaiveTime::MIN)
        .and_utc()
        .timestamp())
}

#[cfg(test)]
#[path = "yahoo_client_tests.rs"]
mod tests;
