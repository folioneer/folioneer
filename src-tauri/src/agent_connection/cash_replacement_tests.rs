//! AGT-094 to AGT-097 — a withdrawal and a deposit replaced with the cash transfer they stand
//! for, from end to end: the tools over a real portfolio.

use std::sync::Arc;

use serde_json::{json, Value};

use super::end_to_end_tests::{
    account_in, owner, replacement_waiting, session, typed, workbench, Workbench,
};
use super::gate::answer_replacement;
use super::requests::ReplacedWith;
use super::sessions::{Granted, MAX_RECORDINGS};
use super::tools::Refusal;

const M: i64 = 1_000_000;

/// A portfolio with the accounts Bank (EUR, 5,000.00 of cash from 5 January 2026), Broker
/// (EUR) and Dollars (USD), and a session of an agent on it.
struct Pair {
    bench: Arc<Workbench>,
    granted: Granted,
    _data_dir: tempfile::TempDir,
}

impl Pair {
    async fn new() -> Self {
        let data_dir = tempfile::tempdir().expect("tempdir");
        let bench = workbench(data_dir.path()).await;
        for (name, currency) in [("Bank", "EUR"), ("Broker", "EUR"), ("Dollars", "USD")] {
            account_in(&bench, name, currency).await;
        }
        typed(&bench, owner::deposit("Bank", "2026-01-05", 5000)).await;
        let granted = session(&bench.connections).await;
        Self {
            bench: Arc::new(bench),
            granted,
            _data_dir: data_dir,
        }
    }

    async fn call(&self, tool: &str, arguments: Value) -> Result<Value, Refusal> {
        self.bench.tools.call(&self.granted, tool, &arguments).await
    }

    /// The id of what the agent records with `tool` of `amount` into or out of `account`.
    async fn recorded(&self, tool: &str, account: &str, date: &str, amount: &str) -> String {
        let recorded = self
            .call(
                tool,
                json!({ "account": account, "amount": amount, "date": date }),
            )
            .await
            .expect("recorded");
        recorded["transaction"]["id"]
            .as_str()
            .expect("an id")
            .to_string()
    }

    /// The account's details as `list_holdings` gives them.
    async fn account(&self, name: &str) -> Value {
        self.call("list_holdings", json!({ "account": name }))
            .await
            .expect("read")
    }

    /// The cash `name` holds, as `list_holdings` gives its cash holding.
    async fn cash(&self, name: &str) -> Value {
        let account = self.account(name).await;
        let holdings = account["holdings"].as_array().expect("holdings");
        holdings
            .iter()
            .find(|holding| {
                holding["asset_id"]
                    .as_str()
                    .is_some_and(|id| id.starts_with("system-cash-"))
            })
            .map_or(Value::Null, |holding| holding["quantity"].clone())
    }

    /// The transactions of `name`, as `list_transactions` gives them.
    async fn transactions(&self, name: &str) -> Vec<Value> {
        let listed = self
            .call("list_transactions", json!({ "account": name }))
            .await
            .expect("listed");
        listed["transactions"]
            .as_array()
            .expect("transactions")
            .clone()
    }

    /// The side of a transfer `name` holds.
    async fn side(&self, name: &str) -> Value {
        let sides: Vec<Value> = self
            .transactions(name)
            .await
            .into_iter()
            .filter(|tx| {
                matches!(
                    tx["transaction_type"].as_str(),
                    Some("TransferOut" | "TransferIn")
                )
            })
            .collect();
        assert_eq!(sides.len(), 1, "{name} holds one side");
        sides[0].clone()
    }

    async fn count(&self, query: &'static str) -> i64 {
        sqlx::query_scalar(query)
            .fetch_one(&self.bench.pool)
            .await
            .expect("count")
    }
}

