//! A return of capital and an agent, from end to end: the tools over a real portfolio; and what
//! the tools say is no return of capital and no dividend — a dividend paid in shares.

use crate::context::account::entered;
use crate::context::account::{PaidIn, PaymentTerms, Transaction, TransactionType};
use crate::context::asset::{AssetClass, CreateAssetDTO};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;

use super::end_to_end_tests::{
    account_in, change_waiting, owner, removal_waiting, replacement_waiting, session, typed,
    workbench, written_rows, Workbench,
};
use super::gate::{answer_change, answer_removal, answer_replacement, AnswerRefused};
use super::sessions::Granted;
use super::tools::Refusal;

const M: i64 = 1_000_000;

async fn call(
    bench: &Workbench,
    granted: &Granted,
    tool: &str,
    arguments: Value,
) -> Result<Value, Refusal> {
    bench.tools.call(granted, tool, &arguments).await
}

/// The account on the evening of `date`, as a preview reads it: its cash and its holdings.
async fn account_on(bench: &Workbench, granted: &Granted, account: &str, date: &str) -> Value {
    let deposit = json!({ "account": account, "amount": 1, "date": date });
    let previewed = call(
        bench,
        granted,
        "preview_recording",
        json!({ "tool": "record_deposit", "arguments": deposit }),
    )
    .await
    .expect("previewed");
    previewed["before"].clone()
}

/// The id of the seeded asset, CW8.
async fn cw8(bench: &Workbench) -> String {
    let assets = bench.assets.get_all_assets().await.expect("assets");
    let found = assets.into_iter().find(|asset| asset.reference == "CW8");
    found.expect("CW8").id
}

/// A return of capital of CW8 the owner typed in `account_id`: it carries no mark.
async fn typed_return_of_capital(
    bench: &Workbench,
    account_id: &str,
    date: &str,
    amount: i64,
) -> Transaction {
    let terms = PaymentTerms::new(entered(date), amount * M, PaidIn::new("EUR", M), None);
    bench
        .accounts
        .record_return_of_capital(account_id, cw8(bench).await, terms)
        .await
        .expect("a return of capital the owner typed")
}

/// The one return of capital `list_transactions` gives of `account`.
async fn listed_return_of_capital(bench: &Workbench, granted: &Granted, account: &str) -> Value {
    let listed = call(
        bench,
        granted,
        "list_transactions",
        json!({ "account": account, "transaction_type": "returnofcapital" }),
    )
    .await
    .expect("listed");
    let rows = listed["transactions"].as_array().expect("transactions");
    assert_eq!(rows.len(), 1, "{listed}");
    rows[0].clone()
}

