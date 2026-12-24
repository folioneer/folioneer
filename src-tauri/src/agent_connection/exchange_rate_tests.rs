//! The exchange rate an agent gives, from end to end: the tools over a real portfolio.

use serde_json::{json, Value};

use super::end_to_end_tests::{change_waiting, session, workbench, Workbench};
use super::sessions::Granted;
use super::tools::Refusal;
use crate::shared::domain::iso_date::day;
use crate::shared::domain::quantity::from_surface;

const OPENED: &str = "2026-02-02";

async fn call(
    bench: &Workbench,
    granted: &Granted,
    tool: &str,
    arguments: Value,
) -> Result<Value, Refusal> {
    bench.tools.call(granted, tool, &arguments).await
}

/// An opening balance of ten shares in dollars in an account in euros, that cost 800.00 €.
fn opening(rate: Option<&str>) -> Value {
    let mut asked = json!({ "account": "PEA", "asset": "ARD", "quantity": 10, "total_cost": 800, "date": OPENED });
    if let Some(rate) = rate {
        asked["rate"] = json!(rate);
    }
    asked
}

// AGT-044 / AGT-072 / AGT-050 — TRX-014, TRX-015, TRX-051: an opening balance between two
// currencies is refused without its rate, previewed and recorded with it, and corrected.
#[tokio::test]
async fn agt_044_an_opening_balance_takes_its_exchange_rate() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    let add = json!({ "name": "Ardent", "reference": "ARD", "currency": "USD", "kind": "Crypto" });
    call(&bench, &granted, "add_asset", add)
        .await
        .unwrap_or_else(|refusal| panic!("{refusal:?}"));

    let previewing = |rate| json!({ "tool": "record_opening_balance", "arguments": opening(rate) });
    for (tool, arguments) in [
        ("preview_recording", previewing(None)),
        ("record_opening_balance", opening(None)),
    ] {
        let refused = call(&bench, &granted, tool, arguments).await;
        let refused = refused.expect_err("no rate");
        assert_eq!(refused.code, "ExchangeRateMissing", "{tool}");
        assert!(
            refused.message.contains("USD to EUR"),
            "{}",
            refused.message
        );
    }
    let previewed = call(
        &bench,
        &granted,
        "preview_recording",
        previewing(Some("0.9")),
    )
    .await;
    let previewed = previewed.expect("previewed");
    assert_eq!(previewed["transaction"]["exchange_rate"], "0.9");

    let opened = call(
        &bench,
        &granted,
        "record_opening_balance",
        opening(Some("9")),
    )
    .await;
    let opened = opened.expect("recorded");
    assert_eq!(opened["transaction"]["total_amount"], "800");
    let corrected = call(
        &bench,
        &granted,
        "correct_recording",
        json!({ "transaction": opened["transaction"]["id"], "rate": "0.9" }),
    )
    .await
    .expect("corrected");
    assert_eq!(corrected["transaction"]["exchange_rate"], "0.9");
    assert_eq!(corrected["transaction"]["total_amount"], "800");

    let mut local = opening(Some("0.9"));
    local["asset"] = json!("CW8");
    let refused = call(&bench, &granted, "record_opening_balance", local).await;
    assert_eq!(
        refused.expect_err("one currency").code,
        "ExchangeRateNotOne"
    );
}

// AGT-087 — TRX-051: a change asked to a position the owner typed takes its rate; one kept
// without its rate is refused before the owner is asked, until the change gives it.
#[tokio::test]
async fn agt_087_a_change_to_an_opening_balance_takes_its_exchange_rate() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    let add = json!({ "name": "Ardent", "reference": "ARD", "currency": "USD", "kind": "Crypto" });
    let added = call(&bench, &granted, "add_asset", add).await;
    added.unwrap_or_else(|refusal| panic!("{refusal:?}"));
    let assets = bench.assets.get_all_assets().await.expect("assets");
    let ardent = assets.into_iter().find(|asset| asset.reference == "ARD");
    let account = bench.accounts.get_all().await.expect("accounts").remove(0);
    let typed = bench
        .accounts
        .open_holding(
            &account.id,
            ardent.expect("the asset").id,
            day(OPENED),
            from_surface(10_000_000),
            800_000_000,
            1_000_000,
        )
        .await
        .expect("opened");

    let ask = |arguments| call(&bench, &granted, "request_change", arguments);
    let refused = ask(json!({ "transaction": typed.id, "quantity": 12 })).await;
    let refused = refused.expect_err("no rate");
    assert_eq!(refused.code, "ExchangeRateMissing");
    assert!(bench.connections.changes().is_empty(), "nothing was asked");

    let asked = ask(json!({ "transaction": typed.id, "rate": "0.9" }));
    let shown = tokio::select! {
        answer = asked => panic!("answered before the owner: {answer:?}"),
        shown = change_waiting(&bench.connections) => shown,
    };
    assert_eq!(shown.becomes.exchange_rate, 900_000);
    assert_eq!(shown.becomes.amount, 800_000_000);
}
