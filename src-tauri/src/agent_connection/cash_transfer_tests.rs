//! AGT-065E to AGT-065H — an agent's cash transfer from end to end: the tools over a real
//! portfolio.

use serde_json::{json, Value};

use crate::context::account::TransactionType;

use super::end_to_end_tests::{account_in, session, workbench, Workbench};
use super::sessions::{Granted, MAX_RECORDINGS};
use super::tools::{today, Refusal};

/// A portfolio with the accounts Bank (EUR, 5,000.00 of cash), Broker (EUR, empty) and
/// Dollars (USD, empty), and a session of an agent on it.
struct Moving {
    bench: Workbench,
    granted: Granted,
    _data_dir: tempfile::TempDir,
}

impl Moving {
    async fn new() -> Self {
        let data_dir = tempfile::tempdir().expect("tempdir");
        let bench = workbench(data_dir.path()).await;
        for (name, currency) in [("Bank", "EUR"), ("Broker", "EUR"), ("Dollars", "USD")] {
            account_in(&bench, name, currency).await;
        }
        let granted = session(&bench.connections).await;
        let moving = Self {
            bench,
            granted,
            _data_dir: data_dir,
        };
        moving
            .call(
                "record_deposit",
                json!({ "account": "Bank", "amount": 5000, "date": "2026-01-05" }),
            )
            .await
            .expect("deposited");
        moving
    }

    async fn call(&self, tool: &str, arguments: Value) -> Result<Value, Refusal> {
        self.bench.tools.call(&self.granted, tool, &arguments).await
    }

    async fn refusal(&self, tool: &str, arguments: Value) -> Refusal {
        self.call(tool, arguments).await.expect_err("refused")
    }

    async fn preview(&self, tool: &str, arguments: Value) -> Result<Value, Refusal> {
        self.call(
            "preview_recording",
            json!({ "tool": tool, "arguments": arguments }),
        )
        .await
    }

    /// The account's details as `list_holdings` gives them.
    async fn account(&self, name: &str) -> Value {
        self.call("list_holdings", json!({ "account": name }))
            .await
            .expect("read")
    }

    /// The portfolio's cash and asset flows of 2026.
    async fn money_of_the_portfolio(&self) -> (Value, Value) {
        let read = self
            .call("get_performance", json!({ "year": 2026 }))
            .await
            .expect("read");
        let year = &read["yearly"][0];
        assert_eq!(year["year"], 2026);
        (year["cash_flow"].clone(), year["asset_flow"].clone())
    }

    /// The transactions of `name` that are a side of a transfer.
    async fn sides(&self, name: &str) -> Vec<Value> {
        let listed = self
            .call("list_transactions", json!({ "account": name }))
            .await
            .expect("listed");
        listed["transactions"]
            .as_array()
            .expect("transactions")
            .iter()
            .filter(|tx| {
                let kind = tx["transaction_type"].as_str();
                matches!(kind, Some("TransferOut" | "TransferIn"))
            })
            .cloned()
            .collect()
    }

    /// How many sides of a transfer the portfolio holds.
    async fn sides_recorded(&self) -> i64 {
        sqlx::query_scalar("SELECT COUNT(*) FROM transactions WHERE transfer_id IS NOT NULL")
            .fetch_one(&self.bench.pool)
            .await
            .expect("count")
    }

    /// Records 1,000.00 EUR from Bank to Dollars at the stored rate of 1.08.
    async fn sent_to_dollars(&self) -> Value {
        self.call(
            "record_rate",
            json!({ "from": "EUR", "to": "USD", "rate": "1.08", "date": "2026-02-01" }),
        )
        .await
        .expect("rated");
        self.call("record_cash_transfer", to_dollars())
            .await
            .expect("recorded")
    }
}

fn to_broker(amount: i64) -> Value {
    json!({ "from": "Bank", "to": "Broker", "amount": amount, "date": "2026-02-02", "note": "savings" })
}

fn to_dollars() -> Value {
    json!({ "from": "Bank", "to": "Dollars", "amount": 1000, "date": "2026-02-02" })
}

fn id_of(recorded: &Value, side: usize) -> String {
    recorded["transactions"][side]["id"]
        .as_str()
        .expect("an id")
        .to_string()
}