// AGT-S35 (AGT-065I, AGT-072, AGT-070, ROC-020, ROC-021, ROC-050) — a return of capital read
// on a statement: previewed with the account before and after, nothing written, then
// recorded — the cash credited, the average price lowered, the journal saying an agent
// recorded it and giving its raw values.
#[tokio::test]
async fn agt_s35_a_return_of_capital_on_a_statement_is_previewed_then_recorded() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    let bought = json!({ "account": "PEA", "asset": "CW8", "quantity": 100, "price": 20, "date": "2026-02-02" });
    call(&bench, &granted, "record_purchase", bought)
        .await
        .expect("bought");
    let written = written_rows(&bench).await;
    let paid_back = json!({ "account": "PEA", "asset": "CW8", "amount": 30, "date": "2026-03-02" });

    let previewed = call(
        &bench,
        &granted,
        "preview_recording",
        json!({ "tool": "record_return_of_capital", "arguments": paid_back.clone() }),
    )
    .await
    .expect("previewed");
    assert_eq!(previewed["status"], "previewed");
    assert_eq!(
        previewed["transaction"]["transaction_type"],
        "ReturnOfCapital"
    );
    assert_eq!(previewed["transaction"]["id"], Value::Null);
    assert_eq!(previewed["transaction"]["quantity"], "30");
    assert_eq!(previewed["transaction"]["total_amount"], "30");
    assert_eq!(previewed["before"]["cash"], "3000");
    assert_eq!(previewed["before"]["holdings"][0]["average_price"], "20");
    assert_eq!(previewed["after"]["cash"], "3030");
    assert_eq!(previewed["after"]["holdings"][0]["quantity"], "100");
    assert_eq!(previewed["after"]["holdings"][0]["average_price"], "19.7");
    assert_eq!(written_rows(&bench).await, written, "nothing was written");

    let recorded = call(&bench, &granted, "record_return_of_capital", paid_back)
        .await
        .expect("recorded");
    assert_eq!(recorded["status"], "recorded");
    assert_eq!(
        recorded["transaction"]["transaction_type"],
        "ReturnOfCapital"
    );
    assert_eq!(recorded["transaction"]["total_amount"], "30");
    let evening = account_on(&bench, &granted, "PEA", "2026-03-02").await;
    assert_eq!(evening["cash"], "3030");
    assert_eq!(evening["holdings"][0]["quantity"], "100");
    assert_eq!(evening["holdings"][0]["average_price"], "19.7");

    let row = listed_return_of_capital(&bench, &granted, "PEA").await;
    assert_eq!(row["id"], recorded["transaction"]["id"]);
    assert_eq!(row["recorded_by"]["by"], "session");
    assert_eq!(row["asset"], "CW8");
    assert_eq!(row["quantity"], "30");
    assert_eq!(row["total_amount"], "30");
    assert_eq!(
        row["return_of_capital"],
        json!({
            "received_currency": "EUR",
            "return_beyond_cost": "0",
            "quantity_held": "100",
            "cost_before": "2000",
            "cost_lowered": "30",
            "lots": [],
        })
    );
    // AGT-070 — no other transaction carries a return of capital's raw values.
    let all = call(
        &bench,
        &granted,
        "list_transactions",
        json!({ "account": "PEA" }),
    )
    .await
    .expect("listed");
    assert_eq!(all["transactions"][0]["return_of_capital"], Value::Null);
}

// AGT-S36 (AGT-065I, ROC-010, DIV-029, TRX-014) — a fund in dollars held in an account in
// euros: a return of capital already paid in euros says it and takes no rate; in dollars it is
// refused without one, and recorded with it.
#[tokio::test]
async fn agt_s36_a_return_of_capital_paid_in_the_accounts_currency_takes_no_rate() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    bench
        .assets
        .create_asset(CreateAssetDTO {
            kind: None,
            name: "Dollar Income Fund".to_string(),
            reference: "DIF".to_string(),
            isin: None,
            class: AssetClass::ETF,
            currency: "USD".to_string(),
            risk_level: 3,
            category_id: "default-uncategorized".to_string(),
            exchange: None,
            interest_bearing: false,
        })
        .await
        .expect("the fund");
    let bought = json!({ "account": "PEA", "asset": "DIF", "quantity": 10, "price": 50, "rate": 1, "date": "2026-02-02" });
    call(&bench, &granted, "record_purchase", bought)
        .await
        .expect("bought");

    let no_rate = json!({ "account": "PEA", "asset": "DIF", "amount": 41, "currency": "USD", "date": "2026-03-02" });
    let refused = call(
        &bench,
        &granted,
        "record_return_of_capital",
        no_rate.clone(),
    )
    .await
    .expect_err("no rate between two currencies");
    assert_eq!(refused.code, "ExchangeRateMissing");
    let refused = call(
        &bench,
        &granted,
        "preview_recording",
        json!({ "tool": "record_return_of_capital", "arguments": no_rate }),
    )
    .await
    .expect_err("previewed as it would be refused");
    assert_eq!(refused.code, "ExchangeRateMissing");

    let in_euros = json!({ "account": "PEA", "asset": "DIF", "amount": 41, "currency": "EUR", "date": "2026-03-02" });
    call(&bench, &granted, "record_return_of_capital", in_euros)
        .await
        .expect("recorded in euros");
    let evening = account_on(&bench, &granted, "PEA", "2026-03-02").await;
    assert_eq!(evening["cash"], "4541");
    assert_eq!(evening["holdings"][0]["average_price"], "45.9");
    let row = listed_return_of_capital(&bench, &granted, "PEA").await;
    assert_eq!(row["return_of_capital"]["received_currency"], "EUR");

    let in_dollars = json!({ "account": "PEA", "asset": "DIF", "amount": 10, "currency": "USD", "rate": "0.9", "date": "2026-04-01" });
    let recorded = call(&bench, &granted, "record_return_of_capital", in_dollars)
        .await
        .expect("recorded in dollars");
    assert_eq!(recorded["transaction"]["quantity"], "10");
    assert_eq!(recorded["transaction"]["total_amount"], "9");

    // AGT-055 / ROC-030 — its rate is corrected alone, and a corrected total keeps the rate
    // it was recorded with.
    let id = recorded["transaction"]["id"].clone();
    let rated = json!({ "transaction": id, "rate": "0.8" });
    let corrected = call(&bench, &granted, "correct_recording", rated)
        .await
        .expect("the rate corrected");
    assert_eq!(corrected["transaction"]["quantity"], "10");
    assert_eq!(corrected["transaction"]["total_amount"], "8");
    let doubled = json!({ "transaction": id, "amount": 20 });
    let corrected = call(&bench, &granted, "correct_recording", doubled)
        .await
        .expect("the total corrected");
    assert_eq!(corrected["transaction"]["exchange_rate"], "0.8");
    assert_eq!(corrected["transaction"]["total_amount"], "16");
}

