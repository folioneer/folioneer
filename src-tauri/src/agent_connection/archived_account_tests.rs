//! An archived account and an agent, from end to end, over a real portfolio: the writes refused
//! (ACC-061), and the owner asked to archive or unarchive it (AGT-110, AGT-111).

use crate::context::account::entered;
use crate::context::account::TransferTerms;
use std::sync::Arc;
use std::time::Duration;

use crate::shared::domain::iso_date::day;
use serde_json::{json, Value};

use super::end_to_end_tests::{
    account_in, owner, removal_waiting, session, typed, workbench, Workbench,
};
use super::gate::{answer_archiving, answer_removal, AnswerRefused};
use super::requests::ArchivingRequest;
use super::sessions::Granted;
use super::tools::Refusal;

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
        .record_deposit(&old, entered("2018-03-01"), 500_000_000, None)
        .await
        .expect("deposit");
    accounts
        .record_withdrawal(&old, entered("2019-05-10"), 500_000_000, None)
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

const EURO: i64 = 1_000_000;

/// The agent's call of `tool` on `account`, which may wait for the owner.
fn asks(
    bench: &Arc<Workbench>,
    granted: &Granted,
    tool: &'static str,
    account: &str,
) -> tokio::task::JoinHandle<Result<Value, Refusal>> {
    let (bench, granted) = (Arc::clone(bench), granted.clone());
    let arguments = json!({ "account": account });
    tokio::spawn(async move {
        let call = bench.tools.call(&granted, tool, &arguments);
        // A call that waits for an answer no test gives fails, and does not hang.
        tokio::time::timeout(Duration::from_secs(10), call)
            .await
            .expect("answered")
    })
}

/// The request the owner is shown next.
async fn shown(bench: &Workbench) -> ArchivingRequest {
    for _ in 0..400 {
        if let Some(request) = bench.connections.archivings().into_iter().next() {
            return request;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("no archiving request arrived");
}

async fn answers(bench: &Workbench, request: u32, accept: bool) -> Result<(), AnswerRefused> {
    answer_archiving(&bench.connections, &bench.accounts, request, accept).await
}

async fn archived(bench: &Workbench, account: &str) -> bool {
    bench
        .accounts
        .get_by_id(account)
        .await
        .expect("read")
        .expect("account")
        .archived
}

// AGT-S19 (AGT-110, AGT-111, ACC-060) — an old account tidied away: the owner is shown it with
// its latest transaction, says yes, and its history stays.
#[tokio::test]
async fn agt_s19_an_old_account_tidied_away() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = Arc::new(workbench(data_dir.path()).await);
    let old = account_in(&bench, "Old Broker", "EUR").await;
    let accounts = &bench.accounts;
    accounts
        .record_deposit(&old, entered("2018-03-01"), 500 * EURO, None)
        .await
        .expect("deposit");
    accounts
        .record_withdrawal(&old, entered("2019-11-14"), 500 * EURO, None)
        .await
        .expect("withdrawal");
    let granted = session(&bench.connections).await;

    let asked = asks(&bench, &granted, "request_archive_account", "old broker");
    let request = shown(&bench).await;
    assert!(request.archive);
    assert_eq!(request.client, "claude-code");
    assert_eq!(request.session, granted.session_id);
    assert_eq!(request.account.name, "Old Broker");
    assert_eq!(request.account.bank, None);
    assert_eq!(request.account.latest_transaction, Some(day("2019-11-14")));
    assert!(!asked.is_finished());
    answers(&bench, request.id, true).await.expect("archived");

    let told = asked.await.expect("asked").expect("archived");
    assert_eq!(
        told,
        json!({ "status": "archived", "account": "Old Broker" })
    );
    assert!(archived(&bench, &old).await);
    let history = accounts
        .get_all_transactions_for_account(&old)
        .await
        .expect("read");
    assert_eq!(history.len(), 2);
    // AGT-047, AGT-052 — counted neither against the limit nor in the session's figures.
    let told = bench.connections.sessions().remove(0);
    assert_eq!(
        (told.reads, told.recordings, told.accounts_added),
        (0, 0, 0)
    );
    // The request is gone once answered.
    assert_eq!(
        answers(&bench, request.id, true).await,
        Err(AnswerRefused::Gone)
    );
}

// AGT-S20 (AGT-082, AGT-110) — the owner refuses, and is asked again the second time.
#[tokio::test]
async fn agt_s20_the_owner_refuses() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = Arc::new(workbench(data_dir.path()).await);
    let savings = account_in(&bench, "Savings", "EUR").await;
    let granted = session(&bench.connections).await;

    let asked = asks(&bench, &granted, "request_archive_account", "Savings");
    let first = shown(&bench).await;
    // An account that never had a transaction has no latest one.
    assert_eq!(first.account.latest_transaction, None);
    answers(&bench, first.id, false).await.expect("answered");
    let refused = asked.await.expect("asked").expect_err("refused");
    assert_eq!(refused.code, "ArchivingRefused");
    assert!(!archived(&bench, &savings).await);

    let again = asks(&bench, &granted, "request_archive_account", "Savings");
    let second = shown(&bench).await;
    assert!(second.id > first.id);
    // AGT-082 — the session ending withdraws the request, and refuses its call.
    assert!(bench.connections.end(granted.session_id));
    let refused = again.await.expect("asked").expect_err("refused");
    assert_eq!(refused.code, "ArchivingRefused");
    assert!(bench.connections.archivings().is_empty());
}

