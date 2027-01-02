use super::*;
use crate::shared::domain::iso_date::day;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

/// What Yahoo answered for a symbol it does not know, recorded on 2026-12-28: a 404.
const UNKNOWN_SYMBOL: &str = r#"{"chart":{"result":null,"error":{"code":"Not Found","description":"No data found, symbol may be delisted"}}}"#;

/// 2026-12-31T23:00:00Z, after every session the bodies below describe.
const SESSION_ENDED: i64 = 1_798_758_000;

/// A client whose address is a local server answering its one request with `status` and `body`.
async fn client_answered(status: &'static str, body: &'static str) -> ReqwestYahooClient {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let address = listener.local_addr().expect("address");
    tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.expect("accept");
        let mut request = vec![0; 8192];
        let _ = stream.read(&mut request).await.expect("read");
        let response = format!(
            "HTTP/1.1 {status}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
            body.len()
        );
        stream.write_all(response.as_bytes()).await.expect("write");
    });
    ReqwestYahooClient {
        client: reqwest::Client::builder()
            .no_proxy()
            .build()
            .expect("client"),
        chart_url: format!("http://{address}/chart/"),
    }
}

// MKT-220 — the window's fetch and the scheduled one ask for a price or for daily closes, the
// price history for daily closes: a symbol Yahoo does not know is an answer without a price.
#[tokio::test]
async fn mkt_220_an_unknown_symbol_has_no_price_and_no_daily_close() {
    let asked = client_answered("404 Not Found", UNKNOWN_SYMBOL).await;
    let quote = asked.fetch_price("NOPE").await.expect("an answer");
    let asked = client_answered("404 Not Found", UNKNOWN_SYMBOL).await;
    let closes = asked
        .fetch_daily_closes("NOPE", day("2026-12-01"), day("2026-12-28"))
        .await
        .expect("an answer");
    assert_eq!(quote, None);
    assert_eq!(closes, None);
}

// MKT-220 — a provider that fails is told as such, by the price and by the daily closes.
#[tokio::test]
async fn mkt_220_a_provider_that_fails_is_a_failure() {
    let asked = client_answered("502 Bad Gateway", UNKNOWN_SYMBOL).await;
    let quote = asked.fetch_price("AAPL").await;
    let asked = client_answered("429 Too Many Requests", "Too Many Requests").await;
    let closes = asked
        .fetch_daily_closes("AAPL", day("2026-12-01"), day("2026-12-28"))
        .await;
    assert!(quote.is_err());
    assert!(closes.is_err());
}

// MKT-102/117 — a US quote: price to micros, date from the regular-market timestamp.
#[test]
fn parses_us_quote_price_and_date() {
    // regularMarketTime 1781294401 + gmtoffset -14400 → 2026-06-12 (EDT date).
    let body = r#"{"chart":{"result":[{"meta":{"currency":"USD","symbol":"AAPL","regularMarketPrice":291.13,"regularMarketTime":1781294401,"gmtoffset":-14400}}],"error":null}}"#;
    let quote = parse_quote(body).unwrap().expect("a usable quote");
    assert_eq!(quote.price, 291_130_000);
    assert_eq!(quote.date, Some(day("2026-06-12")));
}

// MKT-125 — a London (LSE) quote in GBp is divided by 100 to GBP.
#[test]
fn normalizes_gbp_pence_to_pounds() {
    let body = r#"{"chart":{"result":[{"meta":{"currency":"GBp","symbol":"VOD.L","regularMarketPrice":115.75,"regularMarketTime":1781287549,"gmtoffset":3600}}],"error":null}}"#;
    let quote = parse_quote(body).unwrap().expect("a usable quote");
    // 115.75 GBp = 1.1575 GBP → 1_157_500 micros.
    assert_eq!(quote.price, 1_157_500);
}

