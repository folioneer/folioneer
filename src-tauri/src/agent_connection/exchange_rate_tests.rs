//! The exchange rate an agent gives, from end to end: the tools over a real portfolio.

use crate::context::account::{entered, PaidIn, PaymentTerms, Transaction};
use serde_json::{json, Value};

use super::end_to_end_tests::{change_waiting, session, workbench, Workbench};
use super::gate::answer_change;
use super::requests::ShownValue;
use super::sessions::Granted;
use super::tools::Refusal;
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
            entered(OPENED),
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

/// The stock in dollars the account in euros holds: ten shares, entered with their rate.
async fn with_ardent_held(bench: &Workbench, granted: &Granted) {
    let add = json!({ "name": "Ardent", "reference": "ARD", "currency": "USD", "kind": "Crypto" });
    for (tool, arguments) in [
        ("add_asset", add),
        ("record_opening_balance", opening(Some("0.9"))),
    ] {
        let done = call(bench, granted, tool, arguments).await;
        done.unwrap_or_else(|refusal| panic!("{tool}: {refusal:?}"));
    }
}

async fn transactions(bench: &Workbench) -> usize {
    let account = bench.accounts.get_all().await.expect("accounts").remove(0);
    let all = bench
        .accounts
        .get_all_transactions_for_account(&account.id)
        .await;
    all.expect("transactions").len()
}

// AGT-S31 / AGT-044 / TRX-014 — a purchase previewed, then a purchase, a sale, a dividend and an
// older position without their rate: nothing is recorded, and the agent is told to give it.
#[tokio::test]
async fn agt_s31_an_agent_is_told_to_give_the_rate_each_time() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    with_ardent_held(&bench, &granted).await;
    let before = transactions(&bench).await;

    let trade = json!({ "account": "PEA", "asset": "ARD", "quantity": 5, "price": 100, "date": "2026-03-02" });
    let dividend = json!({ "account": "PEA", "asset": "ARD", "amount": 45, "currency": "USD", "date": "2026-03-02" });
    for (tool, arguments) in [
        ("record_purchase", trade.clone()),
        ("record_sale", trade),
        ("record_dividend", dividend),
        ("record_opening_balance", opening(None)),
    ] {
        let previewing = json!({ "tool": tool, "arguments": arguments });
        for (called, arguments) in [("preview_recording", previewing), (tool, arguments)] {
            let refused = call(&bench, &granted, called, arguments).await;
            let refused = refused.expect_err(tool);
            assert_eq!(refused.code, "ExchangeRateMissing", "{called} {tool}");
            assert!(refused.message.contains("give the USD to EUR rate"));
        }
    }
    assert_eq!(transactions(&bench).await, before);
}

// AGT-S32 / DIV-029 — a dividend paid in the account's currency says it, and takes no rate, one
// of 1 included.
#[tokio::test]
async fn agt_s32_a_dividend_paid_in_euros_is_credited_as_it_is() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    with_ardent_held(&bench, &granted).await;
    let paid = json!({ "account": "PEA", "asset": "ARD", "amount": "45.00", "currency": "EUR", "date": "2026-03-02" });
    let mut rated = paid.clone();
    rated["rate"] = json!(1);
    let refused = call(&bench, &granted, "record_dividend", rated).await;
    assert_eq!(refused.expect_err("a rate").code, "PaymentTakesNoRate");
    let previewing = json!({ "tool": "record_dividend", "arguments": paid });
    let preview = call(&bench, &granted, "preview_recording", previewing).await;
    let preview = preview.expect("previewed");
    let cash = |side: &str| {
        let held = preview[side]["cash"].as_str().expect("cash");
        held.parse::<f64>().expect("a figure")
    };
    assert!((cash("after") - cash("before") - 45.0).abs() < 1e-9);
    let paid = call(&bench, &granted, "record_dividend", paid).await;
    let paid = paid.expect("paid");
    assert_eq!(paid["transaction"]["total_amount"], "45");
    let read = call(
        &bench,
        &granted,
        "list_holdings",
        json!({ "account": "PEA" }),
    )
    .await;
    let read = read.expect("holdings").to_string();
    let after = preview["after"]["cash"].as_str().expect("cash");
    assert!(read.contains(&format!("\"{after}\"")), "{after}: {read}");
}