// AGT-070 (ROC-022, ROC-050) — under FIFO the listing gives each lot a return of capital
// lowered and what the lots could not absorb: the older lot is exhausted, the rest realized.
#[tokio::test]
async fn agt_070_a_return_of_capital_is_listed_with_the_lots_it_lowered() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    let depot = json!({ "name": "Depot", "currency": "EUR", "country": "DE" });
    call(&bench, &granted, "add_account", depot)
        .await
        .expect("an account under FIFO");
    for (tool, arguments) in [
        (
            "record_deposit",
            json!({ "account": "Depot", "amount": 1000, "date": "2026-01-05" }),
        ),
        (
            "record_purchase",
            json!({ "account": "Depot", "asset": "CW8", "quantity": 10, "price": 10, "date": "2026-02-02" }),
        ),
        (
            "record_purchase",
            json!({ "account": "Depot", "asset": "CW8", "quantity": 10, "price": 30, "date": "2026-03-02" }),
        ),
        (
            "record_return_of_capital",
            json!({ "account": "Depot", "asset": "CW8", "amount": 300, "date": "2026-04-01" }),
        ),
    ] {
        call(&bench, &granted, tool, arguments).await.expect(tool);
    }

    let row = listed_return_of_capital(&bench, &granted, "Depot").await;
    assert_eq!(
        row["return_of_capital"],
        json!({
            "received_currency": "EUR",
            "return_beyond_cost": "50",
            "quantity_held": "20",
            "cost_before": "400",
            "cost_lowered": "250",
            "lots": [
                { "acquired_on": "2026-02-02", "cost_lowered": "100" },
                { "acquired_on": "2026-03-02", "cost_lowered": "150" },
            ],
        })
    );
}

// AGT-S37 (AGT-063, FSD-022) — a dividend paid in shares is recorded as free shares: the
// shares come in, the cash does not move; and the tools say so, as they say where a fraction
// paid in cash goes.
#[tokio::test]
async fn agt_s37_a_dividend_paid_in_shares_is_recorded_as_free_shares() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    let bought = json!({ "account": "PEA", "asset": "CW8", "quantity": 100, "price": 20, "date": "2026-02-02" });
    call(&bench, &granted, "record_purchase", bought)
        .await
        .expect("bought");

    let definitions = super::definitions::definitions();
    let text_of = |name: &str| {
        let tool = definitions.iter().find(|tool| tool.name == name);
        tool.expect("the tool").description
    };
    for tool in ["record_dividend", "record_return_of_capital"] {
        let text = text_of(tool);
        assert!(text.contains("paid in shares"), "{tool}: {text}");
        assert!(text.contains("record_free_shares"), "{tool}: {text}");
    }
    let free_shares = text_of("record_free_shares");
    assert!(
        free_shares.contains("a dividend paid in shares"),
        "{free_shares}"
    );
    assert!(free_shares.contains("record_fraction"), "{free_shares}");
    assert!(
        text_of("record_split").contains("record_fraction"),
        "the split says where a fraction paid in cash alone goes"
    );

    let received = json!({ "account": "PEA", "asset": "CW8", "quantity": 5, "date": "2026-03-02" });
    let recorded = call(&bench, &granted, "record_free_shares", received)
        .await
        .expect("recorded");
    assert_eq!(recorded["transaction"]["transaction_type"], "FreeShares");
    let evening = account_on(&bench, &granted, "PEA", "2026-03-02").await;
    assert_eq!(evening["holdings"][0]["quantity"], "105");
    assert_eq!(evening["cash"], "3000");
}