// MKT-125 — a major-ISO currency (USD) is stored unchanged (no division).
#[test]
fn major_currency_unchanged() {
    assert_eq!(normalize_minor_unit(291.13, Some("USD")), 291.13);
    assert_eq!(normalize_minor_unit(115.75, Some("GBp")), 1.1575);
    assert_eq!(normalize_minor_unit(50.0, Some("ZAc")), 0.5);
    assert_eq!(normalize_minor_unit(1234.0, Some("ILA")), 12.34);
}

// MKT-114 — an unknown symbol (chart.error present) is a quiet skip (Ok(None)).
#[test]
fn unknown_symbol_returns_ok_none() {
    let body = r#"{"chart":{"result":null,"error":{"code":"Not Found","description":"No data found, symbol may be delisted"}}}"#;
    assert_eq!(parse_quote(body).unwrap(), None);
}

// MKT-220 — any other failure stays the provider's: a 404 from something in between, a
// refusal or an outage, whatever its body.
#[test]
fn mkt_220_any_other_status_is_a_failure_of_the_provider() {
    let unknown = r#"{"chart":{"result":null,"error":{"code":"Not Found","description":""}}}"#;
    let other = r#"{"chart":{"result":null,"error":{"code":"Unauthorized","description":""}}}"#;
    assert!(!is_an_answer(
        reqwest::StatusCode::NOT_FOUND,
        "<html>404</html>"
    ));
    assert!(!is_an_answer(reqwest::StatusCode::NOT_FOUND, other));
    assert!(!is_an_answer(
        reqwest::StatusCode::TOO_MANY_REQUESTS,
        unknown
    ));
    assert!(!is_an_answer(reqwest::StatusCode::BAD_GATEWAY, unknown));
}

// No price in the response (null regularMarketPrice) is a quiet skip.
#[test]
fn missing_price_returns_ok_none() {
    let body = r#"{"chart":{"result":[{"meta":{"currency":"USD","symbol":"AAPL"}}],"error":null}}"#;
    assert_eq!(parse_quote(body).unwrap(), None);
}

// A thinly-traded listing with no bars in the window carries an EMPTY bar
// series (`"quote":[{}]`) next to a usable meta price — the price must
// parse (real-world shape: a Frankfurt-listed mutual fund).
#[test]
fn parses_meta_price_when_bar_series_is_empty() {
    let body = r#"{"chart":{"result":[{"meta":{"currency":"EUR","symbol":"0P0001RJOO.F","instrumentType":"MUTUALFUND","regularMarketPrice":136.29,"regularMarketTime":1784836800,"gmtoffset":7200},"indicators":{"quote":[{}],"adjclose":[{}]}}],"error":null}}"#;
    let quote = parse_quote(body).unwrap().expect("a usable quote");
    assert_eq!(quote.price, 136_290_000);
    assert_eq!(quote.date, Some(day("2026-07-23")));
}

// The same empty-bar-series shape in a range response yields zero daily
// closes instead of a parse error (the scheduled fetch skips quietly).
#[test]
fn empty_bar_series_yields_no_daily_closes() {
    let body = r#"{"chart":{"result":[{"meta":{"currency":"EUR","symbol":"0P0001RJOO.F","gmtoffset":7200},"indicators":{"quote":[{}],"adjclose":[{}]}}],"error":null}}"#;
    assert!(parse_daily_closes(body, SESSION_ENDED)
        .unwrap()
        .expect("known symbol")
        .is_empty());
}

// A timestamp without gmtoffset still yields a date (offset defaults to 0/UTC).
#[test]
fn timestamp_without_gmtoffset_uses_utc() {
    let body = r#"{"chart":{"result":[{"meta":{"currency":"USD","symbol":"AAPL","regularMarketPrice":100.0,"regularMarketTime":1781294401}}],"error":null}}"#;
    let quote = parse_quote(body).unwrap().expect("a usable quote");
    assert!(quote.date.is_some());
}

// Malformed JSON is an Err.
#[test]
fn malformed_json_returns_err() {
    assert!(parse_quote("not json {{").is_err());
}