// AGT-094 / AGT-095 / AGT-097 (AGT-S9) — two an agent recorded are one cash transfer, on the
// deposit's day, marked with the session; both accounts keep their cash, and their net cash
// input is what it was before the two.
#[tokio::test]
async fn agt_097_a_session_replaces_a_withdrawal_and_a_deposit_with_a_cash_transfer() {
    let pair = Pair::new().await;
    let (bank, broker) = (pair.account("Bank").await, pair.account("Broker").await);
    let withdrawal = pair
        .recorded("record_withdrawal", "Bank", "2026-03-03", "2000")
        .await;
    let deposit = pair
        .recorded("record_deposit", "Broker", "2026-03-04", "2000")
        .await;
    let other = session(&pair.bench.connections).await;

    let answer = pair
        .bench
        .tools
        .call(
            &other,
            "replace_with_transfer",
            &json!({ "transactions": [deposit, withdrawal] }),
        )
        .await
        .expect("replaced");

    assert_eq!(answer["status"], "replaced");
    assert!(
        pair.bench.connections.replacements().is_empty(),
        "nobody asked"
    );
    let (bank_after, broker_after) = (pair.account("Bank").await, pair.account("Broker").await);
    assert_eq!(pair.cash("Bank").await, "3000");
    assert_eq!(pair.cash("Broker").await, "2000");
    for (name, before, after) in [
        ("Bank", &bank, &bank_after),
        ("Broker", &broker, &broker_after),
    ] {
        assert_eq!(
            after["total_net_cash_input"], before["total_net_cash_input"],
            "{name}: no money in or out"
        );
    }
    for name in ["Bank", "Broker"] {
        let side = pair.side(name).await;
        assert_eq!(side["date"], "2026-03-04", "{name}: the deposit's day");
        assert_eq!(side["note"], Value::Null, "{name}");
        assert_eq!(
            side["recorded_by"]["by"], "agent",
            "{name}: marked with the replacing session, not the one that reads"
        );
        assert!(pair
            .transactions(name)
            .await
            .iter()
            .all(|tx| tx["id"] != json!(withdrawal) && tx["id"] != json!(deposit)));
    }
    let told = pair
        .bench
        .connections
        .sessions()
        .into_iter()
        .find(|told| told.id == other.session_id)
        .expect("the replacing session");
    assert_eq!(
        told.transactions_recorded, 2,
        "its two sides take two places"
    );
}

// AGT-095 (AGT-S11) — between two currencies the dollars account gets the deposit's amount
// exactly, at the rate the two imply, and no rate is stored.
#[tokio::test]
async fn agt_095_between_currencies_the_deposit_is_received_at_the_rate_implied() {
    let pair = Pair::new().await;
    pair.call(
        "record_rate",
        json!({ "from": "EUR", "to": "USD", "rate": "1.08", "date": "2026-05-01" }),
    )
    .await
    .expect("rated");
    let rates = pair.count("SELECT COUNT(*) FROM currency_rates").await;
    let withdrawal = pair
        .recorded("record_withdrawal", "Bank", "2026-05-10", "1000")
        .await;
    let deposit = pair
        .recorded("record_deposit", "Dollars", "2026-05-11", "1075")
        .await;

    pair.call(
        "replace_with_transfer",
        json!({ "transactions": [withdrawal, deposit] }),
    )
    .await
    .expect("replaced");

    let sent = pair.side("Bank").await;
    assert_eq!(sent["total_amount"], "1000");
    let received = pair.side("Dollars").await;
    assert_eq!(received["date"], "2026-05-11");
    assert_eq!(
        received["total_amount"], "1075",
        "the deposit's amount, exactly"
    );
    assert_eq!(received["exchange_rate"], "1.075");
    assert_eq!(pair.cash("Dollars").await, "1075");
    assert_eq!(
        pair.count("SELECT COUNT(*) FROM currency_rates").await,
        rates,
        "no rate stored"
    );
}