// AGT-055 / AGT-070 / TRX-024A — an agent corrects the currency of the dividend it recorded: the
// answer and the list give its amount in it. A purchase takes none, and is listed with none.
#[tokio::test]
async fn agt_055_a_dividends_currency_is_corrected_and_listed() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    with_ardent_held(&bench, &granted).await;
    let paid = json!({ "account": "PEA", "asset": "ARD", "amount": 45, "currency": "EUR", "date": "2026-03-02" });
    let paid = call(&bench, &granted, "record_dividend", paid).await;
    let id = paid.expect("paid")["transaction"]["id"].clone();
    let change = json!({ "transaction": id, "currency": "USD", "rate": "0.9" });
    let corrected = call(&bench, &granted, "correct_recording", change).await;
    let corrected = corrected.expect("corrected")["transaction"].clone();
    assert_eq!(corrected["dividend_currency"], "USD");
    assert_eq!(corrected["dividend_amount"], "45");
    assert_eq!(corrected["total_amount"], "40.5");

    let bought = json!({ "account": "PEA", "asset": "ARD", "quantity": 1, "price": 10, "date": "2026-03-02", "rate": "0.9" });
    let bought = call(&bench, &granted, "record_purchase", bought).await;
    let bought = bought.expect("bought")["transaction"]["id"].clone();
    let change = json!({ "transaction": bought, "currency": "EUR" });
    let refused = call(&bench, &granted, "correct_recording", change).await;
    let refused = refused.expect_err("a purchase takes no currency");
    assert_eq!(refused.code, "InvalidArguments");

    let asked = json!({ "account": "PEA" });
    let listed = call(&bench, &granted, "list_transactions", asked).await;
    let listed = listed.expect("listed");
    let rows = listed["transactions"].as_array().expect("rows");
    let currency_of = |id: &Value| {
        let row = rows.iter().find(|row| &row["id"] == id);
        row.expect("the row")["dividend_currency"].clone()
    };
    assert_eq!(currency_of(&id), "USD");
    assert_eq!(currency_of(&bought), Value::Null);
}

// AGT-055 / TRX-026 — a purchase corrected to a new rate follows its unit price.
#[tokio::test]
async fn agt_055_a_purchase_corrected_to_a_new_rate_follows_its_price() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    with_ardent_held(&bench, &granted).await;
    let bought = json!({ "account": "PEA", "asset": "ARD", "quantity": 5, "price": 100, "date": "2026-03-02", "rate": "0.9" });
    let bought = call(&bench, &granted, "record_purchase", bought).await;
    let id = bought.expect("bought")["transaction"]["id"].clone();
    let corrected = json!({ "transaction": id, "rate": "0.8" });
    let corrected = call(&bench, &granted, "correct_recording", corrected).await;
    let corrected = corrected.expect("corrected");
    assert_eq!(corrected["transaction"]["total_amount"], "400");
}

// AGT-S33 / TRX-015 — in the account's currency a purchase needs no rate.
#[tokio::test]
async fn agt_s33_a_purchase_in_the_accounts_currency_needs_no_rate() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    let bought = json!({ "account": "PEA", "asset": "CW8", "quantity": 10, "price": "50.00", "date": "2026-03-02" });
    let bought = call(&bench, &granted, "record_purchase", bought).await;
    let bought = bought.expect("bought");
    assert_eq!(bought["transaction"]["total_amount"], "500");
    assert_eq!(bought["transaction"]["exchange_rate"], "1");
}

// AGT-S34 / TRX-015 — another rate than one is refused there, never replaced; a correction
// refuses it too.
#[tokio::test]
async fn agt_s34_a_rate_where_none_applies_is_refused() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    let mut asked = json!({ "account": "PEA", "asset": "CW8", "quantity": 10, "price": "50.00", "date": "2026-03-02", "rate": "0.90" });
    let before = transactions(&bench).await;
    let refused = call(&bench, &granted, "record_purchase", asked.clone()).await;
    let refused = refused.expect_err("the rate is one");
    assert_eq!(refused.code, "ExchangeRateNotOne");
    assert!(refused.message.contains("the rate is 1"));
    assert_eq!(transactions(&bench).await, before);

    asked["rate"] = json!(1);
    let bought = call(&bench, &granted, "record_purchase", asked).await;
    let id = bought.expect("bought")["transaction"]["id"].clone();
    let corrected = json!({ "transaction": id, "rate": "0.90" });
    let refused = call(&bench, &granted, "correct_recording", corrected).await;
    let refused = refused.expect_err("the rate is one");
    assert_eq!(refused.code, "ExchangeRateNotOne");
}