// A non-positive price from an anomalous feed is rejected.
#[test]
fn rejects_non_positive_price() {
    let body = r#"{"chart":{"result":[{"meta":{"currency":"USD","symbol":"AAPL","regularMarketPrice":0.0,"regularMarketTime":1781294401,"gmtoffset":0}}],"error":null}}"#;
    assert!(parse_quote(body).is_err());
}

// -------------------------------------------------------------------------
// parse_daily_closes (SPF-030/031/032/125)
// -------------------------------------------------------------------------

// SPF-030/031 — a normal 3-day US range parses one DatedClose per trading day.
#[test]
fn parses_a_daily_close_series() {
    let body = r#"{"chart":{"result":[{
        "meta":{"currency":"USD","symbol":"AAPL"},
        "timestamp":[1781121600,1781208000,1781294400],
        "indicators":{"quote":[{"close":[290.0,291.0,292.0]}]}
    }],"error":null}}"#;
    let closes = parse_daily_closes(body, SESSION_ENDED)
        .unwrap()
        .expect("known symbol");
    assert_eq!(closes.len(), 3, "one DatedClose per trading day");
    assert_eq!(closes[0].price, 290_000_000);
    assert_eq!(closes[2].price, 292_000_000);
}

// SPF-032 — a `null` close (non-trading day inside the requested range)
// produces no row for that day; the day is simply absent from the result.
#[test]
fn null_close_entries_produce_no_row() {
    let body = r#"{"chart":{"result":[{
        "meta":{"currency":"USD","symbol":"AAPL"},
        "timestamp":[1781121600,1781208000,1781294400],
        "indicators":{"quote":[{"close":[290.0,null,292.0]}]}
    }],"error":null}}"#;
    let closes = parse_daily_closes(body, SESSION_ENDED)
        .unwrap()
        .expect("known symbol");
    assert_eq!(
        closes.len(),
        2,
        "the null day must not produce a row (SPF-032)"
    );
}

// SPF-033 — a trading day still in progress at the run may carry a null (or
// absent) close in the chart series: only the completed days produce rows;
// the in-progress day is written by the next run through the backfill.
#[test]
fn in_progress_trading_day_contributes_only_completed_closes() {
    let body = r#"{"chart":{"result":[{
        "meta":{"currency":"USD","symbol":"AAPL"},
        "timestamp":[1780948800,1781121600,1781208000],
        "indicators":{"quote":[{"close":[290.0,292.5,null]}]}
    }],"error":null}}"#;
    let closes = parse_daily_closes(body, SESSION_ENDED)
        .unwrap()
        .expect("known symbol");
    assert_eq!(
        closes.len(),
        2,
        "the in-progress (null-close) day must produce no row"
    );
    assert_eq!(closes[0].price, 290_000_000);
    assert_eq!(closes[1].price, 292_500_000);
}

// #1659 — Yahoo gives the session in progress a close, its live price: 2026-06-11's session,
// from 13:30 to 20:00 UTC, gives one once it has ended, and the sessions before it always do.
#[test]
fn spf_033_a_session_still_open_gives_no_close_though_it_has_a_price() {
    let body = r#"{"chart":{"result":[{
        "meta":{"currency":"USD","symbol":"AAPL","gmtoffset":-14400,
            "currentTradingPeriod":{"regular":{"start":1781184600,"end":1781208000}}},
        "timestamp":[1781098200,1781190000],
        "indicators":{"quote":[{"close":[290.0,292.5]}]}
    }],"error":null}}"#;
    let end = 1_781_208_000;
    let days = |now| -> Vec<Date> {
        let closes = parse_daily_closes(body, now)
            .unwrap()
            .expect("known symbol");
        closes.iter().map(|close| close.date).collect()
    };
    assert_eq!(days(end - 1), [day("2026-06-10")]);
    assert_eq!(days(end), [day("2026-06-10"), day("2026-06-11")]);
}