// AGT-S21 (AGT-110, ACC-060) — an account that still holds something: the owner is asked
// nothing. Nor for a name no account has.
#[tokio::test]
async fn agt_s21_an_account_that_still_holds_something() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = Arc::new(workbench(data_dir.path()).await);
    let granted = session(&bench.connections).await;
    for (account, code) in [("PEA", "AccountNotEmpty"), ("Nowhere", "AccountNotFound")] {
        let refused = asks(&bench, &granted, "request_archive_account", account)
            .await
            .expect("asked")
            .expect_err("refused");
        assert_eq!(refused.code, code);
        if code == "AccountNotEmpty" {
            assert!(refused.message.contains("emptied"), "{}", refused.message);
        }
    }
    assert!(bench.connections.archivings().is_empty());
}

// AGT-S22 (AGT-110, AGT-111, ACC-061, ACC-063) — a forgotten dividend: the account is
// unarchived on the owner's yes, and the agent records in it.
#[tokio::test]
async fn agt_s22_a_forgotten_dividend() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = Arc::new(workbench(data_dir.path()).await);
    let old = account_in(&bench, "Old Broker", "EUR").await;
    let granted = session(&bench.connections).await;
    let call = |tool: &'static str, arguments: Value| {
        let (tools, granted) = (&bench.tools, &granted);
        async move { tools.call(granted, tool, &arguments).await }
    };
    for (tool, price, date) in [
        ("record_deposit", None, "2017-01-02"),
        ("record_purchase", Some(100), "2017-01-03"),
        ("record_sale", Some(100), "2017-09-01"),
        ("record_withdrawal", None, "2017-09-02"),
    ] {
        let arguments = match price {
            Some(price) => json!({ "account": "Old Broker", "asset": "CW8", "quantity": 1,
                "price": price, "date": date }),
            None => json!({ "account": "Old Broker", "amount": 100, "date": date }),
        };
        call(tool, arguments).await.expect("recorded");
    }
    bench.accounts.archive(&old).await.expect("archived");
    let dividend = json!({ "account": "Old Broker", "asset": "CW8", "amount": 25,
        "date": "2017-06-15" });
    let refused = call("record_dividend", dividend.clone())
        .await
        .expect_err("archived");
    assert_eq!(refused.code, "ArchivedAccount");

    let asked = asks(&bench, &granted, "request_unarchive_account", "Old Broker");
    let request = shown(&bench).await;
    assert!(!request.archive);
    answers(&bench, request.id, true).await.expect("unarchived");
    let told = asked.await.expect("asked").expect("unarchived");
    assert_eq!(
        told,
        json!({ "status": "unarchived", "account": "Old Broker" })
    );
    call("record_dividend", dividend).await.expect("recorded");
    let journal = call(
        "list_transactions",
        json!({ "account": "Old Broker", "transaction_type": "Dividend" }),
    )
    .await
    .expect("listed");
    assert_eq!(journal["transactions"][0]["recorded_by"]["by"], "session");
    assert!(!archived(&bench, &old).await);
    let cash = bench
        .accounts
        .get_holdings_for_account(&old)
        .await
        .expect("read")
        .iter()
        .map(|holding| holding.quantity)
        .sum::<i64>();
    assert_eq!(cash, 25 * EURO);
}