// AGT-065E / AGT-065F / AGT-065H / TRF-076 / TRF-076B (AGT-S1) — previewed, the transfer shows both
// accounts and writes nothing; recorded, both sides are the session's and no money came in.
#[tokio::test]
async fn agt_065e_a_session_moves_cash_between_two_accounts() {
    let moving = Moving::new().await;
    let portfolio = moving.money_of_the_portfolio().await;
    let (bank, broker) = (moving.account("Bank").await, moving.account("Broker").await);

    let previewed = moving
        .preview("record_cash_transfer", to_broker(1000))
        .await
        .expect("previewed");
    assert_eq!(previewed["status"], "previewed");
    assert_eq!(previewed["date"], "2026-02-02");
    assert_eq!(previewed["from"]["account"], "Bank");
    assert_eq!(previewed["from"]["before"]["cash"], "5000");
    assert_eq!(previewed["from"]["after"]["cash"], "4000");
    assert_eq!(previewed["to"]["before"]["cash"], "0");
    assert_eq!(previewed["to"]["after"]["cash"], "1000");
    for side in [0, 1] {
        for id in ["id", "transfer_id", "operation_group_id"] {
            assert_eq!(
                previewed["transactions"][side].get(id),
                Some(&Value::Null),
                "{id}: it will never exist"
            );
        }
    }
    assert!(previewed.get("asset").is_none(), "it names no asset");
    assert_eq!(moving.sides_recorded().await, 0);

    let recorded = moving
        .call("record_cash_transfer", to_broker(1000))
        .await
        .expect("recorded");
    assert_eq!(recorded["status"], "recorded");
    assert_eq!(recorded["from"], "Bank");
    assert_eq!(recorded["to"], "Broker");
    assert_eq!(recorded["to_currency"], "EUR");
    assert_eq!(
        recorded["transactions"][0]["transaction_type"],
        "TransferOut"
    );
    assert_eq!(
        recorded["transactions"][1]["transaction_type"],
        "TransferIn"
    );
    for account in ["Bank", "Broker"] {
        let sides = moving.sides(account).await;
        assert_eq!(sides.len(), 1, "{account}");
        assert_eq!(sides[0]["recorded_by"]["by"], "session", "{account}");
        assert_eq!(sides[0]["note"], "savings", "{account}");
    }
    for (name, before, brought_in) in [("Bank", &bank, "4000"), ("Broker", &broker, "1000")] {
        let after = moving.account(name).await;
        assert_eq!(
            after["total_net_cash_input"], before["total_net_cash_input"],
            "{name}"
        );
        assert_eq!(after["total_capital_brought_in"], brought_in, "{name}");
    }
    assert_eq!(
        moving.money_of_the_portfolio().await,
        portfolio,
        "the portfolio counts no money in or out"
    );
}

// AGT-065E / AGT-065G / TRF-072 (AGT-S2) — with no rate the stored one is taken; corrected from
// the receiving side, the rate changes what arrived and not what was sent.
#[tokio::test]
async fn agt_065g_a_rate_is_corrected_on_both_sides() {
    let moving = Moving::new().await;
    let recorded = moving.sent_to_dollars().await;
    assert_eq!(recorded["transactions"][1]["total_amount"], "1080");
    assert_eq!(recorded["transactions"][1]["exchange_rate"], "1.08");

    let change = json!({ "transaction": id_of(&recorded, 1), "rate": "1.075" });
    let previewed = moving
        .preview("correct_recording", change.clone())
        .await
        .expect("previewed");
    assert_eq!(previewed["to"]["before"]["cash"], "1080");
    assert_eq!(previewed["to"]["after"]["cash"], "1075");
    assert_eq!(previewed["from"]["after"]["cash"], "4000");
    for side in [0, 1] {
        for id in ["id", "transfer_id"] {
            let shown = &previewed["transactions"][side][id];
            assert!(shown.is_string(), "{id}: a correction keeps it");
            assert_eq!(shown, &recorded["transactions"][side][id], "{id}");
        }
    }
    assert_eq!(
        moving.sides("Dollars").await[0]["total_amount"],
        "1080",
        "a preview writes nothing"
    );

    let corrected = moving
        .call("correct_recording", change)
        .await
        .expect("corrected");
    assert_eq!(corrected["status"], "corrected");
    assert_eq!(id_of(&corrected, 0), id_of(&recorded, 0));
    assert_eq!(moving.sides("Dollars").await[0]["total_amount"], "1075");
    assert_eq!(moving.sides("Bank").await[0]["total_amount"], "1000");
}

// AGT-065G — what a correction does not give stays as recorded: the rate too, when the date
// moves to a day with another stored rate.
#[tokio::test]
async fn agt_065g_a_correction_keeps_what_it_does_not_give() {
    let moving = Moving::new().await;
    let recorded = moving.sent_to_dollars().await;
    moving
        .call(
            "record_rate",
            json!({ "from": "EUR", "to": "USD", "rate": "1.2", "date": "2026-03-01" }),
        )
        .await
        .expect("rated");

    moving
        .call(
            "correct_recording",
            json!({ "transaction": id_of(&recorded, 0), "date": "2026-03-02", "amount": 2000, "note": "moved" }),
        )
        .await
        .expect("corrected");

    let received = &moving.sides("Dollars").await[0];
    assert_eq!(received["date"], "2026-03-02");
    assert_eq!(received["exchange_rate"], "1.08");
    assert_eq!(received["total_amount"], "2160");
    assert_eq!(received["note"], "moved");
}