// #1659 — the scheduled fetch and the price history ask here: the open session is judged at the
// time of the request. This one ends in 2100.
#[tokio::test]
async fn mkt_191_the_daily_closes_asked_for_leave_out_a_session_still_open() {
    let asked = client_answered(
        "200 OK",
        r#"{"chart":{"result":[{
            "meta":{"currency":"USD","symbol":"BTC-USD","gmtoffset":0,
                "currentTradingPeriod":{"regular":{"start":1798848000,"end":4102444800}}},
            "timestamp":[1798848000],
            "indicators":{"quote":[{"close":[46953.26]}]}
        }],"error":null}}"#,
    )
    .await;
    let closes = asked
        .fetch_daily_closes("BTC-USD", day("2027-01-02"), day("2027-01-02"))
        .await
        .expect("an answer");
    assert_eq!(closes, Some(vec![]));
}

// MKT-021 — a non-finite or non-positive close is provider garbage and is
// skipped like a null close, never converted to a corrupted micro price.
#[test]
fn non_finite_or_non_positive_closes_produce_no_row() {
    let body = r#"{"chart":{"result":[{
        "meta":{"currency":"USD","symbol":"AAPL"},
        "timestamp":[1781121600,1781208000,1781294400,1781380800],
        "indicators":{"quote":[{"close":[290.0,0.0,-5.0,null]}]}
    }],"error":null}}"#;
    let closes = parse_daily_closes(body, SESSION_ENDED)
        .unwrap()
        .expect("known symbol");
    assert_eq!(closes.len(), 1, "zero and negative closes must be skipped");
    assert_eq!(closes[0].price, 290_000_000);
}

// MKT-125 — a London (LSE) daily-close series in GBp is divided by 100 to GBP.
#[test]
fn parses_daily_close_series_normalizes_gbp_pence() {
    let body = r#"{"chart":{"result":[{
        "meta":{"currency":"GBp","symbol":"VOD.L"},
        "timestamp":[1781121600],
        "indicators":{"quote":[{"close":[115.75]}]}
    }],"error":null}}"#;
    let closes = parse_daily_closes(body, SESSION_ENDED)
        .unwrap()
        .expect("known symbol");
    assert_eq!(closes.len(), 1);
    // 115.75 GBp = 1.1575 GBP → 1_157_500 micros.
    assert_eq!(closes[0].price, 1_157_500);
}

// MKT-114 / MKT-196 — an unknown symbol (chart.error present) is reported as
// unknown, not as an empty series.
#[test]
fn daily_close_series_unknown_symbol_returns_none() {
    let body = r#"{"chart":{"result":null,"error":{"code":"Not Found","description":"No data found, symbol may be delisted"}}}"#;
    assert_eq!(parse_daily_closes(body, SESSION_ENDED).unwrap(), None);
}

// MKT-196 — a known symbol over a window without a trading day (a weekend)
// carries no timestamp and an empty bar series: a known, empty series.
#[test]
fn daily_close_series_for_a_window_without_a_trading_day_is_known_and_empty() {
    let body = r#"{"chart":{"result":[{"meta":{"currency":"USD","symbol":"AAPL","gmtoffset":-14400},"indicators":{"quote":[{}],"adjclose":[{}]}}],"error":null}}"#;
    assert_eq!(
        parse_daily_closes(body, SESSION_ENDED).unwrap(),
        Some(Vec::new())
    );
}

// Malformed JSON is an Err.
#[test]
fn daily_close_series_malformed_json_returns_err() {
    assert!(parse_daily_closes("not json {{", SESSION_ENDED).is_err());
}

// SPF-030 — each close is dated to its trading day via the parallel timestamp.
#[test]
fn parses_daily_close_series_dates_each_close_to_its_trading_day() {
    // 1780948800 → 2026-06-08, 1781121600 → 2026-06-10 (UTC dates).
    let body = r#"{"chart":{"result":[{
        "meta":{"currency":"USD","symbol":"AAPL"},
        "timestamp":[1780948800,1781121600],
        "indicators":{"quote":[{"close":[290.0,292.0]}]}
    }],"error":null}}"#;
    let closes = parse_daily_closes(body, SESSION_ENDED)
        .unwrap()
        .expect("known symbol");
    assert_eq!(closes[0].date, day("2026-06-08"));
    assert_eq!(closes[1].date, day("2026-06-10"));
}