// AGT-S23 (AGT-040, ACC-065) — the accounts listed say which are archived.
#[tokio::test]
async fn agt_s23_which_accounts_are_archived() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    for name in ["Bank", "Old Bank", "Old Broker", "Savings"] {
        let account = account_in(&bench, name, "EUR").await;
        if name.starts_with("Old") {
            bench.accounts.archive(&account).await.expect("archived");
        }
    }
    let granted = session(&bench.connections).await;
    let listed = bench
        .tools
        .call(&granted, "list_accounts", &json!({}))
        .await
        .expect("listed");
    let rows: Vec<_> = listed
        .as_array()
        .expect("rows")
        .iter()
        .map(|row| (row["name"].as_str().expect("name"), row["archived"] == true))
        .collect();
    assert_eq!(
        rows,
        [
            ("Bank", false),
            ("Old Bank", true),
            ("Old Broker", true),
            ("PEA", false),
            ("Savings", false)
        ]
    );
}

// AGT-S24 (AGT-110, ACC-063A) — an account already in the state asked for: the agent is told
// so and the owner is asked nothing.
#[tokio::test]
async fn agt_s24_already_archived() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = Arc::new(workbench(data_dir.path()).await);
    let old = account_in(&bench, "Old Broker", "EUR").await;
    bench.accounts.archive(&old).await.expect("archived");
    let granted = session(&bench.connections).await;
    for (tool, account, status) in [
        ("request_archive_account", "Old Broker", "already_archived"),
        ("request_unarchive_account", "PEA", "not_archived"),
    ] {
        let told = asks(&bench, &granted, tool, account)
            .await
            .expect("asked")
            .expect("told");
        assert_eq!(told, json!({ "status": status, "account": account }));
    }
    assert!(bench.connections.archivings().is_empty());
}

// AGT-S25 (AGT-053, ACC-061) — what a session recorded in an account archived since is kept
// and counted, the rest removed.
#[tokio::test]
async fn agt_s25_what_a_session_recorded_in_an_account_archived_since() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let old = account_in(&bench, "Old Broker", "EUR").await;
    let granted = session(&bench.connections).await;
    for (tool, arguments) in [
        (
            "record_purchase",
            json!({ "account": "PEA", "asset": "CW8", "quantity": 1, "price": 100,
                "date": "2026-02-01" }),
        ),
        (
            "record_deposit",
            json!({ "account": "Old Broker", "amount": 50, "date": "2026-02-01" }),
        ),
        (
            "record_withdrawal",
            json!({ "account": "Old Broker", "amount": 50, "date": "2026-02-02" }),
        ),
    ] {
        bench
            .tools
            .call(&granted, tool, &arguments)
            .await
            .expect("recorded");
    }
    bench.accounts.archive(&old).await.expect("archived");

    let removal = bench
        .correction
        .remove_recorded_in_session(&granted.key)
        .await
        .expect("removed");
    assert_eq!((removal.removed, removal.kept), (1, 2));
    let kept = bench
        .accounts
        .get_all_transactions_for_account(&old)
        .await
        .expect("read");
    assert_eq!(kept.len(), 2);
}