// AGT-065I (ROC-011, ROC-030, ROC-031, ROC-040) — an agent's return of capital is refused,
// counted, corrected and cancelled by the window's rules; a correction is previewed first.
#[tokio::test]
async fn agt_065i_a_return_of_capital_is_refused_corrected_and_cancelled_as_the_windows() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    let bought = json!({ "account": "PEA", "asset": "CW8", "quantity": 100, "price": 20, "date": "2026-02-02" });
    let purchase = call(&bench, &granted, "record_purchase", bought)
        .await
        .expect("bought");

    for (arguments, code) in [
        (
            json!({ "account": "PEA", "asset": "CW8", "amount": 30, "date": "2026-01-15" }),
            "ReturnOfCapitalBeforeHolding",
        ),
        (
            json!({ "account": "PEA", "asset": "CW8", "date": "2026-03-02" }),
            "MissingArgument",
        ),
        (
            json!({ "account": "PEA", "asset": "CW8", "amount": 0, "date": "2026-03-02" }),
            "AmountNotPositive",
        ),
        (
            json!({ "account": "PEA", "asset": "CW8", "amount": 30, "rate": "0.9", "date": "2026-03-02" }),
            "ExchangeRateNotOne",
        ),
        (
            json!({ "account": "PEA", "asset": "NOPE", "amount": 30 }),
            "AssetNotFound",
        ),
    ] {
        let refused = call(
            &bench,
            &granted,
            "record_return_of_capital",
            arguments.clone(),
        )
        .await
        .expect_err("refused");
        assert_eq!(refused.code, code, "{arguments}");
    }

    let before = bench.connections.sessions()[0].transactions_recorded;
    let paid_back = json!({ "account": "PEA", "asset": "CW8", "amount": 30, "date": "2026-03-02", "note": "Statement of March" });
    let recorded = call(&bench, &granted, "record_return_of_capital", paid_back)
        .await
        .expect("recorded");
    let id = recorded["transaction"]["id"].as_str().expect("id");
    assert_eq!(recorded["transaction"]["note"], "Statement of March");
    assert_eq!(
        bench.connections.sessions()[0].transactions_recorded,
        before + 1,
        "counted as a recording of the session"
    );

    // ROC-030, AGT-073 — the correction previewed, then made: the total received and the cash.
    let corrected = json!({ "transaction": id, "amount": 45 });
    let previewed = call(
        &bench,
        &granted,
        "preview_recording",
        json!({ "tool": "correct_recording", "arguments": corrected.clone() }),
    )
    .await
    .expect("the correction previewed");
    assert_eq!(previewed["transaction"]["quantity"], "45");
    assert_eq!(previewed["transaction"]["total_amount"], "45");
    assert_eq!(previewed["transaction"]["realized_pnl"], Value::Null);
    assert_eq!(previewed["before"]["cash"], "3030");
    assert_eq!(previewed["after"]["cash"], "3045");
    assert_eq!(previewed["after"]["holdings"][0]["average_price"], "19.55");
    let stored = bench
        .accounts
        .get_transaction_by_id(id)
        .await
        .expect("read")
        .expect("kept");
    assert_eq!(stored.total_amount, 30 * M, "nothing written");

    let changed = call(&bench, &granted, "correct_recording", corrected)
        .await
        .expect("corrected");
    assert_eq!(changed["transaction"]["total_amount"], "45");
    assert_eq!(changed["transaction"]["note"], "Statement of March");
    let evening = account_on(&bench, &granted, "PEA", "2026-03-02").await;
    assert_eq!(evening["holdings"][0]["average_price"], "19.55");

    // ROC-030 / ROC-031 — neither its own date nor another's removal leaves it before the
    // asset was first held.
    let moved = json!({ "transaction": id, "date": "2026-01-15" });
    for (arguments, code) in [
        (moved.clone(), "ReturnOfCapitalBeforeHolding"),
        // AGT-055 — a return of capital takes an amount, no quantity.
        (
            json!({ "transaction": id, "quantity": 2 }),
            "InvalidArguments",
        ),
    ] {
        let previewed = json!({ "tool": "correct_recording", "arguments": arguments });
        let refused = call(&bench, &granted, "preview_recording", previewed.clone())
            .await
            .expect_err("previewed as it would be refused");
        assert_eq!(refused.code, code, "{previewed}");
    }
    let refused = call(&bench, &granted, "correct_recording", moved)
        .await
        .expect_err("before the asset was first held");
    assert_eq!(refused.code, "ReturnOfCapitalBeforeHolding");
    let refused = call(
        &bench,
        &granted,
        "cancel_recording",
        json!({ "transaction": purchase["transaction"]["id"] }),
    )
    .await
    .expect_err("the purchase that first brought the asset in");
    assert_eq!(refused.code, "ReturnOfCapitalBeforeHolding");

    // ROC-040 — cancelled as any recording: the cash and the cost come back.
    call(
        &bench,
        &granted,
        "cancel_recording",
        json!({ "transaction": id }),
    )
    .await
    .expect("cancelled");
    let evening = account_on(&bench, &granted, "PEA", "2026-03-02").await;
    assert_eq!(evening["cash"], "3000");
    assert_eq!(evening["holdings"][0]["average_price"], "20");
}