// A recorded `events=splits` response: a 20-for-1 split on 2022-07-18 and a 1-for-10
// reverse split on 2024-03-04 (UTC timestamps, no gmtoffset).
const SPLITS_BODY: &str = r#"{"chart":{"result":[{"meta":{"currency":"USD"},"timestamp":[1640995200],"events":{"splits":{"1658131200":{"date":1658131200,"numerator":20.0,"denominator":1.0,"splitRatio":"20:1"},"1709510400":{"date":1709510400,"numerator":1,"denominator":10,"splitRatio":"1:10"}}},"indicators":{"quote":[{"close":[100.0]}]}}],"error":null}}"#;

fn close(date: &str, price: i64) -> DatedClose {
    DatedClose {
        date: day(date),
        price,
    }
}

// MKT-193A (#528) — both splits are read, dated and ordered.
#[test]
fn parses_reported_splits_with_their_dates_and_ratios() {
    let splits = parse_splits(SPLITS_BODY).expect("parse");
    assert_eq!(
        splits,
        vec![
            YahooSplit {
                date: day("2022-07-18"),
                numerator: 20,
                denominator: 1
            },
            YahooSplit {
                date: day("2024-03-04"),
                numerator: 1,
                denominator: 10
            },
        ]
    );
}

// MKT-193A (#528) — a close is multiplied back by every split after its date: before
// both, the two compound (×20 ÷10 = ×2); on or after the 20-for-1 and before the
// reverse split, only ÷10; on or after the reverse split, unchanged.
#[test]
fn each_close_is_multiplied_back_by_the_splits_after_its_date() {
    let splits = parse_splits(SPLITS_BODY).expect("parse");
    let closes = vec![
        close("2022-07-15", 100_000_000),
        close("2022-07-18", 2_000_000_000),
        close("2024-03-01", 2_000_000_000),
        close("2024-03-04", 2_000_000_000),
        close("2024-03-05", 2_100_000_000),
    ];
    let unadjusted = unadjust_for_later_splits(closes, &splits).expect("unadjust");
    assert_eq!(
        unadjusted,
        vec![
            close("2022-07-15", 200_000_000),
            close("2022-07-18", 200_000_000),
            close("2024-03-01", 200_000_000),
            close("2024-03-04", 2_000_000_000),
            close("2024-03-05", 2_100_000_000),
        ]
    );
}

// A single 20-for-1 split: the close before it is 20 times higher as traded.
#[test]
fn a_close_before_a_forward_split_is_multiplied_by_its_ratio() {
    let splits = vec![YahooSplit {
        date: day("2022-07-18"),
        numerator: 20,
        denominator: 1,
    }];
    let unadjusted = unadjust_for_later_splits(vec![close("2022-07-15", 112_500_000)], &splits)
        .expect("unadjust");
    assert_eq!(unadjusted, vec![close("2022-07-15", 2_250_000_000)]);
}

// No split reported: the closes are returned unchanged.
#[test]
fn closes_without_a_later_split_are_unchanged() {
    let unadjusted =
        unadjust_for_later_splits(vec![close("2022-07-15", 123_456_789)], &[]).expect("unadjust");
    assert_eq!(unadjusted, vec![close("2022-07-15", 123_456_789)]);
}

// MKT-193B — an answer that failed is never read as "no split": the closes would be
// stored unadjusted.
#[test]
fn a_failed_split_answer_fails_the_reading() {
    for failed in [
        r#"{"chart":{"result":null,"error":{"code":"Not Found"}}}"#,
        r#"{"chart":{"result":[],"error":null}}"#,
        r#"{"chart":{"result":null,"error":null}}"#,
    ] {
        assert!(parse_splits(failed).is_err(), "{failed}");
    }
}

// A range with no split reports none.
#[test]
fn a_response_without_split_events_reports_none() {
    let none = r#"{"chart":{"result":[{"meta":{"currency":"USD"},"indicators":{"quote":[{}]}}],"error":null}}"#;
    assert_eq!(parse_splits(none).expect("parse"), vec![]);
}