// AGT-111 — a yes is judged on the account as it is then: one that received cash since stays
// as it was, and both are told why; one archived meanwhile is no refusal (ACC-063A).
#[tokio::test]
async fn agt_111_a_yes_is_judged_on_the_account_as_it_is_then() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = Arc::new(workbench(data_dir.path()).await);
    let savings = account_in(&bench, "Savings", "EUR").await;
    let granted = session(&bench.connections).await;

    let asked = asks(&bench, &granted, "request_archive_account", "Savings");
    let request = shown(&bench).await;
    bench
        .accounts
        .record_deposit(&savings, entered("2026-01-05"), 10 * EURO, None)
        .await
        .expect("deposit");
    assert_eq!(
        answers(&bench, request.id, true).await,
        Err(AnswerRefused::NotDone {
            reason: "AccountNotEmpty".to_string()
        })
    );
    let refused = asked.await.expect("asked").expect_err("not archived");
    assert_eq!(refused.code, "AccountNotEmpty");
    assert!(!archived(&bench, &savings).await);

    bench
        .accounts
        .record_withdrawal(&savings, entered("2026-01-06"), 10 * EURO, None)
        .await
        .expect("withdrawal");
    let asked = asks(&bench, &granted, "request_archive_account", "Savings");
    let request = shown(&bench).await;
    bench.accounts.archive(&savings).await.expect("archived");
    answers(&bench, request.id, true).await.expect("no refusal");
    let told = asked.await.expect("asked").expect("archived");
    assert_eq!(told["status"], "archived");
}

// AGT-111, AGT-035 — switching the setting off refuses the request that waits.
#[tokio::test]
async fn agt_111_ending_every_session_refuses_the_request() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = Arc::new(workbench(data_dir.path()).await);
    account_in(&bench, "Savings", "EUR").await;
    let granted = session(&bench.connections).await;
    let asked = asks(&bench, &granted, "request_archive_account", "Savings");
    let request = shown(&bench).await;
    bench.connections.end_all();
    let refused = asked.await.expect("asked").expect_err("refused");
    assert_eq!(refused.code, "ArchivingRefused");
    assert_eq!(
        answers(&bench, request.id, true).await,
        Err(AnswerRefused::Gone)
    );
}

// AGT-086 — an agent that goes away while its request waits withdraws it.
#[tokio::test]
async fn agt_086_a_request_whose_agent_went_away_is_withdrawn() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = Arc::new(workbench(data_dir.path()).await);
    let savings = account_in(&bench, "Savings", "EUR").await;
    let granted = session(&bench.connections).await;
    let asked = asks(&bench, &granted, "request_archive_account", "Savings");
    let request = shown(&bench).await;
    asked.abort();
    asked.await.expect_err("given up");
    assert!(bench.connections.archivings().is_empty());
    let late = answers(&bench, request.id, true).await;
    assert_eq!(late, Err(AnswerRefused::Gone));
    assert!(!archived(&bench, &savings).await);
}

// AGT-110, AGT-111 — a portfolio that cannot be read refuses the request before anything is
// asked, and the yes given while it cannot be.
#[tokio::test]
async fn agt_110_an_unreadable_portfolio_refuses_the_request_and_the_yes() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = Arc::new(workbench(data_dir.path()).await);
    bench
        .accounts
        .create(
            "Savings".to_string(),
            "Example Bank".to_string(),
            "EUR".to_string(),
            false,
        )
        .await
        .expect("account");
    let granted = session(&bench.connections).await;
    let asked = asks(&bench, &granted, "request_archive_account", "Savings");
    let request = shown(&bench).await;
    assert_eq!(request.account.bank.as_deref(), Some("Example Bank"));

    bench.pool.close().await;
    let answered = answers(&bench, request.id, true).await;
    assert_eq!(answered, Err(AnswerRefused::Unreadable));
    let refused = asked.await.expect("asked").expect_err("not archived");
    assert_eq!(refused.code, "DatabaseError");

    let refused = asks(&bench, &granted, "request_archive_account", "Savings")
        .await
        .expect("asked")
        .expect_err("unreadable");
    assert_eq!(refused.code, "DatabaseError");
    assert!(bench.connections.archivings().is_empty());
}

