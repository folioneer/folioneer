//! The outdated prices and an agent, from end to end: the tools over a real portfolio.

use serde_json::json;

use super::end_to_end_tests::{session, workbench};

// AGT-S27 / AGT-040 / MKT-209 — an agent asked which prices are old names the asset, its
// account and the date of its price, with the value as decimal text (AGT-014).
#[tokio::test]
async fn agt_s27_an_agent_reads_which_prices_are_old() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    let three_weeks_ago = "2026-11-10";
    for (tool, arguments) in [
        (
            "add_asset",
            json!({ "name": "Ardent Coin", "reference": "ARD", "currency": "EUR", "kind": "Crypto" }),
        ),
        (
            "record_purchase",
            json!({ "account": "PEA", "asset": "ARD", "quantity": 2, "price": 100, "date": three_weeks_ago }),
        ),
        (
            "record_price",
            json!({ "asset": "ARD", "price": 110.25, "date": three_weeks_ago }),
        ),
    ] {
        bench
            .tools
            .call(&granted, tool, &arguments)
            .await
            .unwrap_or_else(|refusal| panic!("{tool}: {refusal:?}"));
    }

    let summary = json!({});
    let read = crate::core::today::reading_at(
        "2026-12-01".parse().expect("a date"),
        bench.tools.call(&granted, "portfolio_summary", &summary),
    )
    .await
    .expect("read");
    let listed = read["outdated_prices"].as_array().expect("the list");
    assert_eq!(listed.len(), 1);
    assert_eq!(read["total"]["outdated_price_count"], 1);
    assert_eq!(listed[0]["account_name"], "PEA");
    assert_eq!(listed[0]["asset_name"], "Ardent Coin");
    assert_eq!(listed[0]["currency"], "EUR");
    assert_eq!(listed[0]["value"], "220.5");
    assert_eq!(listed[0]["price_date"], three_weeks_ago);
}