// A ratio that is not two positive whole numbers fails the series, rather than
// leave the closes before it adjusted.
#[test]
fn a_split_with_a_garbage_ratio_fails_the_series() {
    for ratio in [
        r#""numerator":0,"denominator":1"#,
        r#""numerator":1.5,"denominator":1"#,
    ] {
        let body = format!(
            r#"{{"chart":{{"result":[{{"meta":{{}},"events":{{"splits":{{"1":{{"date":1658131200,{ratio}}}}}}}}}],"error":null}}}}"#
        );
        assert!(parse_splits(&body).is_err(), "{ratio}");
    }
}

// MKT-193A — the result is rounded half up to the micro: 100.000001 before a 1-for-3
// reverse split is 33.333333667 as traded, rounded to 33.333334.
#[test]
fn an_inexact_factor_is_rounded_half_up_to_the_micro() {
    let splits = vec![YahooSplit {
        date: day("2022-07-18"),
        numerator: 1,
        denominator: 3,
    }];
    let unadjusted = unadjust_for_later_splits(vec![close("2022-07-15", 100_000_001)], &splits)
        .expect("unadjust");
    assert_eq!(unadjusted, vec![close("2022-07-15", 33_333_334)]);
}

// MKT-193A — `adjclose` (adjusted for dividends too) is never read: the close is.
#[test]
fn the_dividend_adjusted_close_is_never_used() {
    let body = r#"{"chart":{"result":[{"meta":{"currency":"USD"},"timestamp":[1658131200],"indicators":{"quote":[{"close":[100.0]}],"adjclose":[{"adjclose":[90.0]}]}}],"error":null}}"#;
    let closes = parse_daily_closes(body, SESSION_ENDED)
        .expect("parse")
        .expect("known symbol");
    assert_eq!(closes[0].price, 100_000_000);
}

// A ratio beyond the cap fails the series, and so does a factor too large for a price.
#[test]
fn an_oversized_ratio_or_an_overflowing_close_fails_the_series() {
    let body = r#"{"chart":{"result":[{"meta":{},"events":{"splits":{"1":{"date":1658131200,"numerator":1e30,"denominator":1}}}}],"error":null}}"#;
    assert!(parse_splits(body).is_err());
    let huge = YahooSplit {
        date: day("2022-07-18"),
        numerator: 1_000_000,
        denominator: 1,
    };
    let splits = vec![huge.clone(), huge.clone(), huge];
    assert!(unadjust_for_later_splits(vec![close("2022-07-15", 2_000_000_000)], &splits).is_err());
}

// A split's date takes the exchange's offset, as the closes do: a split at 20:00 UTC
// with a +5h offset is dated the next day, so the close of the UTC day is before it.
#[test]
fn a_split_is_dated_by_the_exchange_offset() {
    let body = r#"{"chart":{"result":[{"meta":{"gmtoffset":18000},"events":{"splits":{"1658088000":{"date":1658088000,"numerator":2,"denominator":1}}}}],"error":null}}"#;
    let splits = parse_splits(body).expect("parse");
    assert_eq!(splits[0].date, day("2022-07-18"));
    let unadjusted = unadjust_for_later_splits(vec![close("2022-07-17", 50_000_000)], &splits)
        .expect("unadjust");
    assert_eq!(unadjusted, vec![close("2022-07-17", 100_000_000)]);
}

// MKT-230 (#529) — a split Yahoo reports reaches the core as its factor new : old.
#[test]
fn a_reported_split_becomes_the_core_s_split_factor() {
    let splits = parse_splits(SPLITS_BODY).expect("parse");
    let factors: Vec<DatedSplitFactor> = splits.iter().map(dated_split_factor).collect();
    assert_eq!(
        factors,
        vec![
            DatedSplitFactor {
                date: day("2022-07-18"),
                new: 20,
                old: 1
            },
            DatedSplitFactor {
                date: day("2024-03-04"),
                new: 1,
                old: 10
            },
        ]
    );
}