// AGT-S44 / DIV-029 — a dividend, or a return of capital, that says no currency: nothing is
// recorded, previewed either, and the agent is told which two it can be.
#[tokio::test]
async fn agt_s44_an_agent_is_told_to_give_the_currency() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    with_ardent_held(&bench, &granted).await;
    let before = transactions(&bench).await;
    let paid = json!({ "account": "PEA", "asset": "ARD", "amount": 45, "date": "2026-03-02" });
    for tool in ["record_dividend", "record_return_of_capital"] {
        let previewing = json!({ "tool": tool, "arguments": paid });
        for (called, arguments) in [("preview_recording", previewing), (tool, paid.clone())] {
            let refused = call(&bench, &granted, called, arguments).await;
            let refused = refused.expect_err(tool);
            assert_eq!(refused.code, "PaymentCurrencyMissing", "{called} {tool}");
            assert!(refused.message.contains("say USD or EUR"));
        }
    }
    assert_eq!(transactions(&bench).await, before);
}

/// 80.00 of a dividend at a rate of one, in `currency`.
fn eighty(currency: &str) -> PaymentTerms {
    let paid_in = PaidIn::new(currency, 1_000_000);
    PaymentTerms::new(entered("2026-03-02"), 80_000_000, paid_in, None)
}

/// A dividend of 80.00 € from the asset in dollars, typed by the owner.
async fn eighty_euros_typed(bench: &Workbench) -> Transaction {
    let assets = bench.assets.get_all_assets().await.expect("assets");
    let ardent = assets.into_iter().find(|asset| asset.reference == "ARD");
    let account = bench.accounts.get_all().await.expect("accounts").remove(0);
    bench
        .accounts
        .record_dividend(&account.id, ardent.expect("the asset").id, eighty("EUR"))
        .await
        .expect("typed")
}

// AGT-S45 (AGT-087, AGT-088, DIV-030) — 80.00 € that were 80.00 $ at a rate of 1: the owner is
// shown that the currency alone changes, and says yes; the cash is the same.
#[tokio::test]
async fn agt_s45_an_agent_asks_to_change_a_dividends_currency() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    with_ardent_held(&bench, &granted).await;
    let typed = eighty_euros_typed(&bench).await;

    let change = json!({ "transaction": typed.id, "currency": "USD", "rate": 1 });
    let asked = call(&bench, &granted, "request_change", change);
    let answer = async {
        let request = change_waiting(&bench.connections).await;
        assert_eq!(request.moved, [ShownValue::Currency]);
        assert_eq!(
            request.transaction.received_currency.as_deref(),
            Some("EUR")
        );
        assert_eq!(request.becomes.received_currency.as_deref(), Some("USD"));
        assert_eq!(request.becomes.amount, request.transaction.amount);
        answer_change(&bench.connections, &bench.correction, request.id, true).await
    };
    let (changed, answered) = tokio::join!(asked, answer);
    answered.expect("answered");
    let changed = changed.expect("changed");
    assert_eq!(changed["status"], "changed");
    let stored = bench.accounts.get_transaction_by_id(&typed.id).await;
    let stored = stored.expect("read").expect("there");
    assert_eq!(stored.dividend_currency.as_deref(), Some("USD"));
    assert_eq!(stored.dividend_amount, Some(80_000_000));
    assert_eq!(stored.total_amount, typed.total_amount);
}

// AGT-081 / AGT-088 — the currency alone changed since the owner was shown the dividend: the
// yes changes nothing.
#[tokio::test]
async fn agt_088_a_currency_changed_meanwhile_refuses_the_yes() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    with_ardent_held(&bench, &granted).await;
    let typed = eighty_euros_typed(&bench).await;

    let change = json!({ "transaction": typed.id, "note": "Interim" });
    let asked = call(&bench, &granted, "request_change", change);
    let answer = async {
        let request = change_waiting(&bench.connections).await;
        let account = &typed.account_id;
        let corrected = bench
            .accounts
            .correct_payment(account, &typed.id, eighty("USD"));
        corrected.await.expect("corrected meanwhile");
        answer_change(&bench.connections, &bench.correction, request.id, true).await
    };
    let (changed, answered) = tokio::join!(asked, answer);
    answered.expect_err("not done");
    let changed = changed.expect_err("not changed");
    assert_eq!(changed.code, "TransactionChanged");
    let stored = bench.accounts.get_transaction_by_id(&typed.id).await;
    let stored = stored.expect("read").expect("there");
    assert_eq!(stored.note, None);
}