// AGT-S43 (AGT-087, AGT-090, ACC-061B) — shares gone to an account since archived: a change or a
// replacement that would move their cost there is refused, and the owner is asked nothing.
#[tokio::test]
async fn agt_087_a_cost_moved_in_an_archived_account_is_refused_before_asking() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let accounts = &bench.accounts;
    account_in(&bench, "A1", "EUR").await;
    let a2 = account_in(&bench, "A2", "EUR").await;
    let old = account_in(&bench, "Old Broker", "EUR").await;
    typed(&bench, owner::deposit("A1", "2019-01-15", 2000)).await;
    typed(&bench, owner::buy("A1", "2019-01-20", 10, 100)).await;
    let sale = typed(&bench, owner::sell("A1", "2019-02-01", 4, 150)).await;
    let withdrawal = typed(&bench, owner::withdraw("A1", "2019-02-01", 600)).await;
    let deposit = typed(&bench, owner::deposit("A2", "2019-02-01", 600)).await;
    let purchase = typed(&bench, owner::buy("A2", "2019-02-02", 4, 150)).await;
    let four = purchase.quantity;
    accounts
        .record_transfer(
            &a2,
            &old,
            purchase.asset_id.clone(),
            TransferTerms {
                date: entered("2019-03-01"),
                quantity_sent: four,
                quantity_received: four,
                exchange_rate: EURO,
                note: None,
            },
        )
        .await
        .expect("transfer");
    typed(&bench, owner::sell("Old Broker", "2019-04-01", 4, 150)).await;
    typed(&bench, owner::withdraw("Old Broker", "2019-04-02", 600)).await;
    accounts.archive(&old).await.expect("archived");
    let granted = session(&bench.connections).await;

    for (tool, arguments) in [
        (
            "request_change",
            json!({ "transaction": purchase.id, "price": 140 }),
        ),
        (
            "request_transfer_replacement",
            json!({ "transactions": [sale.id, withdrawal.id, deposit.id, purchase.id] }),
        ),
    ] {
        // A request not refused waits for the owner's answer: the bound keeps that a failure.
        let refusal = tokio::time::timeout(
            Duration::from_secs(5),
            bench.tools.call(&granted, tool, &arguments),
        )
        .await
        .unwrap_or_else(|_| panic!("{tool}: the owner was asked"))
        .expect_err("refused");
        assert_eq!(refusal.code, "ArchivedAccount", "{tool}");
    }
    let stored = accounts.get_transaction_by_id(&purchase.id).await;
    let stored = stored.expect("read").expect("kept");
    assert_eq!(stored.total_amount, purchase.total_amount);
}

// AGT-087 / ACC-061 — a change asked in an archived account is refused for the archive before
// anything it asks, a rate the window would refuse too.
#[tokio::test]
async fn agt_087_a_change_in_an_archived_account_is_refused_for_the_archive_first() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let old = account_in(&bench, "Old Broker", "EUR").await;
    typed(&bench, owner::deposit("Old Broker", "2019-01-15", 600)).await;
    let purchase = typed(&bench, owner::buy("Old Broker", "2019-01-20", 4, 150)).await;
    typed(&bench, owner::sell("Old Broker", "2019-02-01", 4, 150)).await;
    typed(&bench, owner::withdraw("Old Broker", "2019-02-02", 600)).await;
    bench.accounts.archive(&old).await.expect("archived");
    let granted = session(&bench.connections).await;

    let change = json!({ "transaction": purchase.id, "rate": "0.5" });
    let refusal = bench.tools.call(&granted, "request_change", &change).await;

    let refusal = refusal.expect_err("refused");
    assert_eq!(refusal.code, "ArchivedAccount");
}

// AGT-S38 (AGT-080, ACC-061) — a removal asked in an archived account: the request is refused
// as the deletion would refuse it, and the owner is asked nothing.
#[tokio::test]
async fn agt_s38_a_removal_asked_in_an_archived_account_is_refused_unasked() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let old = account_in(&bench, "Old Broker", "EUR").await;
    typed(&bench, owner::deposit("Old Broker", "2019-01-15", 2000)).await;
    // An account is archived only when empty (ACC-060): the withdrawal empties it.
    let withdrawal = typed(&bench, owner::withdraw("Old Broker", "2019-02-01", 2000)).await;
    bench.accounts.archive(&old).await.expect("archived");
    let granted = session(&bench.connections).await;

    // A request not refused waits for the owner's answer: the bound keeps that a failure.
    let refusal = tokio::time::timeout(
        Duration::from_secs(5),
        bench.tools.call(
            &granted,
            "request_removal",
            &json!({ "transaction": withdrawal.id }),
        ),
    )
    .await
    .expect("the owner was asked nothing")
    .expect_err("refused");

    assert_eq!(refusal.code, "ArchivedAccount");
    assert!(bench.connections.removals().is_empty(), "nothing was asked");
    let kept = bench.accounts.get_transaction_by_id(&withdrawal.id).await;
    let kept = kept.expect("read");
    assert!(kept.is_some());
}