// AGT-055 — a cash transfer's correction takes its date, note, amount and rate only.
#[tokio::test]
async fn agt_055_a_cash_transfer_is_corrected_by_its_amount_and_rate_only() {
    let moving = Moving::new().await;
    let recorded = moving.sent_to_dollars().await;
    for (given, code) in [
        (json!({ "quantity": 5 }), "InvalidArguments"),
        (json!({ "fees": 1, "amount": 5 }), "InvalidArguments"),
        (json!({}), "MissingArgument"),
        (json!({ "amount": 6000 }), "InsufficientCash"),
    ] {
        let mut change = given.clone();
        change["transaction"] = json!(id_of(&recorded, 0));
        assert_eq!(
            moving
                .refusal("correct_recording", change.clone())
                .await
                .code,
            code,
            "{given}"
        );
        let previewed = moving
            .preview("correct_recording", change)
            .await
            .expect_err("refused");
        assert_eq!(previewed.code, code, "previewed: {given}");
    }
    assert_eq!(moving.sides("Dollars").await[0]["total_amount"], "1080");
}

// AGT-051 / AGT-055 — the owner's own cash transfer is not an agent's to correct, whatever the
// change gives.
#[tokio::test]
async fn agt_051_a_cash_transfer_the_owner_typed_is_not_corrected() {
    let moving = Moving::new().await;
    let recorded = moving.sent_to_dollars().await;
    sqlx::query("DELETE FROM agent_recordings")
        .execute(&moving.bench.pool)
        .await
        .expect("no agent recorded it");
    for mut change in [json!({ "amount": 5 }), json!({ "quantity": 5 }), json!({})] {
        change["transaction"] = json!(id_of(&recorded, 0));
        assert_eq!(
            moving.refusal("correct_recording", change).await.code,
            "NotYourRecording"
        );
    }
}

// AGT-065E / AGT-065H — refused as the window refuses it, the same previewed, and nothing is
// recorded: cash short (AGT-S3), no stored rate (AGT-S6), and the bounds of TRF-071.
#[tokio::test]
async fn agt_065e_a_refused_transfer_leaves_both_accounts_as_they_were() {
    let moving = Moving::new().await;
    for (arguments, code, told) in [
        (
            to_broker(6000),
            "InsufficientCash",
            "not enough cash in the account",
        ),
        (to_dollars(), "TransferRateMissing", "give one"),
        (
            json!({ "from": "Bank", "to": "Bank", "amount": 1, "date": "2026-02-02" }),
            "TransferToSameAccount",
            "another",
        ),
        (
            json!({ "from": "Bank", "to": "Broker", "amount": 1, "rate": 2, "date": "2026-02-02" }),
            "TransferRateNotOne",
            "",
        ),
        (
            json!({ "from": "Bank", "to": "Nowhere", "amount": 1 }),
            "AccountNotFound",
            "Nowhere",
        ),
        (
            json!({ "from": "Bank", "to": "Broker" }),
            "MissingArgument",
            "amount",
        ),
    ] {
        let real = moving
            .refusal("record_cash_transfer", arguments.clone())
            .await;
        assert_eq!(real.code, code, "{arguments}");
        assert!(real.message.contains(told), "{}", real.message);
        let previewed = moving
            .preview("record_cash_transfer", arguments.clone())
            .await
            .expect_err("refused");
        assert_eq!(previewed.code, code, "previewed: {arguments}");
    }
    assert_eq!(moving.sides_recorded().await, 0);
}

// AGT-065G / TRF-075 (AGT-S4) — a transfer recorded twice, the second cancelled by either side:
// both accounts are as after the first.
#[tokio::test]
async fn agt_065g_either_side_cancels_both() {
    for side in [0, 1] {
        let moving = Moving::new().await;
        moving
            .call("record_cash_transfer", to_broker(1000))
            .await
            .expect("recorded");
        let after_the_first = (moving.sides("Bank").await, moving.sides("Broker").await);
        let second = moving
            .call("record_cash_transfer", to_broker(1000))
            .await
            .expect("recorded again");
        assert_eq!(moving.sides_recorded().await, 4);

        moving
            .call(
                "cancel_recording",
                json!({ "transaction": id_of(&second, side) }),
            )
            .await
            .expect("cancelled");

        assert_eq!(
            (moving.sides("Bank").await, moving.sides("Broker").await),
            after_the_first
        );
        assert_eq!(moving.sides_recorded().await, 2);
    }
}

