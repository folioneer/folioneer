//! An Account Fee and an agent, from end to end: the tools over a real portfolio.

use crate::context::account::entered;
use crate::context::account::EntryDate;
use serde_json::{json, Value};
use std::sync::Arc;

use super::end_to_end_tests::{account_in, change_waiting, session, workbench, Workbench};
use super::gate::answer_change;
use super::sessions::Granted;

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
        .record_deposit(&broker, entered("2026-01-05"), 500 * M, None)
        .await
        .expect("deposit");
    let note = Some("Custody fees".to_string());
    let fee = bench
        .accounts
        .record_account_fee(
            &broker,
            EntryDate::on_the_day(jiff::civil::date(2026, 2, 2)),
            84 * M,
            note,
        )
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
    answer_change(&bench.connections, &bench.correction, request.id, true)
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

// AGT-S18 (AGT-050, AGT-055, AGT-060, AFE-050) — custody fees misread on a statement are
// recorded, then corrected: a cost of December, and no cash taken out.
#[tokio::test]
async fn agt_060_an_agent_records_a_fee_and_corrects_its_amount() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let broker = account_in(&bench, "Broker", "EUR").await;
    bench
        .accounts
        .record_deposit(&broker, entered("2025-11-03"), 500 * M, None)
        .await
        .expect("deposit");
    let granted = session(&bench.connections).await;
    let call = |tool: &'static str, arguments: Value| {
        let (tools, granted) = (&bench.tools, &granted);
        async move { tools.call(granted, tool, &arguments).await }
    };
    let fee =
        json!({ "account": "broker", "amount": 84, "date": "2025-12-15", "note": "Custody fees" });

    // AGT-072 — previewed first: the cash before and after, and nothing written.
    let previewed = call(
        "preview_recording",
        json!({ "tool": "record_account_fee", "arguments": fee.clone() }),
    )
    .await
    .expect("previewed");
    assert_eq!(previewed["transaction"]["transaction_type"], "AccountFee");
    assert_eq!(previewed["transaction"]["id"], Value::Null);
    assert_eq!(previewed["account"], "Broker");
    assert_eq!(previewed["before"]["cash"], "500");
    assert_eq!(previewed["after"]["cash"], "416");
    assert_eq!(
        fees_of(&bench, &granted, "Broker").await,
        Vec::<Value>::new()
    );

    let recorded = call("record_account_fee", fee).await.expect("recorded");
    assert_eq!(recorded["status"], "recorded");
    assert_eq!(recorded["transaction"]["transaction_type"], "AccountFee");
    assert_eq!(recorded["transaction"]["total_amount"], "84");
    assert_eq!(recorded["account"], "Broker");
    assert_eq!(recorded["asset"], Value::Null);

    let corrected = call(
        "correct_recording",
        json!({ "transaction": recorded["transaction"]["id"], "amount": 48 }),
    )
    .await
    .expect("corrected");
    assert_eq!(corrected["transaction"]["total_amount"], "48");

    let listed = fees_of(&bench, &granted, "Broker").await;
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0]["total_amount"], "48");
    assert_eq!(listed[0]["note"], "Custody fees");
    assert_eq!(listed[0]["recorded_by"]["by"], "session");
    assert_eq!(bench.connections.sessions().remove(0).recordings, 1);

    // AFE-050 — a cost of the month it was charged, and no cash taken out.
    let performance = call(
        "get_performance",
        json!({ "account": "Broker", "year": 2025 }),
    )
    .await
    .expect("performance");
    let december = performance["monthly"]
        .as_array()
        .expect("months")
        .iter()
        .find(|row| row["month"] == 12)
        .expect("December");
    assert_eq!(december["pnl"], "-48");
    assert_eq!(december["cash_flow"], "0");
    assert_eq!(december["end_value"], "452");
}

// AGT-S26 (AGT-060, AGT-070, AFE-020) — a fee larger than the cash is refused, and so is its
// preview; what is missing or misread is refused as for any recording (AGT-048).
#[tokio::test]
async fn agt_060_a_fee_and_its_preview_are_refused_as_a_withdrawal_is() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let broker = account_in(&bench, "Broker", "EUR").await;
    bench
        .accounts
        .record_deposit(&broker, entered("2025-01-06"), 32 * M, None)
        .await
        .expect("deposit");
    bench
        .accounts
        .record_account_fee(&broker, entered("2025-12-15"), 12 * M, None)
        .await
        .expect("last year's fee");
    let granted = session(&bench.connections).await;

    for (arguments, code) in [
        (
            json!({ "account": "Broker", "amount": 36 }),
            "InsufficientCash",
        ),
        (json!({ "account": "Broker" }), "MissingArgument"),
        (json!({ "amount": 1 }), "MissingArgument"),
        (
            json!({ "account": "Broker", "amount": "1,5" }),
            "InvalidFigure",
        ),
        (
            json!({ "account": "Broker", "amount": 0 }),
            "AmountNotPositive",
        ),
        (
            json!({ "account": "Nowhere", "amount": 1 }),
            "AccountNotFound",
        ),
    ] {
        let previewed = json!({ "tool": "record_account_fee", "arguments": arguments.clone() });
        for (tool, sent) in [
            ("record_account_fee", &arguments),
            ("preview_recording", &previewed),
        ] {
            let refused = bench.tools.call(&granted, tool, sent).await;
            assert_eq!(refused.expect_err("refused").code, code, "{tool} {sent}");
        }
    }

    let listed = fees_of(&bench, &granted, "Broker").await;
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0]["total_amount"], "12");
}

/// AGT-070 — the Account Fees of `account`, as the agent reads them.
async fn fees_of(bench: &Workbench, granted: &Granted, account: &str) -> Vec<Value> {
    bench
        .tools
        .call(
            granted,
            "list_transactions",
            &json!({ "account": account, "transaction_type": "AccountFee" }),
        )
        .await
        .expect("listed")["transactions"]
        .as_array()
        .expect("transactions")
        .clone()
}
