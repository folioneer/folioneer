//! ACC-061 — an archived account and an agent, from end to end: the tools over a real portfolio.

use crate::shared::domain::iso_date::day;
use serde_json::json;

use super::end_to_end_tests::{account_in, session, workbench};

// ACC-S7 — an agent's deposit in an archived account is refused, and the agent told why; so is
// its preview.
#[tokio::test]
async fn acc_s7_an_ai_agent_records_in_an_archived_account() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let old = account_in(&bench, "Old Broker", "EUR").await;
    bench.accounts.archive(&old).await.expect("archived");
    let granted = session(&bench.connections).await;
    let deposit = json!({ "account": "Old Broker", "amount": 50, "date": "2026-01-05" });

    for (tool, arguments) in [
        ("record_deposit", deposit.clone()),
        (
            "preview_recording",
            json!({ "tool": "record_deposit", "arguments": deposit }),
        ),
    ] {
        let refusal = bench
            .tools
            .call(&granted, tool, &arguments)
            .await
            .expect_err("refused");
        assert_eq!(refusal.code, "ArchivedAccount", "{tool}");
        assert_eq!(
            refusal.message,
            "the account \"Old Broker\" is archived: nothing is written in it until the owner unarchives it"
        );
    }
    let recorded = bench
        .accounts
        .get_all_transactions_for_account(&old)
        .await
        .expect("read");
    assert!(recorded.is_empty());
}

// ACC-064 — an agent creating an account is told that an archived one has the name.
#[tokio::test]
async fn acc_064_an_agent_is_told_the_name_is_an_archived_account_s() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let old = account_in(&bench, "Old Broker", "EUR").await;
    bench.accounts.archive(&old).await.expect("archived");
    let granted = session(&bench.connections).await;
    let refusal = bench
        .tools
        .call(
            &granted,
            "add_account",
            &json!({ "name": "Old Broker", "currency": "EUR" }),
        )
        .await
        .expect_err("refused");
    assert_eq!(refusal.code, "NameOfArchivedAccount");
    assert!(refusal.message.contains("archived"), "{}", refusal.message);
}

// AGT-106 / PRF-040A — the rows an agent reads of an archived account end at its latest
// transaction; a year after it keeps none.
#[tokio::test]
async fn agt_106_the_performance_of_an_archived_account_ends_with_it() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let old = account_in(&bench, "Old Broker", "EUR").await;
    let accounts = &bench.accounts;
    accounts
        .record_deposit(&old, day("2018-03-01"), 500_000_000, None)
        .await
        .expect("deposit");
    accounts
        .record_withdrawal(&old, day("2019-05-10"), 500_000_000, None)
        .await
        .expect("withdrawal");
    bench.accounts.archive(&old).await.expect("archived");
    let granted = session(&bench.connections).await;
    let read = |arguments: serde_json::Value| {
        let (tools, granted) = (&bench.tools, &granted);
        async move {
            tools
                .call(granted, "get_performance", &arguments)
                .await
                .expect("read")
        }
    };

    let whole = read(json!({ "account": "Old Broker" })).await;
    assert_eq!(whole["yearly"][0]["year"], json!(2019));
    assert_eq!(whole["monthly"][0]["month"], json!(5));
    let later = read(json!({ "account": "Old Broker", "year": 2020 })).await;
    assert_eq!(later["yearly"], json!([]));
    assert_eq!(later["monthly"], json!([]));
}
