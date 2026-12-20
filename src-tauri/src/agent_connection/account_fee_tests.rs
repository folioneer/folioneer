//! An Account Fee and an agent, from end to end: the tools over a real portfolio.

use crate::shared::domain::iso_date::day;
use serde_json::json;
use std::sync::Arc;

use super::end_to_end_tests::{account_in, change_waiting, session, workbench};
use super::gate::answer_change;

const M: i64 = 1_000_000;

// AGT-070, AGT-087 — an agent lists the fees an account was charged, and asks the owner to
// change the amount of one.
#[tokio::test]
async fn agt_087_an_agent_reads_a_fee_and_asks_to_change_its_amount() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = Arc::new(workbench(data_dir.path()).await);
    let broker = account_in(&bench, "Broker", "EUR").await;
    bench
        .accounts
        .record_deposit(&broker, day("2026-01-05"), 500 * M, None)
        .await
        .expect("deposit");
    let note = Some("Custody fees".to_string());
    let fee = bench
        .accounts
        .record_account_fee(&broker, jiff::civil::date(2026, 2, 2), 84 * M, note)
        .await
        .expect("fee");
    let granted = session(&bench.connections).await;

    let listed = bench
        .tools
        .call(
            &granted,
            "list_transactions",
            &json!({ "account": "Broker", "transaction_type": "accountfee" }),
        )
        .await
        .expect("listed");
    let listed = listed["transactions"].as_array().expect("transactions");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0]["id"], fee.id);
    assert_eq!(listed[0]["transaction_type"], "AccountFee");
    assert_eq!(listed[0]["total_amount"], "84");
    assert_eq!(listed[0]["note"], "Custody fees");
    assert!(listed[0]["asset"].is_null());

    let refused = bench
        .tools
        .call(
            &granted,
            "request_change",
            &json!({ "transaction": fee.id, "quantity": "48" }),
        )
        .await;
    assert!(refused.is_err());

    let asked = {
        let (bench, granted, id) = (Arc::clone(&bench), granted.clone(), fee.id.clone());
        tokio::spawn(async move {
            let arguments = json!({ "transaction": id, "amount": 48 });
            bench
                .tools
                .call(&granted, "request_change", &arguments)
                .await
        })
    };
    let request = change_waiting(&bench.connections).await;
    assert_eq!(request.becomes.amount, 48 * M);
    answer_change(&bench.connections, &bench.recorder, request.id, true)
        .await
        .expect("changed");
    asked.await.expect("asked").expect("changed");

    let stored = bench
        .accounts
        .get_transaction_by_id(&fee.id)
        .await
        .expect("read")
        .expect("kept");
    assert_eq!(stored.total_amount, 48 * M);
    assert_eq!(stored.note.as_deref(), Some("Custody fees"));
}