// AGT-094 (AGT-S12, AGT-S13, AGT-S14) — two amounts that differ, a deposit too late or before the
// withdrawal, a rate too far from the stored one and arguments of another shape are refused,
// and nothing is written.
#[tokio::test]
async fn agt_094_what_is_no_cash_transfer_is_refused() {
    let pair = Pair::new().await;
    pair.call(
        "record_rate",
        json!({ "from": "EUR", "to": "USD", "rate": "1.08", "date": "2026-05-01" }),
    )
    .await
    .expect("rated");
    let out = pair
        .recorded("record_withdrawal", "Bank", "2026-06-02", "500")
        .await;
    let fewer = pair
        .recorded("record_deposit", "Broker", "2026-06-02", "450")
        .await;
    let late = pair
        .recorded("record_deposit", "Broker", "2026-06-10", "500")
        .await;
    let before = pair
        .recorded("record_deposit", "Broker", "2026-06-01", "500")
        .await;
    let dollars = pair
        .recorded("record_deposit", "Dollars", "2026-06-03", "300")
        .await;
    let rows = pair.count("SELECT COUNT(*) FROM transactions").await;

    for (two, says) in [
        ([&out, &fewer], "amounts differ"),
        ([&out, &late], "more than 5 days after"),
        ([&out, &before], "before the withdrawal"),
        ([&out, &dollars], "more than 10 %"),
    ] {
        let refused = pair
            .call("replace_with_transfer", json!({ "transactions": two }))
            .await
            .expect_err("refused");
        assert_eq!(refused.code, "NotATransfer", "{says}");
        assert!(
            refused.message.contains(says),
            "{says}: {}",
            refused.message
        );
    }
    let refused = pair
        .call(
            "replace_with_transfer",
            json!({ "transactions": [out, late], "rate": "1" }),
        )
        .await
        .expect_err("a rate for two");
    assert_eq!(refused.code, "InvalidArguments");
    let refused = pair
        .call(
            "replace_with_transfer",
            json!({ "transactions": [out, late, fewer] }),
        )
        .await
        .expect_err("three");
    assert_eq!(refused.code, "InvalidArguments");
    assert_eq!(
        pair.count("SELECT COUNT(*) FROM transactions").await,
        rows,
        "nothing written"
    );
}

// AGT-096 (AGT-S10) — the owner is shown the two, the withdrawal first, and the cash transfer
// they become; a yes records it as the owner's.
#[tokio::test]
async fn agt_096_the_owner_replaces_a_withdrawal_and_a_deposit_typed() {
    let pair = Pair::new().await;
    let withdrawal = typed(&pair.bench, owner::withdraw("Bank", "2026-04-02", 800)).await;
    let deposit = typed(&pair.bench, owner::deposit("Broker", "2026-04-02", 800)).await;
    let asking = {
        let (bench, granted) = (Arc::clone(&pair.bench), pair.granted.clone());
        let ids = json!([deposit.id, withdrawal.id]);
        tokio::spawn(async move {
            bench
                .tools
                .call(
                    &granted,
                    "request_transfer_replacement",
                    &json!({ "transactions": ids }),
                )
                .await
        })
    };

    let request = replacement_waiting(&pair.bench.connections).await;
    let moved: Vec<_> = request
        .transactions
        .iter()
        .map(|t| {
            (
                t.transaction.id.clone(),
                t.holding_moved.clone(),
                t.cash_moved,
            )
        })
        .collect();
    assert_eq!(
        moved,
        [
            (withdrawal.id.clone(), None, -800 * M),
            (deposit.id.clone(), None, 800 * M)
        ],
        "the withdrawal first, each with its cash signed"
    );
    let ReplacedWith::CashTransfer(transfer) = &request.transfer else {
        panic!("a withdrawal and a deposit become a cash transfer");
    };
    assert_eq!(transfer.from_account, "Bank");
    assert_eq!(transfer.to_account, "Broker");
    assert_eq!(transfer.date, "2026-04-02");
    assert_eq!(transfer.amount_sent, 800 * M);
    assert_eq!(transfer.from_currency, "EUR");
    assert_eq!(transfer.amount_received, None, "one currency");
    assert_eq!(transfer.exchange_rate, None, "one currency");

    answer_replacement(
        &pair.bench.connections,
        &pair.bench.transfers,
        request.id,
        true,
    )
    .await
    .expect("replaced");
    let answered = asking.await.expect("asked").expect("replaced");
    assert_eq!(answered["status"], "replaced");
    assert_eq!(pair.cash("Bank").await, "4200");
    assert_eq!(pair.cash("Broker").await, "800");
    for name in ["Bank", "Broker"] {
        let side = pair.side(name).await;
        assert_eq!(side["recorded_by"]["by"], "owner", "{name}: the owner's");
    }
}

