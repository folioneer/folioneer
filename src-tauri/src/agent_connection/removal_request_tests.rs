//! An agent asking to remove a purchase a sale depends on: refused before the owner is asked
//! (AGT-S41), or on the owner's yes when the sale came meanwhile (AGT-S42).

use std::sync::Arc;
use std::time::Duration;

use serde_json::json;

use super::end_to_end_tests::{owner, removal_waiting, session, typed, workbench};
use super::gate::{answer_removal, AnswerRefused};

// AGT-S41 (AGT-080, SEL-032) — a purchase a sale depends on: the agent is told why at once,
// and the owner is asked nothing.
#[tokio::test]
async fn agt_s41_a_purchase_a_sale_depends_on_is_refused_unasked() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    typed(&bench, owner::deposit("PEA", "2026-01-02", 1_000)).await;
    let purchase = typed(&bench, owner::buy("PEA", "2026-01-05", 10, 20)).await;
    let sale = typed(&bench, owner::sell("PEA", "2026-03-02", 10, 30)).await;
    let granted = session(&bench.connections).await;

    // A request not refused waits for the owner's answer: the bound keeps that a failure.
    let asked = json!({ "transaction": purchase.id });
    let refused = tokio::time::timeout(
        Duration::from_secs(5),
        bench.tools.call(&granted, "request_removal", &asked),
    )
    .await
    .expect("the owner was asked nothing")
    .expect_err("refused");

    assert_eq!(refused.code, "CascadingOversell");
    assert!(bench.connections.removals().is_empty());
    for id in [purchase.id, sale.id] {
        let kept = bench.accounts.get_transaction_by_id(&id).await;
        let kept = kept.expect("read");
        assert!(kept.is_some());
    }
}

// AGT-S42 (AGT-080, AGT-081, SEL-032) — a second agent records the sale of the shares before
// the owner answers: the yes removes nothing, the sale the reason given.
#[tokio::test]
async fn agt_s42_a_sale_recorded_before_the_answer_keeps_the_purchase() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = Arc::new(workbench(data_dir.path()).await);
    typed(&bench, owner::deposit("PEA", "2026-01-02", 1_000)).await;
    let purchase = typed(&bench, owner::buy("PEA", "2026-01-05", 10, 20)).await;
    let first = session(&bench.connections).await;
    let second = session(&bench.connections).await;
    let (asking, id) = (Arc::clone(&bench), purchase.id.clone());
    let asked = tokio::spawn(async move {
        let removal = json!({ "transaction": id });
        asking.tools.call(&first, "request_removal", &removal).await
    });
    let request = removal_waiting(&bench.connections).await;
    assert_eq!(request.transaction.id, purchase.id);
    let sale = json!({ "account": "PEA", "asset": "CW8", "quantity": 10, "price": 30, "date": "2026-03-02" });
    let sold = bench.tools.call(&second, "record_sale", &sale).await;
    let sold = sold.expect("sold");
    assert_eq!(sold["status"], "recorded");

    let answered = answer_removal(&bench.connections, &bench.correction, request.id, true).await;

    assert_eq!(
        answered,
        Err(AnswerRefused::NotDone {
            reason: "CascadingOversell".to_string()
        })
    );
    let refused = asked.await.expect("asked").expect_err("not removed");
    assert_eq!(refused.code, "CascadingOversell");
    let sale_id = sold["transaction"]["id"].as_str().expect("the sale's id");
    for id in [purchase.id.as_str(), sale_id] {
        let kept = bench.accounts.get_transaction_by_id(id).await;
        let kept = kept.expect("read");
        assert!(kept.is_some());
    }
}