// AGT-065F — each side counts in what the session recorded, the transfer in its last
// recording; the owner's removal of the session's recordings counts both.
#[tokio::test]
async fn agt_065f_each_side_counts_as_a_recording() {
    let moving = Moving::new().await;
    moving
        .call("record_cash_transfer", to_broker(1000))
        .await
        .expect("recorded");

    let told = moving.bench.connections.sessions().remove(0);
    assert_eq!(told.recordings, 3, "the deposit and both sides");
    assert_eq!(told.transactions_recorded, 3);
    assert_eq!(
        told.last_recording.expect("a last recording").kind,
        TransactionType::TransferIn
    );

    let removal = moving
        .bench
        .correction
        .remove_recorded_in_session(&moving.granted.key)
        .await
        .expect("removed");
    assert_eq!((removal.removed, removal.kept), (3, 0));
    assert_eq!(moving.sides_recorded().await, 0);
}

// AGT-065E — with no date, a cash transfer is of today.
#[tokio::test]
async fn agt_065e_a_cash_transfer_is_of_today_by_default() {
    let moving = Moving::new().await;
    let recorded = moving
        .call(
            "record_cash_transfer",
            json!({ "from": "Bank", "to": "Broker", "amount": 1 }),
        )
        .await
        .expect("recorded");
    for side in [0, 1] {
        assert_eq!(recorded["transactions"][side]["date"], json!(today()));
    }
}

// AGT-065G / TRF-075 — a transfer whose cash the receiving account has spent is not cancelled.
#[tokio::test]
async fn agt_065g_a_transfer_already_spent_is_not_cancelled() {
    let moving = Moving::new().await;
    let recorded = moving
        .call("record_cash_transfer", to_broker(1000))
        .await
        .expect("recorded");
    moving
        .call(
            "record_withdrawal",
            json!({ "account": "Broker", "amount": 800, "date": "2026-02-03" }),
        )
        .await
        .expect("withdrawn");
    assert_eq!(
        moving
            .refusal(
                "cancel_recording",
                json!({ "transaction": id_of(&recorded, 0) })
            )
            .await
            .code,
        "InsufficientCash"
    );
    assert_eq!(moving.sides_recorded().await, 2);
}

// AGT-047 / AGT-065F (AGT-S5) — both sides take a place of the session's limit: a transfer
// that has one place left is refused whole.
#[tokio::test]
async fn agt_065f_a_cash_transfer_fits_within_the_limit_or_is_refused_whole() {
    let moving = Moving::new().await;
    // The deposit took the first place.
    for _ in 1..MAX_RECORDINGS - 3 {
        moving.granted.count_recording();
    }
    moving
        .call("record_cash_transfer", to_broker(1))
        .await
        .expect("two of three places");
    assert_eq!(
        moving
            .refusal("record_cash_transfer", to_broker(1))
            .await
            .code,
        "SessionLimitReached"
    );
    assert_eq!(moving.sides_recorded().await, 2);
    assert!(moving.granted.may_record_one_more());
}

// AGT-049 / AGT-065F — the two sides and their marks are one write: when the marks cannot be
// written, nothing is.
#[tokio::test]
async fn agt_065f_a_cash_transfer_that_cannot_be_marked_is_not_recorded() {
    let moving = Moving::new().await;
    sqlx::query("DROP TABLE agent_recordings")
        .execute(&moving.bench.pool)
        .await
        .expect("the marks cannot be written");
    assert_eq!(
        moving
            .refusal("record_cash_transfer", to_broker(1))
            .await
            .code,
        "NotRecorded"
    );
    assert_eq!(moving.sides_recorded().await, 0);
}

// TRF-070 — what an agent reads of a cash transfer sends the bank's fee to an Account Fee,
// naming the tool that records one, and no longer to a withdrawal; it says what to record
// when less arrives than was sent, and the Account Fee's own text names the fee of a transfer.
#[test]
fn trf_070_the_text_of_a_cash_transfer_sends_the_banks_fee_to_the_account_fee_tool() {
    let definitions = super::definitions::definitions();
    let text_of = |name: &str| {
        let tool = definitions.iter().find(|tool| tool.name == name);
        tool.expect("the tool").description
    };

    let transfer = text_of("record_cash_transfer");
    assert!(transfer.contains("record_account_fee"), "{transfer}");
    assert!(!transfer.contains("fee is a withdrawal"), "{transfer}");
    assert!(
        transfer.contains("When less arrives than was sent"),
        "{transfer}"
    );
    let fee = text_of("record_account_fee");
    assert!(fee.contains("moving its cash to another account"), "{fee}");
}