// AGT-094 — a deposit on the fifth day after the withdrawal is one, and between two
// currencies with no stored rate any rate the two imply is taken.
#[tokio::test]
async fn agt_094_the_fifth_day_and_no_stored_rate_are_accepted() {
    let pair = Pair::new().await;
    let withdrawal = pair
        .recorded("record_withdrawal", "Bank", "2026-07-01", "400")
        .await;
    let deposit = pair
        .recorded("record_deposit", "Dollars", "2026-07-06", "100")
        .await;

    pair.call(
        "replace_with_transfer",
        json!({ "transactions": [withdrawal, deposit] }),
    )
    .await
    .expect("replaced");

    let received = pair.side("Dollars").await;
    assert_eq!(received["date"], "2026-07-06");
    assert_eq!(
        received["exchange_rate"], "0.25",
        "no stored rate to be near"
    );
}

// AGT-097 / AGT-051 / AGT-047 — a deposit the owner typed is not this agent's to replace, and
// a cash transfer with one place left in the session is refused whole; nothing is written.
#[tokio::test]
async fn agt_097_an_unmarked_one_or_a_full_session_replaces_nothing() {
    let pair = Pair::new().await;
    let withdrawal = pair
        .recorded("record_withdrawal", "Bank", "2026-03-03", "200")
        .await;
    let typed_deposit = typed(&pair.bench, owner::deposit("Broker", "2026-03-03", 200)).await;
    let refused = pair
        .call(
            "replace_with_transfer",
            json!({ "transactions": [withdrawal, typed_deposit.id] }),
        )
        .await
        .expect_err("the owner's");
    assert_eq!(refused.code, "NotYourRecording");

    let deposit = pair
        .recorded("record_deposit", "Broker", "2026-03-03", "200")
        .await;
    // The withdrawal and the deposit took two places: one is left.
    for _ in 2..MAX_RECORDINGS - 1 {
        pair.granted.count_recording();
    }
    let refused = pair
        .call(
            "replace_with_transfer",
            json!({ "transactions": [withdrawal, deposit] }),
        )
        .await
        .expect_err("two places needed");
    assert_eq!(refused.code, "SessionLimitReached");
    assert_eq!(
        pair.count("SELECT COUNT(*) FROM transactions WHERE transfer_id IS NOT NULL")
            .await,
        0,
        "nothing written"
    );
}

// AGT-096 — a yes after one of the two was removed replaces nothing and tells the agent why.
#[tokio::test]
async fn agt_096_a_yes_after_a_removal_replaces_nothing() {
    let pair = Pair::new().await;
    let withdrawal = typed(&pair.bench, owner::withdraw("Bank", "2026-04-02", 300)).await;
    let deposit = typed(&pair.bench, owner::deposit("Broker", "2026-04-03", 300)).await;
    let asking = {
        let (bench, granted) = (Arc::clone(&pair.bench), pair.granted.clone());
        let ids = json!([withdrawal.id, deposit.id]);
        tokio::spawn(async move {
            bench
                .tools
                .call(
                    &granted,
                    "request_transfer_replacement",
                    &json!({ "transactions": ids }),
                )
                .await
        })
    };
    let request = replacement_waiting(&pair.bench.connections).await;
    sqlx::query("DELETE FROM transactions WHERE id = ?")
        .bind(&deposit.id)
        .execute(&pair.bench.pool)
        .await
        .expect("removed meanwhile");

    answer_replacement(
        &pair.bench.connections,
        &pair.bench.transfers,
        request.id,
        true,
    )
    .await
    .expect_err("nothing replaced");
    let refused = asking.await.expect("asked").expect_err("told");
    assert_eq!(refused.code, "TransactionNotFound");
    assert_eq!(
        pair.count("SELECT COUNT(*) FROM transactions WHERE transfer_id IS NOT NULL")
            .await,
        0
    );
    assert!(pair
        .transactions("Bank")
        .await
        .iter()
        .any(|tx| tx["id"] == json!(withdrawal.id)));
}