// AGT-072 (ROC-022) — what a return of capital brings beyond the holding's cost is read once it
// is recorded: its preview gives no realized result, whatever the amount.
#[tokio::test]
async fn agt_072_a_return_beyond_the_cost_is_read_once_recorded_not_previewed() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    let bought = json!({ "account": "PEA", "asset": "CW8", "quantity": 10, "price": 2, "date": "2026-02-02" });
    call(&bench, &granted, "record_purchase", bought)
        .await
        .expect("bought");
    let paid_back = json!({ "account": "PEA", "asset": "CW8", "amount": 30, "date": "2026-03-02" });

    let previewed = call(
        &bench,
        &granted,
        "preview_recording",
        json!({ "tool": "record_return_of_capital", "arguments": paid_back.clone() }),
    )
    .await
    .expect("previewed");
    let transaction = previewed["transaction"].as_object().expect("an object");
    assert_eq!(transaction.get("realized_pnl"), Some(&Value::Null));

    call(&bench, &granted, "record_return_of_capital", paid_back)
        .await
        .expect("recorded");
    let row = listed_return_of_capital(&bench, &granted, "PEA").await;
    assert_eq!(row["return_of_capital"]["return_beyond_cost"], "10");
}

// AGT-072 (#480) — a `tool` that is missing or not text is refused as a missing argument, the
// reason naming the calls previewed as it does for any other tool.
#[tokio::test]
async fn agt_072_a_missing_tool_is_refused_naming_the_seventeen_calls() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    let refusal_of = |arguments: Value| call(&bench, &granted, "preview_recording", arguments);

    let other = refusal_of(json!({ "tool": "record_interest", "arguments": {} }))
        .await
        .expect_err("not previewed");
    for arguments in [
        json!({ "arguments": {} }),
        json!({ "tool": null, "arguments": {} }),
        json!({ "tool": 3, "arguments": {} }),
        json!({ "tool": " ", "arguments": {} }),
    ] {
        let missing = refusal_of(arguments.clone()).await.expect_err("missing");
        assert_eq!(missing.code, "MissingArgument", "{arguments}");
        assert!(
            missing.message.contains(&other.message),
            "{}",
            missing.message
        );
    }
    // AGT-048A — a text too long is refused as any other argument's.
    let long = json!({ "tool": "x".repeat(5_000), "arguments": {} });
    let refused = refusal_of(long).await.expect_err("too long");
    assert_eq!(refused.code, "InvalidArguments");
    assert!(refused.message.contains("longer"), "{}", refused.message);
}