// AGT-S39 (AGT-080, AGT-081, AGT-111, ACC-061) — an account archived before the answer: one
// agent asks to archive it, a second to remove a withdrawal typed there; a yes to each, in the
// order asked, archives the account and removes nothing, the archived account the reason given.
#[tokio::test]
async fn agt_s39_a_yes_after_the_account_was_archived_removes_nothing() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = Arc::new(workbench(data_dir.path()).await);
    let old = account_in(&bench, "Old Broker", "EUR").await;
    typed(&bench, owner::deposit("Old Broker", "2019-01-15", 2000)).await;
    // An account is archived only when empty (ACC-060): the withdrawal empties it.
    let withdrawal = typed(&bench, owner::withdraw("Old Broker", "2019-02-01", 2000)).await;
    let first = session(&bench.connections).await;
    let second = session(&bench.connections).await;
    let archiving_asked = asks(&bench, &first, "request_archive_account", "Old Broker");
    let archiving = shown(&bench).await;
    let (tools, id) = (Arc::clone(&bench), withdrawal.id.clone());
    let removal_asked = tokio::spawn(async move {
        tools
            .tools
            .call(&second, "request_removal", &json!({ "transaction": id }))
            .await
    });
    let removal = removal_waiting(&bench.connections).await;
    assert!(archiving.id < removal.id, "the archiving is shown first");

    let archived_answer = answers(&bench, archiving.id, true).await;
    let answered = answer_removal(&bench.connections, &bench.correction, removal.id, true).await;

    assert_eq!(archived_answer, Ok(()));
    archiving_asked.await.expect("asked").expect("archived");
    assert!(archived(&bench, &old).await);
    assert_eq!(
        answered,
        Err(AnswerRefused::NotDone {
            reason: "ArchivedAccount".to_string()
        })
    );
    let refused = removal_asked
        .await
        .expect("asked")
        .expect_err("not removed");
    assert_eq!(refused.code, "ArchivedAccount");
    let kept = bench.accounts.get_transaction_by_id(&withdrawal.id).await;
    let kept = kept.expect("read");
    assert!(kept.is_some());
}

// AGT-S40 (AGT-080, ACC-061B) — a purchase whose shares went to an archived account:
// the removal is refused with the archived account's name, and the owner is asked nothing.
#[tokio::test]
async fn agt_s40_a_removal_that_would_change_an_archived_account_is_refused_unasked() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let accounts = &bench.accounts;
    let a2 = account_in(&bench, "A2", "EUR").await;
    let old = account_in(&bench, "Old Broker", "EUR").await;
    typed(&bench, owner::deposit("A2", "2019-02-01", 2000)).await;
    let first = typed(&bench, owner::buy("A2", "2019-02-02", 4, 150)).await;
    typed(&bench, owner::buy("A2", "2019-02-03", 4, 100)).await;
    let four = first.quantity;
    accounts
        .record_transfer(
            &a2,
            &old,
            first.asset_id.clone(),
            TransferTerms {
                date: entered("2019-03-01"),
                quantity_sent: four,
                quantity_received: four,
                exchange_rate: EURO,
                note: None,
            },
        )
        .await
        .expect("transfer");
    typed(&bench, owner::sell("Old Broker", "2019-04-01", 4, 150)).await;
    typed(&bench, owner::withdraw("Old Broker", "2019-04-02", 600)).await;
    accounts.archive(&old).await.expect("archived");
    let granted = session(&bench.connections).await;

    // A request not refused waits for the owner's answer: the bound keeps that a failure.
    let asked = json!({ "transaction": first.id });
    let refused = tokio::time::timeout(
        Duration::from_secs(5),
        bench.tools.call(&granted, "request_removal", &asked),
    )
    .await
    .expect("the owner was asked nothing")
    .expect_err("refused");

    assert_eq!(refused.code, "ArchivedAccount");
    assert!(
        refused.message.contains("Old Broker"),
        "the archived account is named: {}",
        refused.message
    );
    let kept = accounts.get_transaction_by_id(&first.id).await;
    let kept = kept.expect("read");
    assert!(kept.is_some());
}
