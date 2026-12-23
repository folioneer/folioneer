//! The holding notes and an agent, from end to end: the tools over a real portfolio.

use serde_json::json;

use super::end_to_end_tests::{session, workbench};

// HNO-040 — the holdings an agent reads carry the owner's note, as the window's do.
#[tokio::test]
async fn hno_040_an_agent_reads_the_note_of_a_holding() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    let purchase = json!({ "account": "PEA", "asset": "CW8", "quantity": 2, "price": 100, "date": "2026-02-01" });
    bench
        .tools
        .call(&granted, "record_purchase", &purchase)
        .await
        .expect("recorded");
    let accounts = bench.accounts.get_all().await.expect("accounts");
    let pea = accounts
        .iter()
        .find(|account| account.name == "PEA")
        .expect("the account");
    let held = bench
        .accounts
        .get_holdings_for_account(&pea.id)
        .await
        .expect("holdings");
    let fund = held
        .iter()
        .find(|holding| !crate::core::cash::is_cash_asset(&holding.asset_id))
        .expect("the holding");
    bench
        .holding_notes
        .upsert_holding_note(
            &pea.id,
            fund.asset_id.clone(),
            "Sell above 120".to_string(),
            None,
            None,
        )
        .await
        .expect("noted");

    let listed = bench
        .tools
        .call(&granted, "list_holdings", &json!({ "account": "PEA" }))
        .await
        .expect("listed");
    let holdings = listed["holdings"].as_array().expect("holdings");
    let noted: Vec<_> = holdings
        .iter()
        .filter(|holding| holding["note_text"] == "Sell above 120")
        .collect();
    assert_eq!(noted.len(), 1);
    assert_eq!(noted[0]["asset_id"], json!(fund.asset_id));
}