// AGT-077 — the description of `describe_rules` names the return of capital among the rules its
// answer states.
#[test]
fn agt_077_the_description_of_the_rules_names_the_return_of_capital() {
    let definitions = super::definitions::definitions();
    let rules = definitions
        .iter()
        .find(|tool| tool.name == "describe_rules")
        .expect("declared");
    assert!(
        rules.description.contains("returns of capital"),
        "{}",
        rules.description
    );
}

// AGT-072, AGT-046 — `preview_recording` previews seventeen calls, the return of capital
// among them, and names them when it refuses another; the tool is declared as a recording.
#[tokio::test]
async fn agt_072_the_return_of_capital_is_one_of_the_seventeen_calls_previewed() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;

    let refused = call(
        &bench,
        &granted,
        "preview_recording",
        json!({ "tool": "record_interest", "arguments": {} }),
    )
    .await
    .expect_err("not previewed");
    assert_eq!(refused.code, "InvalidArguments");
    let named: Vec<&str> = refused
        .message
        .trim_start_matches("preview_recording previews ")
        .split(", ")
        .collect();
    assert_eq!(named.len(), 17, "{}", refused.message);
    assert!(named.contains(&"record_return_of_capital"));

    let definitions = super::definitions::definitions();
    let tool = definitions
        .iter()
        .find(|tool| tool.name == "record_return_of_capital")
        .expect("declared");
    assert_eq!(tool.title, "Record a return of capital");
    assert!(!tool.only_reads);
    assert_eq!(
        tool.input_schema["required"],
        json!(["account", "asset", "amount"])
    );
    let preview = definitions
        .iter()
        .find(|tool| tool.name == "preview_recording");
    let preview = preview.expect("declared").description;
    assert!(preview.contains("record_return_of_capital"), "{preview}");
    for tool in ["correct_recording", "request_change"] {
        let amount = definitions
            .iter()
            .find(|definition| definition.name == tool);
        let amount = amount.expect("declared").input_schema["properties"]["amount"]["description"]
            .to_string();
        assert!(amount.contains("return of capital"), "{tool}: {amount}");
    }
}

// AGT-081, AGT-087 (ROC-030) — a return of capital the owner typed: a removal asked shows
// its total received as its quantity, and a change asked of its amount is made on the
// owner's yes.
#[tokio::test]
async fn agt_087_an_agent_asks_to_change_and_to_remove_a_return_of_capital_the_owner_typed() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = Arc::new(workbench(data_dir.path()).await);
    let granted = session(&bench.connections).await;
    let account = bench.accounts.get_all().await.expect("accounts").remove(0);
    typed(&bench, owner::buy("PEA", "2026-02-02", 10, 100)).await;
    let paid_back = typed_return_of_capital(&bench, &account.id, "2026-03-02", 30).await;
    let ask = |tool: &'static str, arguments: Value| {
        let (bench, granted) = (Arc::clone(&bench), granted.clone());
        tokio::spawn(async move { bench.tools.call(&granted, tool, &arguments).await })
    };

    let asked = ask(
        "request_change",
        json!({ "transaction": paid_back.id, "amount": 45 }),
    );
    let request = change_waiting(&bench.connections).await;
    assert_eq!(request.transaction.kind, TransactionType::ReturnOfCapital);
    assert_eq!(request.transaction.quantity, "30");
    assert_eq!(request.becomes.amount, 45 * M);
    answer_change(&bench.connections, &bench.correction, request.id, true)
        .await
        .expect("changed");
    let changed = asked.await.expect("asked").expect("changed");
    assert_eq!(changed["status"], "changed");
    assert_eq!(changed["transaction"]["quantity"], "45");
    assert_eq!(changed["transaction"]["total_amount"], "45");

    let asked = ask("request_removal", json!({ "transaction": paid_back.id }));
    let request = removal_waiting(&bench.connections).await;
    assert_eq!(request.transaction.kind, TransactionType::ReturnOfCapital);
    assert_eq!(request.transaction.quantity, "45");
    assert_eq!(request.transaction.amount, 45 * M);
    assert_eq!(request.transaction.asset_reference.as_deref(), Some("CW8"));
    answer_removal(&bench.connections, &bench.correction, request.id, true)
        .await
        .expect("removed");
    asked.await.expect("asked").expect("removed");
    let stored = bench.accounts.get_transaction_by_id(&paid_back.id).await;
    let stored = stored.expect("read");
    assert!(stored.is_none());
}

// AGT-090 / ROC-031 — a replacement whose transfer in comes after a return of capital the
// purchase it removes made held is refused: on the owner's yes when the return of capital
// came while the request waited, nothing written; before asking once it is there.
#[tokio::test]
async fn agt_090_a_replacement_leaving_a_return_of_capital_before_any_holding_is_refused() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = Arc::new(workbench(data_dir.path()).await);
    let granted = session(&bench.connections).await;
    account_in(&bench, "A1", "EUR").await;
    account_in(&bench, "A2", "EUR").await;
    typed(&bench, owner::deposit("A1", "2019-01-15", 2000)).await;
    typed(&bench, owner::buy("A1", "2019-01-20", 10, 100)).await;
    let deposit = typed(&bench, owner::deposit("A2", "2019-02-01", 600)).await;
    let purchase = typed(&bench, owner::buy("A2", "2019-02-02", 4, 150)).await;
    let sale = typed(&bench, owner::sell("A1", "2019-04-01", 4, 150)).await;
    let withdrawal = typed(&bench, owner::withdraw("A1", "2019-04-02", 600)).await;
    let four = json!({ "transactions": [sale.id, withdrawal.id, deposit.id, purchase.id] });
    let ask = || {
        let (bench, granted, four) = (Arc::clone(&bench), granted.clone(), four.clone());
        tokio::spawn(async move {
            bench
                .tools
                .call(&granted, "request_transfer_replacement", &four)
                .await
        })
    };

    let asked = ask();
    let request = replacement_waiting(&bench.connections).await;
    let paid_back = json!({ "account": "A2", "asset": "CW8", "amount": 4, "date": "2019-03-01" });
    call(&bench, &granted, "record_return_of_capital", paid_back)
        .await
        .expect("held since the purchase");
    assert_eq!(
        answer_replacement(&bench.connections, &bench.transfers, request.id, true).await,
        Err(AnswerRefused::NotDone {
            reason: "ReturnOfCapitalBeforeHolding".to_string()
        })
    );
    let refused = asked.await.expect("asked").expect_err("not replaced");
    assert_eq!(refused.code, "ReturnOfCapitalBeforeHolding");
    let stored = bench.accounts.get_transaction_by_id(&purchase.id).await;
    let stored = stored.expect("read").expect("kept");
    assert_eq!(stored.transfer_id, None, "the four stand as typed");

    // A request not refused waits for the owner's answer: the bound keeps that a failure.
    let refused = tokio::time::timeout(Duration::from_secs(10), ask())
        .await
        .expect("refused before asking")
        .expect("asked")
        .expect_err("the transfer in comes after the return of capital");
    assert_eq!(refused.code, "ReturnOfCapitalBeforeHolding");
    assert!(bench.connections.replacements().is_empty());
}

// AGT-077 (ROC-021, ROC-022, ROC-023, ROC-024) — the rules described say how a return of
// capital moves a cost, that it is no income, and how it counts in a return.
#[tokio::test]
async fn agt_077_the_rules_described_say_what_a_return_of_capital_does() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;

    let described = call(&bench, &granted, "describe_rules", json!({}))
        .await
        .expect("described");
    let rules = described["rules"].as_array().expect("rules");
    let cited: Vec<&str> = rules
        .iter()
        .filter_map(|rule| rule["rules"].as_array())
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    for id in ["ROC-021", "ROC-022", "ROC-023", "ROC-024"] {
        assert!(cited.contains(&id), "{id} is not described");
    }
}
