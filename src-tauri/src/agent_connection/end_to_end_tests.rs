//! The agent connection from end to end: an agent client's messages enter the bridge, cross
//! the channel, wait for the owner in the running application and are answered from a real
//! portfolio.

use crate::context::account::entered;
use crate::context::account::AccountEntry;
use crate::context::account::CorrectionTerms;
use crate::context::account::EntryDate;
use crate::context::account::TradeOp;
use crate::shared::domain::iso_date::day;
use crate::use_cases::transaction::correction::CorrectionFields;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};

use crate::context::account::AccountService;
use crate::context::asset::{AssetClass, AssetKind, AssetServiceContract, CreateAssetDTO};
use crate::core::event_bus::{Event, EventReceiver, SideEffectEventBus};
use crate::core::Database;
use crate::shared::infrastructure::container::AppContainer;
use crate::use_cases::portfolio::account_creation::AccountCreationUseCase;
use crate::use_cases::shared::by_name::{ByName, PortfolioNames};
use crate::use_cases::transaction::cash::record_cash;
use crate::use_cases::transaction::income::record_named_dividend;
use crate::use_cases::transaction::shared::Recorded;
use crate::use_cases::transaction::trade::{record_named_trade, TradeAsked, TradeUseCase};

use super::bridge::{self, Channel, Connector, NOT_ALLOWED, NOT_OPEN};
use super::channel;
use super::gate::{AgentGate, GateError};
use super::sessions::AgentConnections;
use super::tools::{AgentTools, Refusal};

const M: i64 = 1_000_000;

/// The application running over a portfolio: the account "PEA" with 5,000 EUR of cash and
/// 10 shares of "Amundi MSCI World" (CW8) bought for 4,000 EUR.
pub(super) async fn application(data_dir: &Path) -> Arc<AgentGate> {
    application_with_accounts(data_dir).await.0
}

/// The same application, with the database for a test that breaks it.
async fn application_with_database(
    data_dir: &Path,
) -> (
    Arc<AgentGate>,
    Arc<crate::context::account::AccountService>,
    sqlx::SqlitePool,
) {
    let (gate, accounts) = application_with_accounts(data_dir).await;
    let database = Database::new(data_dir.to_path_buf())
        .await
        .expect("database");
    (gate, accounts, database.pool)
}

/// The same application, with its account service for the test to read what was recorded.
async fn application_with_accounts(
    data_dir: &Path,
) -> (Arc<AgentGate>, Arc<crate::context::account::AccountService>) {
    let database = Database::new(data_dir.to_path_buf())
        .await
        .expect("database");
    let container = AppContainer::build(database.pool, None, None, None);
    let accounts = Arc::clone(&container.account_service);
    let assets: Arc<dyn AssetServiceContract> = Arc::clone(&container.asset_service) as _;
    if accounts.get_all().await.expect("accounts").is_empty() {
        let account = AccountCreationUseCase::new(
            Arc::clone(&accounts),
            Arc::clone(&assets),
            Arc::clone(&container.transactions),
        )
        .create_with_method(
            AccountEntry {
                name: "PEA".to_string(),
                bank_name: String::new(),
                currency: "EUR".to_string(),
                management_fees_enabled: false,
                country: None,
                wrapper: None,
            },
            None,
            None,
            None,
        )
        .await
        .expect("account");
        container
            .account_service
            .record_deposit(&account.id, entered("2026-01-02"), 5_000 * M, None)
            .await
            .expect("deposit");
        container
            .asset_service
            .create_asset(CreateAssetDTO {
                kind: Some(AssetKind::Custom),
                name: "Amundi MSCI World".to_string(),
                reference: "CW8".to_string(),
                isin: None,
                class: AssetClass::ETF,
                currency: "EUR".to_string(),
                risk_level: 3,
                exchange: None,
                interest_bearing: false,
            })
            .await
            .expect("asset");
    }
    let connections = Arc::new(AgentConnections::new(|| {}));
    let gate = Arc::new(AgentGate::new(
        data_dir.to_path_buf(),
        Arc::clone(&connections),
        Arc::new(AgentTools::new(
            accounts,
            assets,
            Arc::clone(&container.currency_service),
            Arc::clone(&container.transactions),
            Arc::clone(&container.fee_schedules),
            connections,
        )),
    ));
    (gate, container.account_service)
}

/// The application as the window runs it: its services and its agent connection publish on
/// one bus, which the test listens to in the window's place.
async fn application_on_bus(data_dir: &Path) -> (Arc<AgentGate>, EventReceiver) {
    let on_bus = owner_on_bus(data_dir).await;
    (on_bus.gate, on_bus.window)
}

/// The application on its bus, with what the owner answers through and its database.
struct OnBus {
    gate: Arc<AgentGate>,
    window: EventReceiver,
    pub(super) correction: crate::use_cases::transaction::correction::CorrectionUseCase,
    pool: sqlx::SqlitePool,
}

async fn owner_on_bus(data_dir: &Path) -> OnBus {
    // Seeds the account, its cash and the asset.
    drop(application_with_accounts(data_dir).await);
    let database = Database::new(data_dir.to_path_buf())
        .await
        .expect("database");
    let bus = Arc::new(SideEffectEventBus::new());
    let window = bus.subscribe();
    let pool = database.pool.clone();
    let container = AppContainer::build(database.pool, None, None, Some(Arc::clone(&bus)));
    let connections = Arc::new(AgentConnections::new(move || {
        bus.publish(Event::AgentConnectionChanged);
    }));
    let gate = Arc::new(AgentGate::new(
        data_dir.to_path_buf(),
        Arc::clone(&connections),
        Arc::new(AgentTools::new(
            Arc::clone(&container.account_service),
            Arc::clone(&container.asset_service) as _,
            Arc::clone(&container.currency_service),
            Arc::clone(&container.transactions),
            Arc::clone(&container.fee_schedules),
            connections,
        )),
    ));
    OnBus {
        gate,
        window,
        correction: crate::use_cases::transaction::correction::CorrectionUseCase::new(
            Arc::clone(&container.account_service),
            Arc::clone(&container.asset_service) as _,
        ),
        pool,
    }
}

fn reaching(data_dir: &Path) -> Connector {
    let data_dir = data_dir.to_path_buf();
    Box::new(move || {
        let data_dir = data_dir.clone();
        Box::pin(async move { channel::reach(&data_dir).await })
    })
}

pub(super) fn call(id: u32, tool: &str, arguments: Value) -> String {
    json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call",
        "params": { "name": tool, "arguments": arguments } })
    .to_string()
}

/// What an agent client is answered when it sends `lines` to the bridge: it keeps its
/// input open until each request among them is answered, as a client does (AGT-085).
async fn answers(data_dir: &Path, lines: &[String]) -> Vec<Value> {
    let requests = lines
        .iter()
        .filter(|line| {
            serde_json::from_str::<Value>(line).is_ok_and(|message| message.get("id").is_some())
        })
        .count();
    let mut client = LiveClient::start(data_dir);
    for line in lines {
        client
            .say(serde_json::from_str(line).expect("a JSON line"))
            .await;
    }
    let mut answered = Vec::with_capacity(requests);
    for _ in 0..requests {
        answered.push(client.heard().await);
    }
    drop(client.writing);
    client.served.await.expect("served").expect("ended");
    answered
}

/// The owner answers the next connection request.
pub(super) fn owner_answers(gate: &Arc<AgentGate>, allow: bool) -> tokio::task::JoinHandle<String> {
    let gate = Arc::clone(gate);
    tokio::spawn(async move {
        for _ in 0..400 {
            if let Some(request) = gate.connections().requests().into_iter().next() {
                gate.connections().answer(request.id, allow);
                return request.client;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        panic!("no connection request arrived");
    })
}

pub(super) fn text(answer: &Value) -> &str {
    answer["result"]["content"][0]["text"]
        .as_str()
        .expect("text")
}

fn result(answer: &Value) -> Value {
    assert_eq!(answer["result"]["isError"], false, "{answer}");
    serde_json::from_str(text(answer)).expect("a JSON result")
}

// AGT-022 / AGT-011 — with the setting off no channel exists, and an agent is told the
// application is not open; switched on, the setting is kept for the next start; switched
// off, the channel is gone again.
#[tokio::test]
async fn agt_022_no_channel_exists_unless_the_owner_allows_agents() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let gate = application(data_dir.path()).await;
    let listing = [call(1, "list_accounts", json!({}))];

    assert!(!gate.is_allowed());
    gate.open_if_allowed();
    assert!(!channel::entry_path(data_dir.path()).exists());
    assert_eq!(text(&answers(data_dir.path(), &listing).await[0]), NOT_OPEN);

    assert_eq!(gate.allow(true), Ok(()));
    assert_eq!(gate.allow(true), Ok(()));
    // AGT-024 — a second application over the same folder cannot take the channel of the
    // first, and removes nothing when it closes.
    let second = application(data_dir.path()).await;
    assert_eq!(second.allow(true), Err(GateError::Failed));
    drop(second);
    assert!(channel::entry_path(data_dir.path()).exists());
    assert!(channel::reach(data_dir.path()).await.is_some());
    assert!(gate.is_allowed());
    assert!(channel::entry_path(data_dir.path()).exists());

    drop(gate);
    assert!(!channel::entry_path(data_dir.path()).exists());
    let restarted = application(data_dir.path()).await;
    assert!(restarted.is_allowed());
    restarted.open_if_allowed();
    assert!(channel::entry_path(data_dir.path()).exists());

    assert_eq!(restarted.allow(false), Ok(()));
    assert_eq!(restarted.allow(false), Ok(()));
    assert!(!restarted.is_allowed());
    assert!(!channel::entry_path(data_dir.path()).exists());
    assert_eq!(text(&answers(data_dir.path(), &listing).await[0]), NOT_OPEN);
}

// AGT-030 / AGT-040 — an agent's first call waits for the owner; once allowed, the read
// tools answer from the running application's portfolio.
#[tokio::test]
async fn agt_040_the_read_tools_answer_from_the_running_application() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let gate = application(data_dir.path()).await;
    gate.allow(true).expect("allowed");
    let owner = owner_answers(&gate, true);

    let answered = answers(
        data_dir.path(),
        &[
            json!({ "jsonrpc": "2.0", "id": 0, "method": "initialize",
                "params": { "clientInfo": { "name": "claude-code" } } })
            .to_string(),
            call(1, "list_accounts", json!({})),
            call(2, "list_assets", json!({})),
            call(3, "portfolio_summary", json!({})),
            call(4, "list_holdings", json!({ "account": "pea" })),
            call(
                5,
                "list_holdings",
                json!({ "account": "PEA", "as_of": "2026-01-01" }),
            ),
        ],
    )
    .await;

    assert_eq!(owner.await.expect("owner"), "claude-code");
    assert_eq!(
        result(&answered[1]),
        json!([{ "name": "PEA", "currency": "EUR", "country": "FR", "wrapper": null, "holder": null, "cost_basis_method": "WeightedAverage", "management_fees": false, "archived": false }])
    );
    assert_eq!(
        result(&answered[2]),
        json!([{ "name": "Amundi MSCI World", "reference": "CW8", "kind": "Custom",
            "class": "ETF", "currency": "EUR", "isin": null, "exchange": null,
            "archived": false, "interest_bearing": false }])
    );
    let summary = result(&answered[3]);
    assert_eq!(summary["summaries"][0]["name"], "PEA");
    assert_eq!(summary["summaries"][0]["total_global_value"], "5000");
    // MKT-206 — the judgement of an outdated price reaches the agent with the figures; the
    // seeded asset is custom, never outdated (MKT-205).
    assert_eq!(summary["summaries"][0]["outdated_price_count"], 0);
    assert_eq!(summary["total"]["outdated_price_count"], 0);
    let holdings = result(&answered[4]);
    assert_eq!(holdings["account_name"], "PEA");
    assert_eq!(holdings["total_global_value"], "5000");
    assert_eq!(holdings["outdated_price_count"], 0);
    // ACD-053, ACD-058, FEE-053 (#864) — the totals the window no longer shows reach the agent.
    assert_eq!(holdings["total_net_cash_input"], "5000");
    assert_eq!(holdings["total_capital_brought_in"], "5000");
    assert_eq!(holdings["total_management_fees"], "0");
    assert!(holdings["holdings"]
        .as_array()
        .expect("holdings")
        .iter()
        .all(|holding| holding["price_outdated"] == false));
    // ACD-054 — the periods the window no longer offers reach the agent.
    let periods = &holdings["holdings"][0]["period_performance"];
    assert!(periods.get("one_year").is_some(), "{periods}");
    let before_the_deposit = result(&answered[5]);
    assert_eq!(before_the_deposit["total_global_value"], "0");
}

// AGT-100 / AGT-101 / AGT-102 — a session works in the profile in use when it is allowed:
// it lists that profile's accounts only, with their holder; another profile's account is
// not found; an account it creates goes into that profile.
#[tokio::test]
async fn agt_100_a_session_works_in_the_profile_in_use_when_allowed() {
    use crate::context::profile::{ProfileService, SqliteProfileRepository};
    let data_dir = tempfile::tempdir().expect("tempdir");
    let (gate, accounts, pool) = application_with_database(data_dir.path()).await;
    let profiles = ProfileService::new(Box::new(SqliteProfileRepository::new(pool)));
    let parent = profiles.create("Parent").await.expect("profile").id;
    let mum = accounts
        .create(
            "Livret A".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .expect("account");
    accounts
        .set_holder(&mum.id, Some("Mum".to_string()))
        .await
        .expect("holder");
    accounts
        .move_to_profile(&mum.id, &parent)
        .await
        .expect("moved");
    profiles.choose(&parent).await.expect("chosen");
    gate.allow(true).expect("allowed");
    let owner = owner_answers(&gate, true);

    let answered = answers(
        data_dir.path(),
        &[
            json!({ "jsonrpc": "2.0", "id": 0, "method": "initialize",
                "params": { "clientInfo": { "name": "claude-code" } } })
            .to_string(),
            call(1, "list_accounts", json!({})),
            call(2, "list_holdings", json!({ "account": "PEA" })),
            call(
                3,
                "add_account",
                json!({ "name": "Mum's CTO", "currency": "EUR" }),
            ),
            call(4, "portfolio_summary", json!({})),
        ],
    )
    .await;

    owner.await.expect("owner");
    assert_eq!(
        result(&answered[1]),
        json!([{ "name": "Livret A", "currency": "EUR", "country": "FR", "wrapper": null, "holder": "Mum", "cost_basis_method": "WeightedAverage", "management_fees": false, "archived": false }])
    );
    // AGT-102 — the summaries give the holder too, of the session's profile only.
    let summary = result(&answered[4]);
    assert_eq!(summary["summaries"][0]["holder"], "Mum");
    assert_eq!(summary["holders"], json!(["Mum"]));
    assert_eq!(answered[2]["result"]["isError"], true, "{}", answered[2]);
    assert!(
        text(&answered[2]).contains("no account named"),
        "{}",
        answered[2]
    );
    let created = accounts
        .get_all()
        .await
        .expect("accounts")
        .into_iter()
        .find(|account| account.name == "Mum's CTO")
        .expect("created");
    assert_eq!(created.profile_id, parent);
}

// AGT-101 — by its id, a transaction of another profile's account is not found: one an AI
// agent recorded cannot be cancelled or corrected, one the owner typed cannot be asked about.
#[tokio::test]
async fn agt_101_a_transaction_of_another_profile_is_not_found() {
    use crate::context::account::JournalFilter;
    use crate::context::profile::{ProfileService, SqliteProfileRepository};
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let in_default = session(&bench.connections).await;
    let recorded = recorded_id(
        &bench
            .tools
            .call(
                &in_default,
                "record_purchase",
                &json!({ "account": "PEA", "asset": "CW8", "quantity": 2, "price": 100, "date": "2026-02-01" }),
            )
            .await
            .expect("recorded"),
    );
    let account = bench.accounts.get_all().await.expect("accounts").remove(0);
    let typed = bench
        .accounts
        .get_account_journal(&account.id, &JournalFilter::default())
        .await
        .expect("journal")
        .rows
        .iter()
        .find(|row| row.recorded_by.is_none())
        .expect("the owner's deposit")
        .transaction
        .id
        .clone();
    let parent = ProfileService::new(Box::new(SqliteProfileRepository::new(bench.pool.clone())))
        .create("Parent")
        .await
        .expect("profile")
        .id;
    let mut elsewhere = session(&bench.connections).await;
    elsewhere.profile_id = parent;

    for (tool, arguments, code) in [
        (
            "cancel_recording",
            json!({ "transaction": recorded }),
            "NotYourRecording",
        ),
        (
            "correct_recording",
            json!({ "transaction": recorded, "quantity": 1 }),
            "NotYourRecording",
        ),
        (
            "request_removal",
            json!({ "transaction": typed }),
            "TransactionNotFound",
        ),
    ] {
        let refused = bench
            .tools
            .call(&elsewhere, tool, &arguments)
            .await
            .expect_err("refused");
        assert_eq!(refused.code, code, "{tool}");
    }
    // In its own profile, the same recording is still the session's to cancel.
    bench
        .tools
        .call(
            &in_default,
            "cancel_recording",
            &json!({ "transaction": recorded }),
        )
        .await
        .expect("cancelled");
}

// AGT-044 / AGT-045 — the three recordings go through the window's rules, and each is
// marked with the agent and its session; a transaction the owner typed carries no mark.
#[tokio::test]
async fn agt_044_an_agent_records_through_the_rules_and_its_recordings_are_marked() {
    use crate::context::account::{JournalFilter, TransactionType};

    let data_dir = tempfile::tempdir().expect("tempdir");
    let (gate, accounts) = application_with_accounts(data_dir.path()).await;
    gate.allow(true).expect("allowed");
    let owner = owner_answers(&gate, true);

    let answered = answers(
        data_dir.path(),
        &[
            json!({ "jsonrpc": "2.0", "id": 0, "method": "initialize",
                "params": { "clientInfo": { "name": "claude-code" } } })
            .to_string(),
            call(1, "record_opening_balance", json!({ "account": "PEA", "asset": "CW8",
                "quantity": "10", "total_cost": 4000, "date": "2026-01-05" })),
            call(2, "record_purchase", json!({ "account": "pea", "asset": "cw8",
                "quantity": 2, "price": "100.5", "date": "2026-02-01", "note": "from a statement" })),
            call(3, "record_sale", json!({ "account": "PEA", "asset": "CW8",
                "quantity": "1", "total": "150", "date": "2026-03-01" })),
            call(4, "record_sale", json!({ "account": "PEA", "asset": "CW8",
                "quantity": "500", "price": "1", "date": "2026-03-02" })),
            call(5, "record_purchase", json!({ "account": "PEA", "asset": "NOPE",
                "quantity": "1", "price": "1" })),
            call(6, "record_purchase", json!({ "account": "PEA", "asset": "CW8",
                "quantity": "1", "price": "1", "total": "1" })),
            call(7, "record_purchase", json!({ "account": "PEA", "asset": "CW8",
                "quantity": "1,5", "price": "1" })),
            call(8, "record_opening_balance", json!({ "account": "PEA", "asset": "CW8",
                "quantity": "1" })),
        ],
    )
    .await;
    owner.await.expect("owner");

    let opened = result(&answered[1]);
    assert_eq!(opened["status"], "recorded");
    assert_eq!(opened["transaction"]["transaction_type"], "OpeningBalance");
    assert_eq!(opened["transaction"]["quantity"], "10");
    assert_eq!(opened["transaction"]["total_amount"], "4000");
    assert_eq!(opened["account"], "PEA");
    let bought = result(&answered[2]);
    assert_eq!(bought["transaction"]["unit_price"], "100.5");
    assert_eq!(bought["transaction"]["note"], "from a statement");
    let sold = result(&answered[3]);
    assert_eq!(sold["transaction"]["transaction_type"], "Sell");

    for (index, said) in [
        (5, "no asset matches \"NOPE\" by name, reference or ISIN"),
        (6, "give either price or total, not both"),
        (
            7,
            "quantity is not a decimal with a dot and at most eight decimals: \"1,5\"",
        ),
        (8, "total_cost is missing"),
    ] {
        assert_eq!(answered[index]["result"]["isError"], true, "{index}");
        assert_eq!(text(&answered[index]), said);
    }
    assert_eq!(
        answered[4]["result"]["isError"], true,
        "an oversell is refused"
    );

    let account = accounts.get_all().await.expect("accounts").remove(0);
    let journal = accounts
        .get_account_journal(&account.id, &JournalFilter::default())
        .await
        .expect("journal");
    assert_eq!(
        journal.rows.len(),
        4,
        "the deposit and the three recordings"
    );
    let mut sessions = std::collections::HashSet::new();
    for row in &journal.rows {
        match (&row.transaction.transaction_type, &row.recorded_by) {
            (TransactionType::Deposit, mark) => assert!(mark.is_none(), "typed by the owner"),
            (_, Some(mark)) => {
                assert_eq!(mark.agent, "claude-code");
                assert!(!mark.session_started_at.is_empty());
                sessions.insert(mark.session.clone());
            }
            (kind, None) => panic!("{kind} is not marked"),
        }
    }
    assert_eq!(sessions.len(), 1, "one session recorded all three");

    // AGT-045 — the mark goes with its transaction: a correction keeps it, a removal
    // removes it.
    let sale = journal
        .rows
        .iter()
        .find(|row| row.transaction.transaction_type == TransactionType::Sell)
        .expect("the sale")
        .transaction
        .id
        .clone();
    let sale = accounts
        .get_transaction_by_id(&sale)
        .await
        .expect("read")
        .expect("the sale");
    accounts
        .correct_transaction(
            &account.id,
            &sale.id,
            CorrectionTerms {
                date: EntryDate::on_the_day(sale.date),
                quantity: sale.quantity,
                unit_price: sale.unit_price,
                exchange_rate: sale.exchange_rate,
                fees: 2 * M,
                total_amount: None,
                note: Some("corrected by the owner".to_string()),
            },
        )
        .await
        .expect("corrected");
    let marked_after = |journal: &crate::context::account::AccountJournal| -> usize {
        journal
            .rows
            .iter()
            .filter(|row| row.recorded_by.is_some())
            .count()
    };
    let corrected = accounts
        .get_account_journal(&account.id, &JournalFilter::default())
        .await
        .expect("journal");
    assert_eq!(marked_after(&corrected), 3, "a correction keeps the mark");

    accounts
        .cancel_transaction(&account.id, &sale.id)
        .await
        .expect("cancelled");
    let after_removal = accounts
        .get_account_journal(&account.id, &JournalFilter::default())
        .await
        .expect("journal");
    assert_eq!(after_removal.rows.len(), 3);
    assert_eq!(marked_after(&after_removal), 2, "the mark went with it");
}

// AGT-S28 / AGT-049 / AGT-060 / AGT-063 / AGT-065 / AGT-066 — whatever an agent records, the
// transaction and its mark are one write: stopped between the two, neither is there. The
// database refuses the mark, and would refuse to take the transaction back.
#[tokio::test]
async fn agt_s28_a_recording_stopped_before_its_mark_is_not_recorded() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    ready_to_exchange(&bench, &granted).await;
    for stop in [
        "CREATE TRIGGER no_mark BEFORE INSERT ON agent_recordings
         BEGIN SELECT RAISE(ABORT, 'stopped'); END",
        "CREATE TRIGGER no_undo BEFORE DELETE ON transactions
         BEGIN SELECT RAISE(ABORT, 'stopped'); END",
    ] {
        sqlx::query(stop)
            .execute(&bench.pool)
            .await
            .expect("trigger");
    }
    sqlx::query("UPDATE accounts SET management_fees_enabled = 1")
        .execute(&bench.pool)
        .await
        .expect("the account charges fees");
    let count = || async {
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM transactions")
            .fetch_one(&bench.pool)
            .await
            .expect("count");
        count
    };
    let held = count().await;

    let date = "2019-06-01";
    for (tool, arguments) in [
        (
            "record_purchase",
            json!({ "account": "PEA", "asset": "CW8", "quantity": 1, "price": 10, "date": date }),
        ),
        (
            "record_sale",
            json!({ "account": "PEA", "asset": "CW8", "quantity": 1, "price": 10, "date": date }),
        ),
        (
            "record_deposit",
            json!({ "account": "PEA", "amount": 10, "date": date }),
        ),
        (
            "record_withdrawal",
            json!({ "account": "PEA", "amount": 10, "date": date }),
        ),
        (
            "record_account_fee",
            json!({ "account": "PEA", "amount": 10, "date": date }),
        ),
        (
            "record_dividend",
            json!({ "account": "PEA", "asset": "CW8", "amount": 10, "date": date }),
        ),
        (
            "record_split",
            json!({ "account": "PEA", "asset": "CW8", "new": 2, "old": 1, "date": date }),
        ),
        (
            "record_free_shares",
            json!({ "account": "PEA", "asset": "CW8", "quantity": 1, "date": date }),
        ),
        (
            "record_interest",
            json!({ "account": "PEA", "quantity": 1, "date": date }),
        ),
        (
            "record_opening_balance",
            json!({ "account": "PEA", "asset": "NEWCO", "quantity": 1, "total_cost": 10,
                "date": date }),
        ),
        (
            "record_management_fee",
            json!({ "account": "PEA", "asset": "CW8", "percent": 1, "date": date }),
        ),
        (
            "record_write_off",
            json!({ "account": "PEA", "asset": "CW8", "quantity": 1, "reason": "Lost",
                "date": date }),
        ),
    ] {
        let refused = bench
            .tools
            .call(&granted, tool, &arguments)
            .await
            .expect_err("not marked");
        assert_eq!(refused.code, "NotRecorded", "{tool}");
        assert_eq!(count().await, held, "{tool}");
    }
}

// AGT-S28 / AGT-045 / AGT-050 — a purchase under way as its connection goes is recorded all the
// same, as the agent's: the agent, allowed again, cancels it. The database, busy, holds the
// write until the connection is gone.
#[tokio::test]
async fn agt_s28_a_purchase_under_way_as_its_connection_goes_is_the_agents() {
    use crate::context::account::{JournalFilter, TransactionType};

    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    let mut busy = bench.pool.acquire().await.expect("connection");
    sqlx::query("BEGIN IMMEDIATE")
        .execute(&mut *busy)
        .await
        .expect("busy");

    let purchase = json!({ "account": "PEA", "asset": "CW8", "quantity": 10, "price": 10,
        "date": "2026-02-02" });
    let asked = bench.tools.call(&granted, "record_purchase", &purchase);
    let cut = tokio::time::timeout(Duration::from_millis(300), asked).await;
    assert!(cut.is_err(), "the write waits for the database");
    bench.connections.end(granted.session_id);
    sqlx::query("ROLLBACK")
        .execute(&mut *busy)
        .await
        .expect("free");
    drop(busy);

    let account = bench.accounts.get_all().await.expect("accounts").remove(0);
    let mut recorded = None;
    for _ in 0..400 {
        let journal = bench
            .accounts
            .get_account_journal(&account.id, &JournalFilter::default())
            .await
            .expect("journal");
        recorded = journal
            .rows
            .into_iter()
            .find(|row| row.transaction.transaction_type == TransactionType::Purchase);
        if recorded.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let recorded = recorded.expect("the purchase");
    let mark = recorded.recorded_by.expect("the agent's");
    assert_eq!(mark.session, granted.key);

    let again = session(&bench.connections).await;
    bench
        .tools
        .call(
            &again,
            "cancel_recording",
            &json!({ "transaction": recorded.transaction.id }),
        )
        .await
        .expect("cancelled");
}

// AGT-S30 / AGT-036 / AGT-049 — a recording the database cannot write: nothing is recorded,
// the window is told of no transaction, and the agent is told nothing was recorded.
#[tokio::test]
async fn agt_s30_a_recording_that_cannot_be_written_announces_nothing() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let OnBus {
        gate,
        mut window,
        pool,
        ..
    } = owner_on_bus(data_dir.path()).await;
    sqlx::query(
        "CREATE TRIGGER no_mark BEFORE INSERT ON agent_recordings
         BEGIN SELECT RAISE(ABORT, 'database or disk is full'); END",
    )
    .execute(&pool)
    .await
    .expect("trigger");
    gate.allow(true).expect("allowed");
    let owner = owner_answers(&gate, true);

    let answered = answers(
        data_dir.path(),
        &[call(
            1,
            "record_deposit",
            json!({ "account": "PEA", "amount": 200, "date": "2026-01-05" }),
        )],
    )
    .await;
    owner.await.expect("owner");

    let left: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM transactions")
        .fetch_one(&pool)
        .await
        .expect("count");
    assert_eq!(left, 1, "only the owner's deposit");
    let told = window.drain();
    assert!(!told.is_empty(), "the session was announced");
    assert!(!told.contains(&Event::TransactionUpdated), "{told:?}");
    assert_eq!(answered[0]["result"]["isError"], true);
    assert_eq!(
        text(&answered[0]),
        "the portfolio could not be read or written, so nothing was recorded: try again"
    );
}

// AGT-042 / AGT-043 — a refusal names only what the agent sent: an unknown account is not answered
// with the accounts that exist, and a tool that is not offered never reaches the application.
#[tokio::test]
async fn agt_042_a_refusal_names_only_what_was_sent() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let gate = application(data_dir.path()).await;
    gate.allow(true).expect("allowed");
    let owner = owner_answers(&gate, true);

    let answered = answers(
        data_dir.path(),
        &[
            call(1, "list_holdings", json!({ "account": "CTO" })),
            call(2, "list_holdings", json!({})),
            call(
                3,
                "list_holdings",
                json!({ "account": "PEA", "as_of": "tomorrow" }),
            ),
            call(4, "delete_everything", json!({})),
            call(
                5,
                "list_holdings",
                json!({ "account": "PEA", "as_of": 20260105 }),
            ),
            // AGT-048A — a date longer than any text an agent may send.
            call(
                6,
                "list_holdings",
                json!({ "account": "PEA", "as_of": "2".repeat(201) }),
            ),
        ],
    )
    .await;
    owner.await.expect("owner");

    assert_eq!(answered[0]["result"]["isError"], true);
    assert_eq!(text(&answered[0]), "no account named \"CTO\"");
    assert!(!answered[0].to_string().contains("PEA"));
    assert_eq!(text(&answered[1]), "account is missing");
    assert_eq!(
        text(&answered[2]),
        "as_of is not a past date written YYYY-MM-DD"
    );
    assert!(answered[3]["error"]["code"].is_i64());
    // A date sent as a number is refused, never read as today.
    assert_eq!(answered[4]["result"]["isError"], true);
    assert_eq!(
        text(&answered[4]),
        "as_of is not a past date written YYYY-MM-DD"
    );
    assert_eq!(
        text(&answered[5]),
        "as_of is not a past date written YYYY-MM-DD"
    );
    // AGT-034 — the bridge left with its client: its session ends.
    for _ in 0..400 {
        if gate.connections().sessions().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert!(gate.connections().sessions().is_empty());
}

// AGT-032 / AGT-035 — a refusal gives the agent nothing; switching the setting off while
// an agent waits refuses it too.
#[tokio::test]
async fn agt_032_a_refused_agent_is_given_nothing() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let gate = application(data_dir.path()).await;
    gate.allow(true).expect("allowed");

    let owner = owner_answers(&gate, false);
    let refused = answers(data_dir.path(), &[call(1, "portfolio_summary", json!({}))]).await;
    owner.await.expect("owner");
    assert_eq!(refused[0]["result"]["isError"], true);
    assert_eq!(text(&refused[0]), NOT_ALLOWED);

    let switching = Arc::clone(&gate);
    let switched_off = tokio::spawn(async move {
        for _ in 0..400 {
            if !switching.connections().requests().is_empty() {
                return switching.allow(false);
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        Err(GateError::Failed)
    });
    let cut = answers(data_dir.path(), &[call(1, "portfolio_summary", json!({}))]).await;
    assert_eq!(switched_off.await.expect("switched"), Ok(()));
    assert_eq!(cut[0]["result"]["isError"], true);
    assert!(!cut[0].to_string().contains("PEA"));
}

// ADR-023 — nothing in the agent connection opens a network socket, and the bridge reads
// neither the database nor a service.
#[test]
fn adr_023_the_agent_connection_opens_no_network_socket() {
    let mut folders = vec![Path::new(env!("CARGO_MANIFEST_DIR")).join("src/agent_connection")];
    let mut sources = Vec::new();
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).expect("a folder of the module") {
            let path = entry.expect("entry").path();
            if path.is_dir() {
                folders.push(path);
            } else {
                sources.push(path);
            }
        }
    }
    let mut scanned = 0;
    for path in sources {
        let file = path
            .file_name()
            .expect("name")
            .to_string_lossy()
            .to_string();
        // This file names what it forbids.
        if file == "end_to_end_tests.rs" {
            continue;
        }
        let source = std::fs::read_to_string(&path).expect("source");
        for network in [
            "TcpListener",
            "TcpStream",
            "UdpSocket",
            "std::net",
            "hyper",
            "reqwest",
            "axum",
            "warp",
            "tiny_http",
        ] {
            assert!(!source.contains(network), "{file} names {network}");
        }
        scanned += 1;
    }
    assert!(scanned >= 12, "every file of the module is scanned");
}

// ADR-023 — the bridge is made of files that hold no data and reach none: it uses nothing
// else of the module, and none of them names the database, a service or a file.
#[test]
fn adr_023_the_bridge_is_made_of_files_that_reach_no_data() {
    // The bridge itself: what comes before its tests.
    let bridge = include_str!("bridge.rs")
        .split("#[cfg(test)]")
        .next()
        .unwrap_or_default();
    let used: Vec<&str> = bridge
        .lines()
        .filter_map(|line| line.trim().strip_prefix("use super::"))
        .map(|rest| rest.split([':', ';']).next().unwrap_or_default())
        .collect();
    assert!(!used.is_empty());
    for module in &used {
        assert!(
            ["definitions", "mcp", "wire"].contains(module),
            "the bridge uses {module}"
        );
    }
    assert!(
        !bridge.contains("super::channel"),
        "the bridge names the channel's files"
    );
    for (file, source) in [
        ("bridge.rs", bridge),
        ("definitions.rs", include_str!("definitions.rs")),
        ("accounts.rs", include_str!("definitions/accounts.rs")),
        ("cash.rs", include_str!("definitions/cash.rs")),
        ("fractions.rs", include_str!("definitions/fractions.rs")),
        ("transfers.rs", include_str!("definitions/transfers.rs")),
        ("mcp.rs", include_str!("mcp.rs")),
        ("wire.rs", include_str!("wire.rs")),
    ] {
        for data in [
            "Database",
            "sqlx",
            "Service",
            "Repository",
            "UseCase",
            "std::fs",
            "File::",
            "crate::context",
            "crate::use_cases",
        ] {
            assert!(!source.contains(data), "{file} names {data}");
        }
    }
}

// The bridge's connector type is usable by a caller outside the module.
#[tokio::test]
async fn a_bridge_reaches_no_application_in_an_empty_folder() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let channel: Option<Box<dyn Channel>> = channel::reach(data_dir.path()).await;
    assert!(channel.is_none());
}

/// The tools over the portfolio of `data_dir`, with what the tests read and the owner uses.
pub(super) struct Workbench {
    pub(super) tools: AgentTools,
    pub(super) connections: Arc<AgentConnections>,
    pub(super) accounts: Arc<crate::context::account::AccountService>,
    pub(super) assets: Arc<crate::context::asset::AssetService>,
    pub(super) correction: crate::use_cases::transaction::correction::CorrectionUseCase,
    /// The window's Fraction recorded alone.
    pub(super) fractions: crate::use_cases::transaction::fraction::FractionUseCase,
    /// The window's split and free shares.
    pub(super) splits: crate::use_cases::transaction::split::SplitUseCase,
    /// The window's transfer, which the owner's answer to a replacement records through.
    pub(super) transfers: crate::use_cases::transaction::transfer::TransferUseCase,
    /// The portfolio's database, for a test that makes it unreadable.
    pub(super) pool: sqlx::SqlitePool,
    /// The units of work of the window's account creation (ADR-006).
    pub(super) transactions: Arc<dyn crate::shared::infrastructure::uow::TransactionManager>,
    pub(super) fee_schedules: Arc<crate::context::fee_schedule::FeeScheduleService>,
    /// The window's currency rates, which the owner types (FXR-025).
    currencies: Arc<crate::context::currency::CurrencyService>,
}

pub(super) async fn workbench(data_dir: &Path) -> Workbench {
    // Seeds the account, its cash and the asset.
    drop(application_with_accounts(data_dir).await);
    let database = Database::new(data_dir.to_path_buf())
        .await
        .expect("database");
    let pool = database.pool.clone();
    let container = AppContainer::build(database.pool, None, None, None);
    let accounts = Arc::clone(&container.account_service);
    let assets: Arc<dyn AssetServiceContract> = Arc::clone(&container.asset_service) as _;
    let connections = Arc::new(AgentConnections::new(|| {}));
    connections.admit();
    Workbench {
        tools: AgentTools::new(
            Arc::clone(&accounts),
            Arc::clone(&assets),
            Arc::clone(&container.currency_service),
            Arc::clone(&container.transactions),
            Arc::clone(&container.fee_schedules),
            Arc::clone(&connections),
        ),
        connections,
        accounts: container.account_service,
        assets: container.asset_service,
        transfers: crate::use_cases::transaction::transfer::TransferUseCase::new(
            Arc::clone(&accounts),
            Arc::clone(&assets),
            Arc::clone(&container.currency_service),
        ),
        fractions: crate::use_cases::transaction::fraction::FractionUseCase::new(
            Arc::clone(&accounts),
            Arc::clone(&assets),
        ),
        splits: crate::use_cases::transaction::split::SplitUseCase::new(
            Arc::clone(&accounts),
            Arc::clone(&assets),
        ),
        correction: crate::use_cases::transaction::correction::CorrectionUseCase::new(
            accounts, assets,
        ),
        pool,
        transactions: container.transactions,
        fee_schedules: container.fee_schedules,
        currencies: container.currency_service,
    }
}

/// A session the owner allowed.
pub(super) async fn session(connections: &Arc<AgentConnections>) -> super::sessions::Granted {
    let asking = Arc::clone(connections);
    let asked = tokio::spawn(async move { asking.ask("claude-code").await });
    let request = loop {
        if let Some(request) = connections.requests().first().cloned() {
            break request;
        }
        tokio::task::yield_now().await;
    };
    assert!(connections.answer(request.id, true));
    asked.await.expect("asked").expect("granted")
}

/// The id of the transaction a recording returned.
fn recorded_id(recorded: &Value) -> String {
    recorded["transaction"]["id"]
        .as_str()
        .expect("an id")
        .to_string()
}

// AGT-050 / AGT-052 — a session corrects and cancels what it recorded itself, through the
// rules of the window, and the window is told what the session did.
#[tokio::test]
async fn agt_050_a_session_corrects_and_cancels_what_it_recorded() {
    use crate::context::account::TransactionType;

    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    let call = |tool: &'static str, arguments: Value| {
        let (tools, granted) = (&bench.tools, &granted);
        async move { tools.call(granted, tool, &arguments).await }
    };

    call("list_accounts", json!({})).await.expect("listed");
    let purchase = call(
        "record_purchase",
        json!({ "account": "PEA", "asset": "CW8", "quantity": 2, "price": 100, "date": "2026-02-01" }),
    )
    .await
    .expect("recorded");
    let id = recorded_id(&purchase);
    let told = bench.connections.sessions().remove(0);
    assert_eq!((told.reads, told.recordings), (1, 1));
    let last = told.last_recording.expect("a last recording");
    assert_eq!(last.kind, TransactionType::Purchase);
    assert_eq!(
        (last.asset.as_str(), last.date.as_str()),
        ("CW8", "2026-02-01")
    );
    assert_eq!(told.started_at, granted.started_at);

    // A new quantity makes the total follow the unit price.
    let more = call(
        "correct_recording",
        json!({ "transaction": id, "quantity": 3 }),
    )
    .await
    .expect("corrected");
    assert_eq!(more["status"], "corrected");
    assert_eq!(more["transaction"]["quantity"], "3");
    assert_eq!(more["transaction"]["total_amount"], "300");
    // A new date alone keeps everything else.
    let moved = call(
        "correct_recording",
        json!({ "transaction": id, "date": "2026-02-03", "note": "the right day" }),
    )
    .await
    .expect("corrected");
    assert_eq!(moved["transaction"]["date"], "2026-02-03");
    assert_eq!(moved["transaction"]["quantity"], "3");
    assert_eq!(moved["transaction"]["total_amount"], "300");
    assert_eq!(moved["transaction"]["note"], "the right day");
    // AGT-052 — the last recording is told as it stands after the correction.
    let told = bench.connections.sessions().remove(0);
    let last = told.last_recording.expect("a last recording");
    assert_eq!(last.date, "2026-02-03");
    // A new total is taken as typed.
    let priced = call(
        "correct_recording",
        json!({ "transaction": id, "total": "330" }),
    )
    .await
    .expect("corrected");
    assert_eq!(priced["transaction"]["total_amount"], "330");
    assert_eq!(priced["transaction"]["unit_price"], "110");

    for (arguments, code) in [
        (json!({ "transaction": id }), "MissingArgument"),
        (
            json!({ "transaction": id, "price": 1, "total": 1 }),
            "InvalidArguments",
        ),
        (json!({ "quantity": 1 }), "MissingArgument"),
        (
            json!({ "transaction": id, "quantity": 0 }),
            "QuantityNotPositive",
        ),
    ] {
        let refused = call("correct_recording", arguments)
            .await
            .expect_err("refused");
        assert_eq!(refused.code, code);
    }

    // An opening balance takes a quantity, a total and a date only; its cost stays when its
    // quantity changes.
    let opening = recorded_id(
        &call(
            "record_opening_balance",
            json!({ "account": "PEA", "asset": "CW8", "quantity": 10, "total_cost": 1000, "date": "2026-01-05" }),
        )
        .await
        .expect("recorded"),
    );
    let refused = call(
        "correct_recording",
        json!({ "transaction": opening, "price": 5 }),
    )
    .await
    .expect_err("refused");
    assert_eq!(refused.code, "InvalidArguments");
    let fewer = call(
        "correct_recording",
        json!({ "transaction": opening, "quantity": 8 }),
    )
    .await
    .expect("corrected");
    assert_eq!(fewer["transaction"]["quantity"], "8");
    assert_eq!(fewer["transaction"]["total_amount"], "1000");
    call("cancel_recording", json!({ "transaction": opening }))
        .await
        .expect("cancelled");

    let cancelled = call("cancel_recording", json!({ "transaction": id }))
        .await
        .expect("cancelled");
    assert_eq!(cancelled["status"], "cancelled");
    assert_eq!(cancelled["transaction"], id);
    assert!(bench
        .accounts
        .get_transaction_by_id(&id)
        .await
        .expect("read")
        .is_none());
    let told = bench.connections.sessions().remove(0);
    assert_eq!(told.recordings, 0);
    assert_eq!(told.last_recording, None);
}

// AGT-060 / DIV-011 — a dividend counts what the account held on its date: one paid while
// the position was open, or after it was sold, is recorded; one dated before the purchase is
// refused.
#[tokio::test]
async fn agt_060_a_dividend_counts_what_was_held_on_its_date_or_before() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    let call = |tool: &'static str, arguments: Value| {
        let (tools, granted) = (&bench.tools, &granted);
        async move { tools.call(granted, tool, &arguments).await }
    };
    let mut ids = Vec::new();
    for (tool, arguments) in [
        (
            "record_deposit",
            json!({ "account": "PEA", "amount": 1000, "date": "2019-01-15" }),
        ),
        (
            "record_purchase",
            json!({ "account": "PEA", "asset": "CW8", "quantity": 2, "price": 100, "date": "2019-03-01" }),
        ),
        (
            "record_sale",
            json!({ "account": "PEA", "asset": "CW8", "quantity": 2, "price": 110, "date": "2019-09-01" }),
        ),
    ] {
        let recorded = call(tool, arguments).await.expect(tool);
        ids.push(
            recorded["transaction"]["id"]
                .as_str()
                .expect("id")
                .to_string(),
        );
    }

    let paid = call(
        "record_dividend",
        json!({ "account": "PEA", "asset": "CW8", "amount": 4, "date": "2019-06-01" }),
    )
    .await
    .expect("held on its date");
    assert_eq!(paid["transaction"]["transaction_type"], "Dividend");
    call(
        "record_dividend",
        json!({ "account": "PEA", "asset": "CW8", "amount": 4, "date": "2019-10-01" }),
    )
    .await
    .expect("paid after the sale");
    let refused = call(
        "record_dividend",
        json!({ "account": "PEA", "asset": "CW8", "amount": 4, "date": "2019-02-15" }),
    )
    .await
    .expect_err("before the asset was first held");
    assert_eq!(refused.code, "AssetNotHeld");

    // DIV-040 / DIV-045 (#774) — correcting the dividend to a date before the asset was
    // first held, or cancelling the purchase that first brought it in, is refused.
    let moved = call(
        "correct_recording",
        json!({ "transaction": paid["transaction"]["id"], "date": "2019-02-15" }),
    )
    .await
    .expect_err("a dividend before the first holding");
    assert_eq!(moved.code, "DividendBeforeHolding");
    let cancelled = call("cancel_recording", json!({ "transaction": ids[1] }))
        .await
        .expect_err("the purchase that first brought the asset in");
    assert_eq!(cancelled.code, "DividendBeforeHolding");
}

// AGT-060 / AGT-050 — a session records a deposit, a withdrawal and a dividend through the
// rules of the window: each is marked and counted, corrected and cancelled like any recording.
#[tokio::test]
async fn agt_060_a_session_records_cash_and_a_dividend() {
    use crate::context::account::TransactionType;

    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    let call = |tool: &'static str, arguments: Value| {
        let (tools, granted) = (&bench.tools, &granted);
        async move { tools.call(granted, tool, &arguments).await }
    };

    let deposit = call(
        "record_deposit",
        json!({ "account": "pea", "amount": "1500.5", "date": "2019-01-15", "note": "statement 2019" }),
    )
    .await
    .expect("deposited");
    assert_eq!(deposit["status"], "recorded");
    assert_eq!(deposit["transaction"]["transaction_type"], "Deposit");
    assert_eq!(deposit["transaction"]["total_amount"], "1500.5");
    assert_eq!(deposit["transaction"]["note"], "statement 2019");
    assert_eq!(deposit["account"], "PEA");
    assert_eq!(deposit["asset"], Value::Null);

    // A withdrawal above the cash the account held on that date is the window's refusal.
    let overdrawn = call(
        "record_withdrawal",
        json!({ "account": "PEA", "amount": 2000, "date": "2019-02-01" }),
    )
    .await
    .expect_err("refused");
    assert_eq!(overdrawn.code, "InsufficientCash");
    let withdrawal = call(
        "record_withdrawal",
        json!({ "account": "PEA", "amount": 500, "date": "2019-02-01" }),
    )
    .await
    .expect("withdrawn");
    assert_eq!(withdrawal["transaction"]["transaction_type"], "Withdrawal");

    // A dividend of an asset the account does not hold is refused; held, it is recorded
    // in the account's currency. The asset and the account share the euro: a rate other
    // than one is refused (DIV-022A, #734).
    let not_held = call(
        "record_dividend",
        json!({ "account": "PEA", "asset": "CW8", "amount": 10, "date": "2019-03-01" }),
    )
    .await
    .expect_err("refused");
    assert_eq!(not_held.code, "AssetNotHeld");
    call(
        "record_purchase",
        json!({ "account": "PEA", "asset": "CW8", "quantity": 2, "price": 100, "date": "2019-03-01" }),
    )
    .await
    .expect("bought");
    let inconsistent = call(
        "record_dividend",
        json!({ "account": "PEA", "asset": "cw8", "amount": "10", "rate": 0.5, "date": "2019-06-01" }),
    )
    .await
    .expect_err("one currency, a rate of 0.5");
    assert_eq!(inconsistent.code, "ExchangeRateNotOne");
    let dividend = call(
        "record_dividend",
        json!({ "account": "PEA", "asset": "cw8", "amount": "10", "date": "2019-06-01" }),
    )
    .await
    .expect("paid");
    assert_eq!(dividend["transaction"]["transaction_type"], "Dividend");
    assert_eq!(dividend["transaction"]["total_amount"], "10");
    assert_eq!(dividend["asset"], "CW8");

    // What is missing or misread is refused as for any recording (AGT-048).
    for (tool, arguments, code) in [
        (
            "record_deposit",
            json!({ "account": "PEA" }),
            "MissingArgument",
        ),
        ("record_deposit", json!({ "amount": 1 }), "MissingArgument"),
        (
            "record_deposit",
            json!({ "account": "PEA", "amount": "1,5" }),
            "InvalidFigure",
        ),
        (
            "record_deposit",
            json!({ "account": "PEA", "amount": 0 }),
            "AmountNotPositive",
        ),
        (
            "record_withdrawal",
            json!({ "account": "NOPE", "amount": 1 }),
            "AccountNotFound",
        ),
        (
            "record_dividend",
            json!({ "account": "PEA", "amount": 1 }),
            "MissingArgument",
        ),
        (
            "record_dividend",
            json!({ "account": "PEA", "asset": "NOPE", "amount": 1 }),
            "AssetNotFound",
        ),
        (
            "record_deposit",
            json!({ "account": "PEA", "amount": 1, "date": 20190101 }),
            "InvalidArguments",
        ),
    ] {
        assert_eq!(
            call(tool, arguments.clone())
                .await
                .expect_err("refused")
                .code,
            code,
            "{tool} {arguments}"
        );
    }

    // Each is marked with the session and counted; the last one is what the window names.
    for recorded in [&deposit, &withdrawal, &dividend] {
        let mark = bench
            .accounts
            .agent_recording_of(&recorded_id(recorded))
            .await
            .expect("read")
            .expect("a mark");
        assert_eq!(mark.session, granted.key);
        assert_eq!(mark.agent, "claude-code");
    }
    let told = bench.connections.sessions().remove(0);
    assert_eq!(told.recordings, 4);
    let last = told.last_recording.expect("a last recording");
    assert_eq!(last.kind, TransactionType::Dividend);
    assert_eq!(
        (last.asset.as_str(), last.date.as_str()),
        ("CW8", "2019-06-01")
    );

    // AGT-050 — corrected as the window corrects them (CSH-023, CSH-033, DIV-040): what
    // each takes, with the window's refusals.
    let more = call(
        "correct_recording",
        json!({ "transaction": recorded_id(&deposit), "amount": 1600 }),
    )
    .await
    .expect("corrected");
    assert_eq!(more["status"], "corrected");
    assert_eq!(more["transaction"]["total_amount"], "1600");
    assert_eq!(more["transaction"]["note"], "statement 2019");
    let paid_more = call(
        "correct_recording",
        json!({ "transaction": recorded_id(&dividend), "amount": 12 }),
    )
    .await
    .expect("corrected");
    assert_eq!(paid_more["transaction"]["total_amount"], "12");
    // DIV-022A (#734) — corrected, a dividend in the account's own currency keeps a rate of
    // one: another is refused, one is taken.
    let off_par = call(
        "correct_recording",
        json!({ "transaction": recorded_id(&dividend), "rate": 0.5 }),
    )
    .await
    .expect_err("one currency, a rate of 0.5");
    assert_eq!(off_par.code, "ExchangeRateNotOne");
    // AGT-073 — the preview of that correction is refused as the correction is.
    let previewed_off_par = call(
        "preview_recording",
        json!({ "tool": "correct_recording", "arguments": { "transaction": recorded_id(&dividend), "rate": 0.5 } }),
    )
    .await
    .expect_err("previewed as the correction would refuse it");
    assert_eq!(previewed_off_par.code, "ExchangeRateNotOne");
    let at_par = call(
        "correct_recording",
        json!({ "transaction": recorded_id(&dividend), "rate": 1 }),
    )
    .await
    .expect("corrected");
    assert_eq!(at_par["transaction"]["total_amount"], "12");
    for (recorded, arguments, code) in [
        (&withdrawal, json!({ "amount": 2000 }), "InsufficientCash"),
        (&withdrawal, json!({ "quantity": 1 }), "InvalidArguments"),
        (&deposit, json!({ "rate": 1 }), "InvalidArguments"),
        (&dividend, json!({ "price": 1 }), "InvalidArguments"),
    ] {
        let mut arguments = arguments;
        arguments["transaction"] = json!(recorded_id(recorded));
        let refused = call("correct_recording", arguments)
            .await
            .expect_err("refused");
        assert_eq!(refused.code, code);
    }
    assert_eq!(
        call(
            "correct_recording",
            json!({ "transaction": recorded_id(&withdrawal), "quantity": 1 }),
        )
        .await
        .expect_err("refused")
        .message,
        "this transaction takes date, note, amount and nothing else"
    );
    let cancelled = call(
        "cancel_recording",
        json!({ "transaction": recorded_id(&dividend) }),
    )
    .await
    .expect("cancelled");
    assert_eq!(cancelled["status"], "cancelled");
    let told = bench.connections.sessions().remove(0);
    assert_eq!(told.recordings, 3);
    // The purchase is the last recorded that is left; a deposit names the Cash Asset.
    call(
        "cancel_recording",
        json!({ "transaction": recorded_id(&withdrawal) }),
    )
    .await
    .expect("cancelled");
    let deposit_again = call("record_deposit", json!({ "account": "PEA", "amount": 1 }))
        .await
        .expect("deposited");
    assert_eq!(deposit_again["asset"], Value::Null);
    let last = bench
        .connections
        .sessions()
        .remove(0)
        .last_recording
        .expect("a last recording");
    assert_eq!(last.kind, TransactionType::Deposit);
    assert_eq!(last.asset, "EUR");
}

// AGT-062 — a session records a price: stored with the source Agent, replacing the price
// at that date like any price, counted against the session's limit and not among its
// transactions.
#[tokio::test]
async fn agt_062_a_session_records_a_price() {
    use crate::context::asset::AssetPriceSource;

    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    let call = |tool: &'static str, arguments: Value| {
        let (tools, granted) = (&bench.tools, &granted);
        async move { tools.call(granted, tool, &arguments).await }
    };

    let recorded = call(
        "record_price",
        json!({ "asset": "cw8", "price": "512.30", "date": "2019-12-31" }),
    )
    .await
    .expect("recorded");
    assert_eq!(recorded["status"], "recorded");
    assert_eq!(recorded["price"]["price"], "512.3");
    assert_eq!(recorded["price"]["source"], "Agent");
    assert_eq!(recorded["price"]["date"], "2019-12-31");
    assert_eq!(recorded["asset"], "CW8");
    assert_eq!(recorded["currency"], "EUR");

    // The latest write wins, as for every price: an agent's price replaces its own and one
    // the owner typed, and the row then reads Agent.
    let asset = bench
        .assets
        .get_non_cash_assets()
        .await
        .expect("assets")
        .remove(0);
    bench
        .assets
        .record_asset_price(&asset.id, day("2020-12-31"), 700.0)
        .await
        .expect("typed");
    for (date, price) in [("2019-12-31", 600), ("2020-12-31", 710)] {
        let replaced = call(
            "record_price",
            json!({ "asset": "CW8", "price": price, "date": date }),
        )
        .await
        .expect("recorded");
        assert_eq!(replaced["price"]["source"], "Agent");
    }
    let prices = bench
        .assets
        .get_asset_prices(&asset.id)
        .await
        .expect("prices");
    let stored: Vec<(jiff::civil::Date, i64, &AssetPriceSource)> = prices
        .iter()
        .map(|price| (price.date, price.price, &price.source))
        .collect();
    assert_eq!(
        stored,
        vec![
            (day("2020-12-31"), 710 * M, &AssetPriceSource::Agent),
            (day("2019-12-31"), 600 * M, &AssetPriceSource::Agent),
        ]
    );
    // The owner's next write wins in turn.
    bench
        .assets
        .record_asset_price(&asset.id, day("2020-12-31"), 705.0)
        .await
        .expect("typed again");
    let latest = bench
        .assets
        .get_asset_prices(&asset.id)
        .await
        .expect("prices")
        .remove(0);
    assert_eq!(
        (latest.price, latest.source),
        (705 * M, AssetPriceSource::Manual)
    );

    for (arguments, code) in [
        (json!({ "asset": "CW8" }), "MissingArgument"),
        (json!({ "price": 1 }), "MissingArgument"),
        (json!({ "asset": "CW8", "price": "1,5" }), "InvalidFigure"),
        (
            json!({ "asset": "CW8", "price": 0, "date": "2018-12-31" }),
            "NotPositive",
        ),
        (
            json!({ "asset": "CW8", "price": 1, "date": "2999-01-01" }),
            "DateInFuture",
        ),
        (
            json!({ "asset": "CW8", "price": 1, "date": 20181231 }),
            "InvalidArguments",
        ),
        (json!({ "asset": "NOPE", "price": 1 }), "AssetNotFound"),
    ] {
        assert_eq!(
            call("record_price", arguments.clone())
                .await
                .expect_err("refused")
                .code,
            code,
            "{arguments}"
        );
    }

    // A price is no transaction: the session's transactions are as they were.
    assert_eq!(bench.connections.sessions().remove(0).recordings, 0);
    // Its three prices took three places of the session's limit: 497 more and the next is
    // refused.
    for _ in 3..super::sessions::MAX_RECORDINGS {
        granted.count_recording();
    }
    let past_the_limit = call(
        "record_price",
        json!({ "asset": "CW8", "price": 1, "date": "2018-12-31" }),
    )
    .await
    .expect_err("refused");
    assert_eq!(past_the_limit.code, "SessionLimitReached");
    // AGT-047 — the refusal says how the owner lets the agent go on.
    assert_eq!(
        past_the_limit.message,
        "this session has recorded or added 500 transactions, prices, exchange rates, accounts and assets, its limit: the owner disconnects and allows a new session to go on"
    );
}

// AGT-051 (#675) — a session corrects and cancels what an earlier session recorded, and the
// mark stays the one of the session that recorded it.
#[tokio::test]
async fn agt_051_a_session_changes_what_another_session_recorded_and_the_mark_stays() {
    use crate::context::account::JournalFilter;

    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let first = session(&bench.connections).await;
    let second = session(&bench.connections).await;
    let of_the_first = recorded_id(
        &bench
            .tools
            .call(
                &first,
                "record_purchase",
                &json!({ "account": "PEA", "asset": "CW8", "quantity": 2, "price": 100, "date": "2026-02-01" }),
            )
            .await
            .expect("recorded"),
    );
    let account = bench.accounts.get_all().await.expect("accounts").remove(0);

    bench
        .tools
        .call(
            &second,
            "correct_recording",
            &json!({ "transaction": of_the_first, "quantity": 1 }),
        )
        .await
        .expect("corrected");
    let journal = bench
        .accounts
        .get_account_journal(&account.id, &JournalFilter::default())
        .await
        .expect("journal");
    let corrected = journal
        .rows
        .iter()
        .find(|row| row.transaction.id == of_the_first)
        .expect("still there");
    assert_eq!(corrected.transaction.quantity, "1");
    assert_eq!(
        corrected.recorded_by.as_ref().expect("marked").session,
        first.key,
        "the mark stays the first session's"
    );

    bench
        .tools
        .call(
            &second,
            "cancel_recording",
            &json!({ "transaction": of_the_first }),
        )
        .await
        .expect("cancelled");
    let after = bench
        .accounts
        .get_account_journal(&account.id, &JournalFilter::default())
        .await
        .expect("journal");
    assert_eq!(after.rows.len(), journal.rows.len() - 1);
}

// AGT-051 — a transaction the owner typed and one that does not exist are refused in one
// sentence, which says nothing of what exists and names the tools that ask the owner.
#[tokio::test]
async fn agt_051_a_session_touches_nothing_no_agent_recorded() {
    use crate::context::account::JournalFilter;

    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    let account = bench.accounts.get_all().await.expect("accounts").remove(0);
    let journal = bench
        .accounts
        .get_account_journal(&account.id, &JournalFilter::default())
        .await
        .expect("journal");
    let typed_by_the_owner = journal
        .rows
        .iter()
        .find(|row| row.recorded_by.is_none())
        .expect("the owner's deposit")
        .transaction
        .id
        .clone();

    let mut said = std::collections::HashSet::new();
    for transaction in [typed_by_the_owner.as_str(), "no-such-transaction"] {
        for (tool, arguments) in [
            ("cancel_recording", json!({ "transaction": transaction })),
            (
                "correct_recording",
                json!({ "transaction": transaction, "quantity": 1 }),
            ),
        ] {
            let refused = bench
                .tools
                .call(&granted, tool, &arguments)
                .await
                .expect_err("refused");
            assert_eq!(refused.code, "NotYourRecording", "{tool} {transaction}");
            for asking in [
                "request_removal",
                "request_change",
                "request_transfer_replacement",
            ] {
                assert!(refused.message.contains(asking), "{}", refused.message);
            }
            said.insert(refused.message);
        }
    }
    assert_eq!(said.len(), 1, "one sentence for every case");
    let after = bench
        .accounts
        .get_account_journal(&account.id, &JournalFilter::default())
        .await
        .expect("journal");
    assert_eq!(after.rows.len(), journal.rows.len(), "nothing was touched");
}

// AGT-053 — the owner removes everything a session recorded, in an order its own
// recordings allow, and nothing the owner typed; a recording a later transaction of the
// owner depends on is kept and counted.
#[tokio::test]
async fn agt_053_the_owner_removes_everything_a_session_recorded() {
    use crate::context::account::JournalFilter;

    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    let account = bench.accounts.get_all().await.expect("accounts").remove(0);
    let rows = || async {
        bench
            .accounts
            .get_account_journal(&account.id, &JournalFilter::default())
            .await
            .expect("journal")
            .rows
    };
    let typed = rows().await.len();
    for (tool, arguments) in [
        (
            "record_opening_balance",
            json!({ "account": "PEA", "asset": "CW8", "quantity": 10, "total_cost": 1000, "date": "2026-01-05" }),
        ),
        (
            "record_sale",
            json!({ "account": "PEA", "asset": "CW8", "quantity": 10, "price": 120, "date": "2026-02-01" }),
        ),
        (
            "record_purchase",
            json!({ "account": "PEA", "asset": "CW8", "quantity": 4, "price": 100, "date": "2026-03-01" }),
        ),
    ] {
        bench
            .tools
            .call(&granted, tool, &arguments)
            .await
            .expect("recorded");
    }
    let key = bench
        .connections
        .key_of(granted.session_id)
        .expect("an open session");
    assert_eq!(key, granted.key);
    // The owner sells part of what the session's last purchase brought.
    let asset_id = rows()
        .await
        .iter()
        .find(|row| row.recorded_by.is_some())
        .expect("a recording")
        .transaction
        .asset_id
        .clone();
    bench
        .accounts
        .sell_holding(
            &account.id,
            TradeOp {
                asset_id,
                date: entered("2026-04-01"),
                quantity: 2 * M,
                unit_price: 130 * M,
                exchange_rate: M,
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .expect("the owner's sale");

    let removal = bench
        .correction
        .remove_recorded_in_session(&key)
        .await
        .expect("removed");

    assert_eq!((removal.removed, removal.kept), (2, 1));
    let left = rows().await;
    assert_eq!(
        left.len(),
        typed + 2,
        "what the owner typed, and the purchase kept"
    );
    assert_eq!(
        left.iter().filter(|row| row.recorded_by.is_some()).count(),
        1,
        "the purchase the owner's sale depends on"
    );
    let left_of_it = bench
        .correction
        .recorded_in_session(&key)
        .await
        .expect("counted");
    assert_eq!(left_of_it.count, 1);
    bench.connections.recordings_are(
        granted.session_id,
        left_of_it.count,
        left_of_it.last.map(super::tools::last_recording),
    );
    let told = bench.connections.sessions().remove(0);
    assert_eq!(told.recordings, 1);
    assert_eq!(
        told.last_recording.map(|last| last.date),
        Some("2026-03-01".to_string()),
        "the last recording named is one that is left"
    );
    assert_eq!(bench.connections.key_of(granted.session_id + 100), None);
}

// FRA-050 — the journal and an agent's list give a line's operation group.
#[tokio::test]
async fn fra_050_a_line_s_operation_group_is_read() {
    use crate::context::account::JournalFilter;

    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    let call = |tool: &'static str, arguments: Value| {
        let (tools, granted) = (&bench.tools, &granted);
        async move { tools.call(granted, tool, &arguments).await }
    };
    call(
        "record_deposit",
        json!({ "account": "PEA", "amount": 2000, "date": "2019-01-15" }),
    )
    .await
    .expect("deposited");
    let bought = call(
        "record_purchase",
        json!({ "account": "PEA", "asset": "CW8", "quantity": 10, "price": 100, "date": "2019-03-01" }),
    )
    .await
    .expect("bought");
    let account = bench.accounts.get_all().await.expect("accounts").remove(0);
    let asset_id = bench
        .accounts
        .get_account_journal(&account.id, &JournalFilter::default())
        .await
        .expect("journal")
        .rows
        .into_iter()
        .find(|row| row.transaction.id == recorded_id(&bought))
        .expect("the purchase")
        .transaction
        .asset_id;
    bench
        .fractions
        .record_fraction(
            &account.id,
            crate::context::account::FractionEntry {
                asset_id,
                date: entered("2019-06-01"),
                quantity: 500_000,
                cash: 30_000_000,
                operation_group_id: Some("g".to_string()),
                operation_id: None,
                note: None,
            },
        )
        .await
        .expect("a fraction");

    let listed = call(
        "list_transactions",
        json!({ "account": "PEA", "transaction_type": "fraction" }),
    )
    .await
    .expect("listed");
    assert_eq!(listed["total"], 1);
    assert_eq!(listed["transactions"][0]["operation_group_id"], "g");
    let journal = bench
        .accounts
        .get_account_journal(&account.id, &JournalFilter::default())
        .await
        .expect("journal");
    assert!(journal
        .rows
        .iter()
        .any(|row| row.transaction.operation_group_id.as_deref() == Some("g")));
}

// AGT-065 — a session records a write-off through the window's rules (WOF): at its cost
// without cash, its reason kept, refused as the window refuses it, previewed, marked,
// counted, corrected and cancelled like any recording.
#[tokio::test]
async fn agt_065_a_session_records_a_write_off() {
    use crate::context::account::{TransactionType, WriteOffReason};

    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    let call = |tool: &'static str, arguments: Value| {
        let (tools, granted) = (&bench.tools, &granted);
        async move { tools.call(granted, tool, &arguments).await }
    };

    call(
        "record_deposit",
        json!({ "account": "PEA", "amount": 2000, "date": "2019-01-15" }),
    )
    .await
    .expect("deposited");
    // Nothing is held on the date yet.
    assert_eq!(
        call(
            "record_write_off",
            json!({ "account": "PEA", "asset": "CW8", "quantity": 1, "reason": "Dust", "date": "2019-06-01" }),
        )
        .await
        .expect_err("refused")
        .code,
        "ClosedPosition"
    );
    call(
        "record_purchase",
        json!({ "account": "PEA", "asset": "CW8", "quantity": 10, "price": 100, "date": "2019-03-01" }),
    )
    .await
    .expect("bought");

    // Previewed first: the quantity falls, the average price and the cash stay.
    let previewed = call(
        "preview_recording",
        json!({ "tool": "record_write_off", "arguments": { "account": "PEA", "asset": "CW8", "quantity": "0.5", "reason": "NetworkFee", "date": "2019-06-01" } }),
    )
    .await
    .expect("previewed");
    assert_eq!(previewed["status"], "previewed");
    assert_eq!(previewed["transaction"]["transaction_type"], "WriteOff");
    assert_eq!(previewed["after"]["holdings"][0]["quantity"], "9.5");
    assert_eq!(previewed["after"]["holdings"][0]["average_price"], "100");
    assert_eq!(previewed["after"]["cash"], previewed["before"]["cash"]);

    let written_off = call(
        "record_write_off",
        json!({ "account": "pea", "asset": "cw8", "quantity": "0.5", "reason": "NetworkFee", "date": "2019-06-01", "note": "transfer fee" }),
    )
    .await
    .expect("written off");
    assert_eq!(written_off["status"], "recorded");
    assert_eq!(written_off["transaction"]["transaction_type"], "WriteOff");
    assert_eq!(written_off["transaction"]["quantity"], "0.5");
    assert_eq!(written_off["transaction"]["total_amount"], "0");
    assert_eq!(written_off["transaction"]["write_off_reason"], "NetworkFee");
    assert_eq!(written_off["transaction"]["realized_pnl"], "-50");
    assert_eq!(written_off["transaction"]["note"], "transfer fee");
    assert_eq!(written_off["account"], "PEA");
    assert_eq!(written_off["asset"], "CW8");

    for (arguments, code) in [
        (
            json!({ "account": "PEA", "asset": "CW8", "quantity": 1 }),
            "MissingArgument",
        ),
        (
            json!({ "account": "PEA", "asset": "CW8", "quantity": 1, "reason": "Stolen" }),
            "InvalidArguments",
        ),
        (
            json!({ "account": "PEA", "asset": "CW8", "reason": "Dust" }),
            "MissingArgument",
        ),
        (
            json!({ "account": "PEA", "asset": "CW8", "quantity": 0, "reason": "Dust" }),
            "QuantityNotPositive",
        ),
        (
            json!({ "account": "PEA", "asset": "CW8", "quantity": 20, "reason": "Lost", "date": "2019-07-01" }),
            "Oversell",
        ),
        (
            json!({ "account": "PEA", "asset": "NOPE", "quantity": 1, "reason": "Dust" }),
            "AssetNotFound",
        ),
        (
            json!({ "account": "NOPE", "asset": "CW8", "quantity": 1, "reason": "Dust" }),
            "AccountNotFound",
        ),
        (
            json!({ "account": "PEA", "asset": "CW8", "quantity": 1, "reason": "Dust", "date": "2999-01-01" }),
            "DateInFuture",
        ),
    ] {
        assert_eq!(
            call("record_write_off", arguments.clone())
                .await
                .expect_err("refused")
                .code,
            code,
            "{arguments}"
        );
    }

    // Marked with the session; the last one is what the window names.
    let mark = bench
        .accounts
        .agent_recording_of(&recorded_id(&written_off))
        .await
        .expect("read")
        .expect("a mark");
    assert_eq!(mark.session, granted.key);
    let told = bench.connections.sessions().remove(0);
    assert_eq!(told.recordings, 3);
    let last = told.last_recording.expect("a last recording");
    assert_eq!(last.kind, TransactionType::WriteOff);

    // Listed by its type, with its reason (AGT-070).
    let listed = call(
        "list_transactions",
        json!({ "account": "PEA", "transaction_type": "writeoff" }),
    )
    .await
    .expect("listed");
    assert_eq!(listed["total"], 1);
    assert_eq!(listed["transactions"][0]["write_off_reason"], "NetworkFee");
    assert_eq!(previewed["transaction"]["write_off_reason"], "NetworkFee");

    // AGT-050 — corrected as the window corrects it (WOF-030): its quantity, its reason,
    // its date and its note; nothing it does not take.
    let corrected = call(
        "correct_recording",
        json!({ "transaction": recorded_id(&written_off), "quantity": 1, "reason": "Dust" }),
    )
    .await
    .expect("corrected");
    assert_eq!(corrected["status"], "corrected");
    assert_eq!(corrected["transaction"]["quantity"], "1");
    assert_eq!(corrected["transaction"]["write_off_reason"], "Dust");
    assert_eq!(corrected["transaction"]["note"], "transfer fee");
    let kept = call(
        "correct_recording",
        json!({ "transaction": recorded_id(&written_off), "date": "2019-06-15" }),
    )
    .await
    .expect("corrected");
    assert_eq!(kept["transaction"]["write_off_reason"], "Dust");
    // AGT-073 — previewed with the reason it would carry, nothing written.
    let previewed_reason = call(
        "preview_recording",
        json!({ "tool": "correct_recording", "arguments": { "transaction": recorded_id(&written_off), "reason": "Lost" } }),
    )
    .await
    .expect("previewed");
    assert_eq!(previewed_reason["transaction"]["write_off_reason"], "Lost");
    assert_eq!(previewed_reason["after"]["holdings"][0]["quantity"], "9");
    let stored = bench
        .accounts
        .get_transaction_by_id(&recorded_id(&written_off))
        .await
        .expect("read")
        .expect("stored");
    assert_eq!(stored.write_off_reason, Some(WriteOffReason::Dust));
    for (arguments, code) in [
        (json!({ "reason": "Gift" }), "InvalidArguments"),
        (json!({ "price": 1 }), "InvalidArguments"),
        (json!({ "quantity": 0 }), "QuantityNotPositive"),
    ] {
        let mut arguments = arguments;
        arguments["transaction"] = json!(recorded_id(&written_off));
        let refused = call("correct_recording", arguments)
            .await
            .expect_err("refused");
        assert_eq!(refused.code, code);
    }
    // #607 — refused as its recording is (WOF-010, WOF-012), naming what was held then.
    for (arguments, code, message) in [
        (
            json!({ "quantity": 11 }),
            "Oversell",
            "only 10 held on that date, not 11",
        ),
        (
            json!({ "date": "2019-02-01" }),
            "ClosedPosition",
            "nothing of this asset is held on that date",
        ),
    ] {
        let mut arguments = arguments;
        arguments["transaction"] = json!(recorded_id(&written_off));
        let refused = call("correct_recording", arguments)
            .await
            .expect_err("refused");
        assert_eq!(
            (refused.code.as_str(), refused.message.as_str()),
            (code, message)
        );
    }
    let sold = call(
        "record_sale",
        json!({ "account": "PEA", "asset": "CW8", "quantity": 9, "price": 110, "date": "2019-08-01" }),
    )
    .await
    .expect("sold");
    // A sale's correction too (SEL-030): nine held before it once the write-off is out.
    for (arguments, code) in [
        (json!({ "quantity": 10 }), "Oversell"),
        (json!({ "date": "2019-02-01" }), "ClosedPosition"),
    ] {
        let mut arguments = arguments;
        arguments["transaction"] = json!(recorded_id(&sold));
        assert_eq!(
            call("correct_recording", arguments)
                .await
                .expect_err("refused")
                .code,
            code
        );
    }
    assert_eq!(
        call(
            "correct_recording",
            json!({ "transaction": recorded_id(&written_off), "quantity": 2 }),
        )
        .await
        .expect_err("refused")
        .code,
        "CascadingOversell"
    );
    // A reason is a write-off's only.
    let other = bench
        .accounts
        .recorded_in_session(&granted.key)
        .await
        .expect("read")
        .into_iter()
        .find(|recording| recording.transaction_id != recorded_id(&written_off))
        .expect("another recording");
    assert_eq!(
        call(
            "correct_recording",
            json!({ "transaction": other.transaction_id, "reason": "Dust" }),
        )
        .await
        .expect_err("refused")
        .code,
        "InvalidArguments"
    );
    let cancelled = call(
        "cancel_recording",
        json!({ "transaction": recorded_id(&written_off) }),
    )
    .await
    .expect("cancelled");
    assert_eq!(cancelled["status"], "cancelled");
    assert_eq!(bench.connections.sessions().remove(0).recordings, 3);

    // An archived asset is not written off.
    let asset = bench
        .assets
        .get_non_cash_assets()
        .await
        .expect("assets")
        .into_iter()
        .find(|asset| asset.reference == "CW8")
        .expect("CW8");
    bench
        .assets
        .archive_asset(&asset.id)
        .await
        .expect("archived");
    assert_eq!(
        call(
            "record_write_off",
            json!({ "account": "PEA", "asset": "CW8", "quantity": 1, "reason": "Dust" }),
        )
        .await
        .expect_err("refused")
        .code,
        "ArchivedAsset"
    );
}

// AGT-066 / AGT-067 — a session records interest and a management fee through the window's
// rules (INT, FEE): interest on a holding or on the cash, a fee by percent or by what is left,
// refused as the window refuses them, a fee the schedule generated for the period refusing
// the agent's, each marked, counted, corrected and cancelled like any recording, not
// previewed.
#[tokio::test]
async fn agt_066_a_session_records_interest_and_a_management_fee() {
    use crate::context::account::TransactionType;
    use crate::context::fee_schedule::{generated_deduction_id, FeeFrequency};

    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    let call = |tool: &'static str, arguments: Value| {
        let (tools, granted) = (&bench.tools, &granted);
        async move { tools.call(granted, tool, &arguments).await }
    };
    let fund = bench
        .assets
        .create_asset(CreateAssetDTO {
            kind: Some(AssetKind::Custom),
            name: "Fonds euros".to_string(),
            reference: "FEUR".to_string(),
            isin: None,
            class: AssetClass::Bonds,
            currency: "EUR".to_string(),
            risk_level: 1,
            exchange: None,
            interest_bearing: true,
        })
        .await
        .expect("fund");
    call(
        "record_purchase",
        json!({ "account": "PEA", "asset": "FEUR", "quantity": 10, "price": 100, "date": "2026-02-01" }),
    )
    .await
    .expect("bought");

    // Interest on the holding, by percent and by quantity, at no cost (INT-022, INT-024).
    let by_percent = call(
        "record_interest",
        json!({ "account": "pea", "asset": "feur", "percent": "2.5", "date": "2026-03-01", "note": "2025 statement" }),
    )
    .await
    .expect("credited");
    assert_eq!(by_percent["status"], "recorded");
    assert_eq!(by_percent["transaction"]["transaction_type"], "Interest");
    assert_eq!(by_percent["transaction"]["quantity"], "0.25");
    assert_eq!(by_percent["transaction"]["total_amount"], "0");
    assert_eq!(by_percent["asset"], "FEUR");
    call(
        "record_interest",
        json!({ "account": "PEA", "asset": "FEUR", "quantity": 1, "date": "2026-03-02" }),
    )
    .await
    .expect("credited");
    // Without an asset, the account's cash, in its currency (INT-023).
    let on_cash = call(
        "record_interest",
        json!({ "account": "PEA", "quantity": "12.5", "date": "2026-03-03" }),
    )
    .await
    .expect("credited");
    assert_eq!(on_cash["transaction"]["quantity"], "12.5");
    assert_eq!(on_cash["asset"], Value::Null);
    assert_eq!(on_cash["transaction"]["asset_id"], "system-cash-eur");

    for (arguments, code) in [
        (
            json!({ "account": "PEA", "asset": "FEUR" }),
            "InterestAmountInvalid",
        ),
        (
            json!({ "account": "PEA", "asset": "FEUR", "percent": 1, "quantity": 1 }),
            "InterestAmountInvalid",
        ),
        (
            json!({ "account": "PEA", "asset": "CW8", "quantity": 1 }),
            "InterestNotEligible",
        ),
        (
            json!({ "account": "PEA", "asset": "FEUR", "percent": 101 }),
            "PercentageAboveHundred",
        ),
        (
            json!({ "account": "PEA", "asset": "FEUR", "percent": 0 }),
            "PercentageNotPositive",
        ),
        (
            json!({ "account": "PEA", "asset": "FEUR", "quantity": 0 }),
            "QuantityNotPositive",
        ),
        (
            json!({ "account": "PEA", "asset": "NOPE", "quantity": 1 }),
            "AssetNotFound",
        ),
    ] {
        assert_eq!(
            call("record_interest", arguments.clone())
                .await
                .expect_err("refused")
                .code,
            code,
            "{arguments}"
        );
    }
    // The agent reads the reason, not the code (AGT-020): it names the figures to give.
    assert_eq!(
        call(
            "record_interest",
            json!({ "account": "PEA", "asset": "FEUR" })
        )
        .await
        .expect_err("refused")
        .message,
        "give either percent or quantity"
    );

    // A management fee needs the account's fee parameter (FEE-077).
    let fee = |date: &'static str| json!({ "account": "PEA", "asset": "FEUR", "percent": 1, "date": date });
    assert_eq!(
        call("record_management_fee", fee("2026-03-20"))
            .await
            .expect_err("refused")
            .code,
        "ManagementFeesDisabled"
    );
    let account = bench
        .accounts
        .get_all()
        .await
        .expect("accounts")
        .into_iter()
        .find(|account| account.name == "PEA")
        .expect("PEA");
    bench
        .accounts
        .update(
            account.id.clone(),
            account.name.clone(),
            account.bank_name.clone(),
            account.currency.clone(),
            true,
        )
        .await
        .expect("fees enabled");

    // By percent and by what is left; the quantity falls and no cash moves (FEE-022, FEE-028).
    let charged = call("record_management_fee", fee("2026-03-20"))
        .await
        .expect("charged");
    assert_eq!(charged["status"], "recorded");
    assert_eq!(charged["transaction"]["transaction_type"], "ManagementFee");
    assert_eq!(charged["transaction"]["quantity"], "0.1125");
    call(
        "record_management_fee",
        json!({ "account": "PEA", "asset": "FEUR", "resulting_quantity": 11, "date": "2026-03-25" }),
    )
    .await
    .expect("charged");
    for (arguments, code) in [
        (
            json!({ "account": "PEA", "asset": "FEUR" }),
            "ManagementFeeAmountInvalid",
        ),
        (
            json!({ "account": "PEA", "asset": "FEUR", "percent": 1, "resulting_quantity": 1 }),
            "ManagementFeeAmountInvalid",
        ),
        (
            json!({ "account": "PEA", "asset": "FEUR", "resulting_quantity": 50, "date": "2026-03-26" }),
            "ResultingQuantityNotBelowHeld",
        ),
        (
            json!({ "account": "PEA", "asset": "CW8", "percent": 1 }),
            "AssetNotHeld",
        ),
        (
            json!({ "account": "PEA", "asset": "FEUR", "percent": 0 }),
            "PercentageNotPositive",
        ),
        // The cash is never named.
        (
            json!({ "account": "PEA", "asset": "EUR", "percent": 1 }),
            "AssetNotFound",
        ),
    ] {
        assert_eq!(
            call("record_management_fee", arguments.clone())
                .await
                .expect_err("refused")
                .code,
            code,
            "{arguments}"
        );
    }
    assert_eq!(
        call(
            "record_management_fee",
            json!({ "account": "PEA", "asset": "FEUR" })
        )
        .await
        .expect_err("refused")
        .message,
        "give either percent or resulting_quantity"
    );

    // AGT-067 — the schedule's generated fee of April refuses the agent's for April; a
    // one-off fee of March refused nothing, and once the generated fee is deleted, nothing
    // refuses April's.
    bench
        .fee_schedules
        .create(
            &account.id,
            fund.id.clone(),
            1_200_000,
            FeeFrequency::Monthly,
            day("2026-01-01"),
            None,
        )
        .await
        .expect("schedule");
    let generated = generated_deduction_id(&account.id, &fund.id, day("2026-04-30"));
    let mut deduction = bench
        .accounts
        .prepare_generated_management_fee(
            &account.id,
            fund.id.clone(),
            entered("2026-04-30"),
            1_200_000,
            12,
            generated.clone(),
        )
        .await
        .expect("judged");
    let mut unit = bench.transactions.begin().await.expect("unit");
    bench
        .accounts
        .record_deduction_in(&mut unit, &mut deduction)
        .await
        .expect("generated");
    unit.commit().await.expect("committed");
    let refusal = call("record_management_fee", fee("2026-04-10"))
        .await
        .expect_err("refused");
    assert_eq!(refusal.code, "GeneratedFeeExists");
    assert!(
        refusal.message.contains("request_change"),
        "{}",
        refusal.message
    );
    // A date that is no date is the window's refusal, not a generated fee's.
    assert_eq!(
        call(
            "record_management_fee",
            json!({ "account": "PEA", "asset": "FEUR", "percent": 1, "date": "2026-04-31" }),
        )
        .await
        .expect_err("refused")
        .code,
        "InvalidDate"
    );
    call("record_management_fee", fee("2026-03-28"))
        .await
        .expect("another one-off of March");
    bench
        .accounts
        .cancel_transaction(&account.id, &generated)
        .await
        .expect("deleted");
    call("record_management_fee", fee("2026-04-10"))
        .await
        .expect("nothing generated for April any more");

    // Marked, counted and told; corrected, not previewed; cancelled (AGT-050, AGT-072).
    let mark = bench
        .accounts
        .agent_recording_of(&recorded_id(&charged))
        .await
        .expect("read")
        .expect("a mark");
    assert_eq!(mark.session, granted.key);
    let told = bench.connections.sessions().remove(0);
    assert_eq!(told.recordings, 8);
    assert_eq!(
        told.last_recording.expect("a last recording").kind,
        TransactionType::ManagementFee
    );
    // Corrected as the window corrects them (INT-040, FEE-063): a quantity, a date, a note.
    let less = call(
        "correct_recording",
        json!({ "transaction": recorded_id(&by_percent), "quantity": "0.5" }),
    )
    .await
    .expect("corrected");
    assert_eq!(less["status"], "corrected");
    assert_eq!(less["transaction"]["quantity"], "0.5");
    assert_eq!(less["transaction"]["note"], "2025 statement");
    let fee_corrected = call(
        "correct_recording",
        json!({ "transaction": recorded_id(&charged), "quantity": "0.2", "note": "again" }),
    )
    .await
    .expect("corrected");
    assert_eq!(fee_corrected["transaction"]["quantity"], "0.2");
    assert_eq!(fee_corrected["transaction"]["note"], "again");
    // AGT-073 — their correction is previewed, nothing written.
    for (recorded, quantity) in [(&by_percent, "0.4"), (&charged, "0.3")] {
        let previewed = call(
            "preview_recording",
            json!({ "tool": "correct_recording", "arguments": { "transaction": recorded_id(recorded), "quantity": quantity } }),
        )
        .await
        .expect("previewed");
        assert_eq!(previewed["status"], "previewed");
    }
    let unchanged = bench
        .accounts
        .get_transaction_by_id(&recorded_id(&by_percent))
        .await
        .expect("read")
        .expect("stored");
    assert_eq!(unchanged.quantity, 50_000_000);
    // An argument the tool does not know is ignored (AGT-040): a percent changes nothing.
    for (recorded, arguments, code) in [
        (&by_percent, json!({ "percent": 1 }), "MissingArgument"),
        (&by_percent, json!({ "rate": 1 }), "InvalidArguments"),
        (&charged, json!({ "amount": 1 }), "InvalidArguments"),
    ] {
        let mut arguments = arguments;
        arguments["transaction"] = json!(recorded_id(recorded));
        assert_eq!(
            call("correct_recording", arguments)
                .await
                .expect_err("refused")
                .code,
            code
        );
    }
    assert_eq!(
        call(
            "preview_recording",
            json!({ "tool": "record_interest", "arguments": { "account": "PEA", "quantity": 1 } }),
        )
        .await
        .expect_err("refused")
        .code,
        "InvalidArguments"
    );
    let cancelled = call(
        "cancel_recording",
        json!({ "transaction": recorded_id(&on_cash) }),
    )
    .await
    .expect("cancelled");
    assert_eq!(cancelled["status"], "cancelled");
    let cancelled = call(
        "cancel_recording",
        json!({ "transaction": recorded_id(&charged) }),
    )
    .await
    .expect("cancelled");
    assert_eq!(cancelled["status"], "cancelled");
    assert_eq!(bench.connections.sessions().remove(0).recordings, 6);
}

// AGT-063 — a session records a split and free shares through the window's rules (SPL,
// FSD): each is marked, counted against the session's limit, told to the window,
// corrected and cancelled like any recording.
#[tokio::test]
async fn agt_063_a_session_records_a_split_and_free_shares() {
    use crate::context::account::TransactionType;

    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    let call = |tool: &'static str, arguments: Value| {
        let (tools, granted) = (&bench.tools, &granted);
        async move { tools.call(granted, tool, &arguments).await }
    };

    call(
        "record_deposit",
        json!({ "account": "PEA", "amount": 2000, "date": "2019-01-15" }),
    )
    .await
    .expect("deposited");
    // Neither applies to an asset the account does not hold.
    for (tool, arguments) in [
        (
            "record_split",
            json!({ "account": "PEA", "asset": "CW8", "new": 2, "old": 1, "date": "2019-06-01" }),
        ),
        (
            "record_free_shares",
            json!({ "account": "PEA", "asset": "CW8", "quantity": 1, "date": "2019-06-01" }),
        ),
    ] {
        assert_eq!(
            call(tool, arguments).await.expect_err("refused").code,
            "AssetNotHeld",
            "{tool}"
        );
    }
    call(
        "record_purchase",
        json!({ "account": "PEA", "asset": "CW8", "quantity": 10, "price": 100, "date": "2019-03-01" }),
    )
    .await
    .expect("bought");

    // A split of 2 for 1: the factor is stored, no money moves, and the 10 held are 20 —
    // a sale of 15 after it is no oversell.
    let split = call(
        "record_split",
        json!({ "account": "pea", "asset": "cw8", "new": 2, "old": "1", "date": "2019-06-01", "note": "statement 2019" }),
    )
    .await
    .expect("split");
    assert_eq!(split["status"], "recorded");
    assert_eq!(split["transaction"]["transaction_type"], "Split");
    assert_eq!(split["transaction"]["quantity"], "2");
    assert_eq!(split["transaction"]["total_amount"], "0");
    assert_eq!(split["transaction"]["note"], "statement 2019");
    assert_eq!(split["account"], "PEA");
    assert_eq!(split["asset"], "CW8");
    call(
        "record_sale",
        json!({ "account": "PEA", "asset": "CW8", "quantity": 15, "price": 60, "date": "2019-07-01" }),
    )
    .await
    .expect("sold what the split gave");

    // Free shares: a quantity, fractions included, and no money.
    let free_shares = call(
        "record_free_shares",
        json!({ "account": "PEA", "asset": "CW8", "quantity": "1.5", "date": "2019-08-01" }),
    )
    .await
    .expect("free shares");
    assert_eq!(free_shares["transaction"]["transaction_type"], "FreeShares");
    assert_eq!(free_shares["transaction"]["quantity"], "1.5");
    assert_eq!(free_shares["transaction"]["total_amount"], "0");
    assert_eq!(free_shares["asset"], "CW8");

    // What is missing or misread is refused as for any recording (AGT-048); the rest is
    // the window's refusal, with its code.
    for (tool, arguments, code) in [
        (
            "record_split",
            json!({ "account": "PEA", "asset": "CW8", "new": 2 }),
            "MissingArgument",
        ),
        (
            "record_split",
            json!({ "account": "PEA", "new": 2, "old": 1 }),
            "MissingArgument",
        ),
        (
            "record_split",
            json!({ "account": "PEA", "asset": "CW8", "new": "1.5", "old": 1 }),
            "InvalidFigure",
        ),
        (
            "record_split",
            json!({ "account": "PEA", "asset": "CW8", "new": 2.0, "old": 1 }),
            "InvalidFigure",
        ),
        (
            "record_split",
            json!({ "account": "PEA", "asset": "CW8", "new": true, "old": 1 }),
            "InvalidFigure",
        ),
        (
            "record_split",
            json!({ "account": "PEA", "asset": "CW8", "new": 0, "old": 1 }),
            "SplitFactorNotPositive",
        ),
        (
            "record_split",
            json!({ "account": "PEA", "asset": "CW8", "new": -2, "old": 1 }),
            "SplitFactorNotPositive",
        ),
        // A ratio whose factor rounds to nothing is no factor (SPL-062).
        (
            "record_split",
            json!({ "account": "PEA", "asset": "CW8", "new": 1, "old": 3000000 }),
            "SplitFactorNotPositive",
        ),
        (
            "record_split",
            json!({ "account": "PEA", "asset": "CW8", "new": 3, "old": 3 }),
            "SplitFactorIsOne",
        ),
        (
            "record_split",
            json!({ "account": "PEA", "asset": "NOPE", "new": 2, "old": 1 }),
            "AssetNotFound",
        ),
        (
            "record_split",
            json!({ "account": "PEA", "asset": "CW8", "new": 2, "old": 1, "date": 20190101 }),
            "InvalidArguments",
        ),
        (
            "record_free_shares",
            json!({ "account": "PEA", "asset": "CW8" }),
            "MissingArgument",
        ),
        (
            "record_free_shares",
            json!({ "account": "PEA", "asset": "CW8", "quantity": 0 }),
            "QuantityNotPositive",
        ),
        (
            "record_free_shares",
            json!({ "account": "NOPE", "asset": "CW8", "quantity": 1 }),
            "AccountNotFound",
        ),
        (
            "record_free_shares",
            json!({ "account": "PEA", "asset": "CW8", "quantity": 1, "date": "2999-01-01" }),
            "DateInFuture",
        ),
    ] {
        assert_eq!(
            call(tool, arguments.clone())
                .await
                .expect_err("refused")
                .code,
            code,
            "{tool} {arguments}"
        );
    }

    // Each is marked with the session; the last one is what the window names.
    for recorded in [&split, &free_shares] {
        let mark = bench
            .accounts
            .agent_recording_of(&recorded_id(recorded))
            .await
            .expect("read")
            .expect("a mark");
        assert_eq!(mark.session, granted.key);
        assert_eq!(mark.agent, "claude-code");
    }
    let told = bench.connections.sessions().remove(0);
    assert_eq!(told.recordings, 5);
    let last = told.last_recording.expect("a last recording");
    assert_eq!(last.kind, TransactionType::FreeShares);
    assert_eq!(
        (last.asset.as_str(), last.date.as_str()),
        ("CW8", "2019-08-01")
    );

    // AGT-050 — corrected as the window corrects them (SPL-030, FSD-040): a split by its
    // ratio, both parts; free shares by their quantity.
    let three_for_one = call(
        "correct_recording",
        json!({ "transaction": recorded_id(&split), "new": 3, "old": 1 }),
    )
    .await
    .expect("corrected");
    assert_eq!(three_for_one["status"], "corrected");
    assert_eq!(three_for_one["transaction"]["quantity"], "3");
    assert_eq!(three_for_one["transaction"]["note"], "statement 2019");
    let two = call(
        "correct_recording",
        json!({ "transaction": recorded_id(&free_shares), "quantity": 2 }),
    )
    .await
    .expect("corrected");
    assert_eq!(two["transaction"]["quantity"], "2");
    for (recorded, arguments, code) in [
        (&split, json!({ "new": 4 }), "InvalidArguments"),
        (&split, json!({ "quantity": 4 }), "InvalidArguments"),
        // Ten shares become five: the sale of fifteen is left short.
        (&split, json!({ "new": 1, "old": 2 }), "CascadingOversell"),
        (
            &split,
            json!({ "new": 0, "old": 1 }),
            "SplitFactorNotPositive",
        ),
        (&free_shares, json!({ "price": 1 }), "InvalidArguments"),
    ] {
        let mut arguments = arguments;
        arguments["transaction"] = json!(recorded_id(recorded));
        let refused = call("correct_recording", arguments)
            .await
            .expect_err("refused");
        assert_eq!(refused.code, code);
    }
    let cancelled = call(
        "cancel_recording",
        json!({ "transaction": recorded_id(&free_shares) }),
    )
    .await
    .expect("cancelled");
    assert_eq!(cancelled["status"], "cancelled");
    assert_eq!(bench.connections.sessions().remove(0).recordings, 4);
    // A split a later sale depends on is the window's refusal to delete.
    assert_eq!(
        call(
            "cancel_recording",
            json!({ "transaction": recorded_id(&split) }),
        )
        .await
        .expect_err("refused")
        .code,
        "CascadingOversell"
    );

    // The five recordings took five places of the session's limit, the split and the
    // free shares among them: with all but one of the others taken, one more is recorded
    // and the next is refused.
    for _ in 5..super::sessions::MAX_RECORDINGS - 1 {
        granted.count_recording();
    }
    call(
        "record_free_shares",
        json!({ "account": "PEA", "asset": "CW8", "quantity": 1, "date": "2019-09-01" }),
    )
    .await
    .expect("the last place");
    let past_the_limit = call(
        "record_split",
        json!({ "account": "PEA", "asset": "CW8", "new": 3, "old": 1, "date": "2019-10-01" }),
    )
    .await
    .expect_err("refused");
    assert_eq!(past_the_limit.code, "SessionLimitReached");
}

/// The code of a refusal; for one about an asset's fields, the only field it names (AST-043).
fn code_or_field(refused: &Refusal) -> &str {
    if refused.code != "AssetInvalid" {
        return &refused.code;
    }
    let (_, named) = refused.message.rsplit_once('(').expect("a field's code");
    assert_eq!(
        refused.message.matches('(').count(),
        1,
        "{}",
        refused.message
    );
    named.trim_end_matches(')')
}

// AST-S10, AGT-064 — an agent that leaves out the ISIN and gives a currency that does not
// exist learns both in one answer, and nothing is added.
#[tokio::test]
async fn ast_s10_an_agent_learns_every_field_to_correct_in_one_answer() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    let before = bench
        .tools
        .call(&granted, "list_assets", &json!({}))
        .await
        .expect("listed");

    let refused = bench
        .tools
        .call(
            &granted,
            "add_asset",
            &json!({ "name": "Ardent", "reference": "ARD", "currency": "EURO", "kind": "listed" }),
        )
        .await
        .expect_err("two fields to correct");

    let after = bench
        .tools
        .call(&granted, "list_assets", &json!({}))
        .await
        .expect("listed");
    assert_eq!(refused.code, "AssetInvalid");
    assert!(
        refused.message.contains("(InvalidCurrency)"),
        "{}",
        refused.message
    );
    assert!(
        refused.message.contains("(IsinRequired)"),
        "{}",
        refused.message
    );
    assert_eq!(after, before);
}

// AGT-S46, AST-034A — a share with neither its ISIN nor its kind is refused, the agent told what
// to give, and nothing is added; with its ISIN it is added, listed.
#[tokio::test]
async fn agt_s46_a_share_without_its_isin_is_never_added_as_a_custom_asset() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    let call = |tool: &'static str, arguments: Value| {
        let (tools, granted) = (&bench.tools, &granted);
        async move { tools.call(granted, tool, &arguments).await }
    };
    let before = call("list_assets", json!({})).await.expect("listed");
    let mut ardent =
        json!({ "name": "Ardent", "reference": "ARD", "currency": "EUR", "class": "stocks" });

    let refused = call("add_asset", ardent.clone())
        .await
        .expect_err("neither an ISIN nor a kind");

    assert_eq!(refused.code, "AssetInvalid");
    for told in ["(IsinRequired)", "give it", "kind Custom"] {
        assert!(refused.message.contains(told), "{}", refused.message);
    }
    assert_eq!(
        call("list_assets", json!({})).await.expect("listed"),
        before
    );

    ardent["isin"] = json!("FR0000120073");
    let added = call("add_asset", ardent).await.expect("with its ISIN");
    assert_eq!(added["asset"]["kind"], "Listed");
}

/// The kind of the asset a session adds with `arguments`.
async fn kind_added(arguments: Value) -> Value {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    let added = bench.tools.call(&granted, "add_asset", &arguments).await;
    added.expect("added")["asset"]["kind"].clone()
}

// AGT-S47, AST-034A — an asset stated custom needs no ISIN.
#[tokio::test]
async fn agt_s47_an_asset_stated_custom_needs_no_isin() {
    let bakery = json!({ "name": "Bakery", "reference": "BAKERY", "currency": "EUR", "kind": "custom", "class": "stocks" });
    assert_eq!(kind_added(bakery).await, "Custom");
}

// AGT-S48, AST-034A — a crypto asset is known by its class alone.
#[tokio::test]
async fn agt_s48_a_crypto_asset_is_known_by_its_class() {
    let bitcoin = json!({ "name": "Bitcoin", "reference": "BTC", "currency": "EUR", "class": "digitalasset" });
    assert_eq!(kind_added(bitcoin).await, "Crypto");
}

// AGT-064 — a session adds the assets a statement names, of each kind, through the rules
// of the window's form: the same asset is refused twice, each added asset takes a place
// of the session's limit, and the window is told how many and the last.
#[tokio::test]
async fn agt_064_a_session_adds_an_asset_of_each_kind() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    let call = |tool: &'static str, arguments: Value| {
        let (tools, granted) = (&bench.tools, &granted);
        async move { tools.call(granted, tool, &arguments).await }
    };

    let listed = call(
        "add_asset",
        json!({ "name": "Air Liquide", "reference": "ai", "currency": "EUR", "kind": "listed", "isin": "FR0000120073" }),
    )
    .await
    .expect("a listed asset");
    assert_eq!(listed["status"], "added");
    assert_eq!(listed["asset"]["name"], "Air Liquide");
    assert_eq!(listed["asset"]["reference"], "AI");
    assert_eq!(listed["asset"]["kind"], "Listed");
    assert_eq!(listed["asset"]["class"], "Stocks");
    assert_eq!(listed["asset"]["isin"], "FR0000120073");
    assert_eq!(listed["reference_shared"], false);
    let crypto = call(
        "add_asset",
        json!({ "name": "Bitcoin", "reference": "BTC", "currency": "EUR", "kind": "Crypto" }),
    )
    .await
    .expect("a crypto asset");
    assert_eq!(crypto["asset"]["class"], "DigitalAsset");
    let custom = call(
        "add_asset",
        json!({ "name": "Flat in Lyon", "reference": "LYON", "currency": "EUR", "kind": "custom", "class": "realestate" }),
    )
    .await
    .expect("a custom asset");
    assert_eq!(custom["asset"]["kind"], "Custom");

    // The window's refusals, with their codes; what is missing or misread as for any tool.
    for (arguments, code) in [
        (
            json!({ "name": "Air Liquide again", "reference": "AIR", "currency": "EUR", "kind": "listed", "isin": "FR0000120073" }),
            "AssetAlreadyExists",
        ),
        (
            json!({ "name": "LVMH", "reference": "MC", "currency": "EUR", "kind": "listed" }),
            "IsinRequired",
        ),
        (
            json!({ "name": "Ether", "reference": "ETH", "currency": "EUR", "kind": "crypto", "isin": "FR0000121014" }),
            "IsinNotAllowed",
        ),
        (
            json!({ "name": "LVMH", "reference": "MC", "currency": "EURO", "kind": "custom" }),
            "InvalidCurrency",
        ),
        (
            json!({ "reference": "MC", "currency": "EUR", "kind": "custom" }),
            "MissingArgument",
        ),
        (
            json!({ "name": "LVMH", "reference": "MC", "currency": "EUR" }),
            "MissingArgument",
        ),
        (
            json!({ "name": "Euros", "reference": "EUR", "currency": "EUR", "kind": "cash" }),
            "InvalidArguments",
        ),
        (
            json!({ "name": "LVMH", "reference": "MC", "currency": "EUR", "class": "shares" }),
            "InvalidArguments",
        ),
        (
            json!({ "name": "LVMH", "reference": "MC", "currency": "EUR", "kind": "custom", "isin": 12 }),
            "InvalidArguments",
        ),
        // Text the portfolio keeps and the window shows: bounded, and nothing in it that
        // hides or reorders what is read.
        (
            json!({ "name": "L".repeat(101), "reference": "MC", "currency": "EUR", "kind": "custom" }),
            "InvalidArguments",
        ),
        (
            json!({ "name": "LVMH", "reference": "M".repeat(31), "currency": "EUR", "kind": "custom" }),
            "InvalidArguments",
        ),
        (
            json!({ "name": "LVMH\u{202E}HMVL", "reference": "MC", "currency": "EUR", "kind": "custom" }),
            "InvalidArguments",
        ),
        (
            json!({ "name": "LVMH", "reference": "MC\nlast: X", "currency": "EUR", "kind": "custom" }),
            "InvalidArguments",
        ),
    ] {
        let refused = call("add_asset", arguments.clone())
            .await
            .expect_err("refused");
        assert_eq!(code_or_field(&refused), code, "{arguments}");
    }

    // The portfolio has them, the window is told how many and the last, and an asset is
    // no transaction.
    let assets = call("list_assets", json!({})).await.expect("listed");
    let references: Vec<&str> = assets
        .as_array()
        .expect("assets")
        .iter()
        .map(|asset| asset["reference"].as_str().expect("a reference"))
        .collect();
    for reference in ["AI", "BTC", "LYON"] {
        assert!(
            references.contains(&reference),
            "{reference} in {references:?}"
        );
    }
    let told = bench.connections.sessions().remove(0);
    assert_eq!(told.assets_added, 3);
    let last = told.last_asset.expect("a last asset");
    assert_eq!(
        (last.name.as_str(), last.reference.as_str()),
        ("Flat in Lyon", "LYON")
    );
    assert_eq!(told.recordings, 0);

    // Its three assets took three places of the session's limit.
    for _ in 3..super::sessions::MAX_RECORDINGS {
        granted.count_recording();
    }
    let past_the_limit = call(
        "add_asset",
        json!({ "name": "Gold", "reference": "GOLD", "currency": "EUR", "kind": "custom" }),
    )
    .await
    .expect_err("refused");
    assert_eq!(past_the_limit.code, "SessionLimitReached");
}

// AGT-064 / AGT-066 / AGT-068 (#874) — an agent adds an insurance account with its
// management fees on and a euro fund that bears interest, then records on them at once; the
// two refusals they avoid say how to fix them, and a flag that is not true or false is refused.
#[tokio::test]
async fn agt_068_an_account_and_an_asset_carry_their_fees_and_their_interest_from_the_start() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    let call = |tool: &'static str, arguments: Value| {
        let (tools, granted) = (&bench.tools, &granted);
        async move { tools.call(granted, tool, &arguments).await }
    };

    call(
        "add_account",
        json!({ "name": "Assurance vie", "currency": "EUR", "management_fees": true }),
    )
    .await
    .expect("an account with its fees on");
    let added = call(
        "add_asset",
        json!({ "name": "Fonds euros", "reference": "FEURO", "currency": "EUR", "kind": "Custom", "class": "Bonds", "interest_bearing": true }),
    )
    .await
    .expect("an asset that bears interest");
    // #944 — the answer gives the asset as list_assets does, its interest flag included.
    assert_eq!(added["asset"]["interest_bearing"], true);
    call(
        "add_asset",
        json!({ "name": "Actions", "reference": "UC1", "currency": "EUR", "kind": "Custom", "class": "Stocks" }),
    )
    .await
    .expect("an asset that bears none");
    // #944 — the reads give both settings back, under the names the recordings take.
    let accounts = call("list_accounts", json!({}))
        .await
        .expect("the accounts");
    assert_eq!(accounts[0]["name"], "Assurance vie");
    assert_eq!(accounts[0]["management_fees"], true);
    let assets = call("list_assets", json!({})).await.expect("the assets");
    let bears = |reference: &str| {
        assets
            .as_array()
            .expect("rows")
            .iter()
            .find(|row| row["reference"] == reference)
            .expect("listed")["interest_bearing"]
            .clone()
    };
    assert_eq!(bears("FEURO"), true);
    assert_eq!(bears("UC1"), false);
    call(
        "record_deposit",
        json!({ "account": "Assurance vie", "amount": 5000, "date": "2026-01-15" }),
    )
    .await
    .expect("cash");
    for reference in ["FEURO", "UC1"] {
        call(
            "record_purchase",
            json!({ "account": "Assurance vie", "asset": reference, "quantity": 10, "price": 100, "date": "2026-02-01" }),
        )
        .await
        .expect("bought");
    }

    call(
        "record_management_fee",
        json!({ "account": "Assurance vie", "asset": "UC1", "percent": 1, "date": "2026-03-01" }),
    )
    .await
    .expect("a fee on an account created with its fees on");
    call(
        "record_interest",
        json!({ "account": "Assurance vie", "asset": "FEURO", "percent": 2, "date": "2026-03-01" }),
    )
    .await
    .expect("interest on an asset added as interest-bearing");

    let not_eligible = call(
        "record_interest",
        json!({ "account": "Assurance vie", "asset": "UC1", "percent": 2, "date": "2026-03-01" }),
    )
    .await
    .expect_err("an asset that bears no interest");
    assert_eq!(not_eligible.code, "InterestNotEligible");
    assert!(
        not_eligible.message.contains("editing the asset"),
        "says how to fix it: {}",
        not_eligible.message
    );
    call(
        "add_account",
        json!({ "name": "Compte-titres", "currency": "EUR" }),
    )
    .await
    .expect("an account with its fees off");
    call(
        "record_deposit",
        json!({ "account": "Compte-titres", "amount": 5000, "date": "2026-01-15" }),
    )
    .await
    .expect("cash");
    call(
        "record_purchase",
        json!({ "account": "Compte-titres", "asset": "UC1", "quantity": 10, "price": 100, "date": "2026-02-01" }),
    )
    .await
    .expect("bought");
    let disabled = call(
        "record_management_fee",
        json!({ "account": "Compte-titres", "asset": "UC1", "percent": 1, "date": "2026-03-01" }),
    )
    .await
    .expect_err("an account whose fees are off");
    assert_eq!(disabled.code, "ManagementFeesDisabled");
    assert!(
        disabled.message.contains("editing the account"),
        "says how to fix it: {}",
        disabled.message
    );

    for (tool, arguments) in [
        (
            "add_account",
            json!({ "name": "X", "currency": "EUR", "management_fees": "yes" }),
        ),
        (
            "add_asset",
            json!({ "name": "Y", "reference": "Y1", "currency": "EUR", "kind": "Custom", "interest_bearing": 1 }),
        ),
    ] {
        assert_eq!(
            call(tool, arguments)
                .await
                .expect_err("not true or false")
                .code,
            "InvalidArguments"
        );
    }

    // AGT-064A — the core refuses a crypto asset that bears interest, its kind given or decided
    // by its class.
    for crypto in [
        json!({ "name": "Z", "reference": "Z1", "currency": "EUR", "kind": "Crypto", "interest_bearing": true }),
        json!({ "name": "W", "reference": "W1", "currency": "EUR", "class": "DigitalAsset", "interest_bearing": true }),
    ] {
        let refused = call("add_asset", crypto)
            .await
            .expect_err("a crypto asset bears no interest");
        assert_eq!(code_or_field(&refused), "InterestNotAllowed");
    }
}

// AGT-068 — a session creates the account a statement names, through the rules of the
// window: usable at once by its name, with its cash line; the same name is refused twice,
// each created account takes a place of the session's limit, and the window is told how
// many and the last.
#[tokio::test]
async fn agt_068_a_session_creates_an_account() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    let call = |tool: &'static str, arguments: Value| {
        let (tools, granted) = (&bench.tools, &granted);
        async move { tools.call(granted, tool, &arguments).await }
    };

    let created = call(
        "add_account",
        json!({ "name": "  Hardware wallet ", "currency": "EUR", "bank": "Ledger", "country": "DE", "wrapper": "brokerage" }),
    )
    .await
    .expect("an account");
    assert_eq!(created["status"], "created");
    assert_eq!(
        created["account"],
        json!({ "name": "Hardware wallet", "currency": "EUR", "country": "DE", "wrapper": "brokerage", "holder": null, "cost_basis_method": "Fifo", "management_fees": false, "archived": false })
    );
    let plain = call(
        "add_account",
        json!({ "name": "Livret", "currency": "USD" }),
    )
    .await
    .expect("an account with only a name and a currency");
    assert_eq!(plain["account"]["wrapper"], Value::Null);

    // Usable at once by its name, with its cash line, its fees off and its bank kept.
    let holdings = call("list_holdings", json!({ "account": "hardware WALLET" }))
        .await
        .expect("its holdings");
    assert_eq!(holdings["account_name"], "Hardware wallet");
    let account = bench
        .accounts
        .get_all()
        .await
        .expect("accounts")
        .into_iter()
        .find(|account| account.name == "Hardware wallet")
        .expect("created");
    assert_eq!(account.bank_name, "Ledger");
    assert!(!account.management_fees_enabled);
    assert!(bench
        .accounts
        .get_holdings_for_account(&account.id)
        .await
        .expect("holdings")
        .iter()
        .any(|holding| holding.asset_id.starts_with("system-cash")));

    // The window's refusals, with their codes; what is missing or misread as for any tool.
    for (arguments, code) in [
        (
            json!({ "name": "pea", "currency": "EUR" }),
            "NameAlreadyExists",
        ),
        (
            json!({ "name": "Other", "currency": "EURO" }),
            "InvalidCurrency",
        ),
        (
            json!({ "name": "Other", "currency": "EUR", "country": "fr" }),
            "InvalidCountry",
        ),
        (
            json!({ "name": "Other", "currency": "EUR", "country": " DE" }),
            "InvalidCountry",
        ),
        (
            json!({ "name": "Other", "currency": "EUR", "wrapper": "fr_nowhere" }),
            "WrapperNotAvailable",
        ),
        (json!({ "currency": "EUR" }), "MissingArgument"),
        (
            json!({ "name": "   ", "currency": "EUR" }),
            "MissingArgument",
        ),
        (json!({ "name": "Other" }), "MissingArgument"),
        (
            json!({ "name": "Other", "currency": "EUR", "bank": 12 }),
            "InvalidArguments",
        ),
        (
            json!({ "name": "Other", "currency": "EUR", "wrapper": true }),
            "InvalidArguments",
        ),
        // Text the portfolio keeps and the window shows: bounded, and nothing in it that
        // hides or reorders what is read.
        (
            json!({ "name": "O".repeat(101), "currency": "EUR" }),
            "InvalidArguments",
        ),
        (
            json!({ "name": "Other", "currency": "EUR", "bank": "B".repeat(101) }),
            "InvalidArguments",
        ),
        (
            json!({ "name": "PEA\u{202E}AEP", "currency": "EUR" }),
            "InvalidArguments",
        ),
        (
            json!({ "name": "Other", "currency": "EUR", "bank": "Bank\nlast: X" }),
            "InvalidArguments",
        ),
        (
            json!({ "name": "Other", "currency": "EUR\u{200B}" }),
            "InvalidArguments",
        ),
        (
            json!({ "name": "Other", "currency": "EUR", "country": "FR\u{200B}" }),
            "InvalidArguments",
        ),
        (
            json!({ "name": "Other", "currency": "EUR", "wrapper": "PEA\u{200B}" }),
            "InvalidArguments",
        ),
    ] {
        assert_eq!(
            call("add_account", arguments.clone())
                .await
                .expect_err("refused")
                .code,
            code,
            "{arguments}"
        );
    }
    let duplicate = call("add_account", json!({ "name": "PEA", "currency": "EUR" }))
        .await
        .expect_err("refused");
    assert!(
        !duplicate.message.contains("PEA"),
        "AGT-042: the reason names only what was sent: {}",
        duplicate.message
    );

    // The window is told how many and the last; an account is no transaction.
    let told = bench.connections.sessions().remove(0);
    assert_eq!(told.accounts_added, 2);
    assert_eq!(told.last_account.as_deref(), Some("Livret"));
    assert_eq!(told.recordings, 0);
    assert_eq!(told.transactions_recorded, 0);

    // A blank bank is none, as in the window's form.
    call(
        "add_account",
        json!({ "name": "Savings", "currency": "EUR", "bank": "  " }),
    )
    .await
    .expect("a blank bank is none");

    // Its three accounts took three places of the session's limit and the refusals none:
    // the last place left is still free.
    for _ in 3..super::sessions::MAX_RECORDINGS - 1 {
        granted.count_recording();
    }
    call(
        "add_account",
        json!({ "name": "Last place", "currency": "EUR" }),
    )
    .await
    .expect("the last place");
    let past_the_limit = call("add_account", json!({ "name": "Gold", "currency": "EUR" }))
        .await
        .expect_err("refused");
    assert_eq!(past_the_limit.code, "SessionLimitReached");
}

// AGT-069 — an account an agent created carries the agent and its session in the account
// summaries; the owner's carries none, and deleting the account takes its mark with it.
#[tokio::test]
async fn agt_069_an_account_an_agent_created_is_marked() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    bench
        .tools
        .call(
            &granted,
            "add_account",
            &json!({ "name": "Hardware wallet", "currency": "EUR" }),
        )
        .await
        .expect("an account");

    let container = AppContainer::build(bench.pool.clone(), None, None, None);
    let rows = crate::use_cases::portfolio::account_summary::AccountSummaryUseCase::new(
        Arc::clone(&container.account_service),
        Arc::clone(&container.asset_service) as _,
        Arc::clone(&container.currency_service),
    )
    .get_account_summaries()
    .await
    .expect("the summaries")
    .summaries;
    let created_by = |name: &str| {
        rows.iter()
            .find(|row| row.name == name)
            .map(|row| row.created_by.clone())
            .expect("a row")
    };
    let mark = created_by("Hardware wallet").expect("marked");
    assert_eq!(
        (
            mark.agent.as_str(),
            mark.session.as_str(),
            mark.session_started_at.as_str()
        ),
        (
            granted.client.as_str(),
            granted.key.as_str(),
            granted.started_at.as_str()
        )
    );
    assert_eq!(created_by("PEA"), None);

    // AGT-040 — an agent reads the summaries without the marks: they name session keys.
    let read = bench
        .tools
        .call(&granted, "portfolio_summary", &json!({}))
        .await
        .expect("the summaries");
    assert!(read["summaries"]
        .as_array()
        .expect("rows")
        .iter()
        .all(|row| row.get("created_by").is_none()));

    let account = bench
        .accounts
        .get_all()
        .await
        .expect("accounts")
        .into_iter()
        .find(|account| account.name == "Hardware wallet")
        .expect("created");

    // The account's details carry the mark too, today's and a past date's (#1380).
    let details = crate::use_cases::portfolio::account_details::AccountDetailsUseCase::new(
        Arc::clone(&container.account_service),
        Arc::clone(&container.asset_service) as _,
        Arc::clone(&container.currency_service),
    );
    for as_of in [None, Some(day("2024-01-02"))] {
        let read = details.get_account_details(&account.id, as_of).await;
        let read = read.expect("the details");
        assert_eq!(read.created_by.as_ref(), Some(&mark), "{as_of:?}");
        // AGT-040 — an agent reads them without it.
        let read = bench
            .tools
            .call(
                &granted,
                "list_holdings",
                &json!({ "account": "Hardware wallet", "as_of": as_of }),
            )
            .await
            .expect("the holdings");
        assert_eq!(read["account_name"], "Hardware wallet");
        assert_eq!(read.get("created_by"), None, "{as_of:?}");
    }
    let owner = bench.accounts.get_all().await.expect("accounts");
    let owner = owner.iter().find(|account| account.name == "PEA");
    let owner = &owner.expect("the owner's").id;
    let read = details.get_account_details(owner, None).await;
    let created_by = read.expect("the details").created_by;
    assert_eq!(created_by, None);

    crate::use_cases::portfolio::account_deletion::AccountDeletionUseCase::new(
        Arc::clone(&bench.accounts) as _,
        Arc::clone(&bench.transactions),
        Arc::clone(&bench.fee_schedules),
    )
    .delete_account(&account.id)
    .await
    .expect("deleted");
    let marks: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM agent_account_creations")
        .fetch_one(&bench.pool)
        .await
        .expect("counted");
    assert_eq!(marks, 0, "the mark goes with its account");
}

// AGT-S49 / AGT-046 — no tool deletes an account, and none asks the owner to.
#[tokio::test]
async fn agt_s49_an_agent_asked_to_delete_an_account() {
    let named: Vec<&str> = super::definitions::definitions()
        .iter()
        .map(|tool| tool.name)
        .filter(|name| name.contains("account"))
        .collect();
    assert_eq!(
        named,
        [
            "list_accounts",
            "record_account_fee",
            "add_account",
            "request_archive_account",
            "request_unarchive_account"
        ]
    );
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    let account = json!({ "account": "PEA" });
    for asked in ["delete_account", "remove_account"] {
        let refused = bench.tools.call(&granted, asked, &account).await;
        assert_eq!(refused.expect_err("no such tool").code, "UnknownTool");
    }
}

// AGT-069 — the account and its mark are written together: a mark that cannot be written
// creates nothing, and the creation is refused and takes no place of the limit.
#[tokio::test]
async fn agt_069_an_account_whose_mark_cannot_be_written_is_not_created() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    sqlx::query("DROP TABLE agent_account_creations")
        .execute(&bench.pool)
        .await
        .expect("dropped");

    let refused = bench
        .tools
        .call(
            &granted,
            "add_account",
            &json!({ "name": "Hardware wallet", "currency": "EUR" }),
        )
        .await
        .expect_err("refused");
    assert_eq!(refused.code, "DatabaseError");
    assert!(bench
        .accounts
        .get_all()
        .await
        .expect("accounts")
        .iter()
        .all(|account| account.name != "Hardware wallet"));
    assert_eq!(bench.connections.sessions().remove(0).accounts_added, 0);
}

// AGT-077 — the rules an agent is told are the rules applied: every spec rule a statement
// cites exists, and every statement's example, recorded through the tools on a fresh
// portfolio, answers the figure it states. A statement that drifts from the engine fails here.
// The spec is a repository of its own, cloned at docs/spec. CI's shared Backend job checks out
// this repository alone (phileggel/tauri-ci#20): there the cited rules go unchecked and the
// examples still run; anywhere else a missing spec fails the test.
#[tokio::test]
async fn agt_077_the_rules_stated_are_the_ones_applied() {
    let spec_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs/spec");
    let specs: Option<String> = if spec_dir.is_dir() {
        Some(
            std::fs::read_dir(&spec_dir)
                .expect("the specs")
                .map(|entry| entry.expect("a spec").path())
                .filter(|path| path.extension().is_some_and(|extension| extension == "md"))
                .map(|path| std::fs::read_to_string(path).expect("a spec read"))
                .collect(),
        )
    } else if std::env::var("CI").is_ok_and(|value| value == "true") {
        eprintln!("AGT-077: no spec at docs/spec in CI, the cited rules are not checked");
        None
    } else {
        panic!("no spec at docs/spec: clone it there (docs/workflow.md § The spec)");
    };
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    let described = bench
        .tools
        .call(&granted, "describe_rules", &json!({}))
        .await
        .expect("described");
    assert_eq!(described["status"], "described");
    let rules = described["rules"].as_array().expect("rules");
    for rule in rules {
        for id in rule["rules"].as_array().expect("cited rules") {
            let id = id.as_str().expect("a rule id");
            if let Some(specs) = &specs {
                assert!(specs.contains(&format!("**{id} ")), "{id} is no spec rule");
            }
        }
        let example = rule
            .get("example")
            .unwrap_or_else(|| panic!("{} has no example", rule["topic"]));
        // #944 — an example names only what the test builds it from: a field no tool takes
        // (an old name of the fees parameter) fails here.
        for key in example.as_object().expect("an object").keys() {
            assert!(
                [
                    "account_country",
                    "account_currency",
                    "asset_currency",
                    "management_fees",
                    "calls",
                    "answers"
                ]
                .contains(&key.as_str()),
                "{}: unknown example field {key}",
                rule["topic"]
            );
        }
        let dir = tempfile::tempdir().expect("tempdir");
        let bench = workbench(dir.path()).await;
        let granted = session(&bench.connections).await;
        let call = |tool: &str, arguments: Value| {
            let (tools, granted) = (&bench.tools, &granted);
            let tool = tool.to_string();
            async move { tools.call(granted, &tool, &arguments).await }
        };
        for name in ["Example", "Other"] {
            // #944 — the example's fields are those `add_account` takes: one it does not
            // know would leave the fees off and the example's figure wrong.
            call(
                "add_account",
                json!({ "name": name, "currency": example["account_currency"], "country": example["account_country"],
                    "management_fees": example.get("management_fees").cloned().unwrap_or(Value::Bool(false)) }),
            )
            .await
            .expect("the example's accounts");
        }
        call(
            "add_asset",
            json!({ "name": "ACME", "reference": "ACME", "currency": example["asset_currency"], "kind": "Custom" }),
        )
        .await
        .expect("the example's asset");
        call(
            "record_deposit",
            json!({ "account": "Example", "amount": "100000", "date": "2024-01-02" }),
        )
        .await
        .expect("cash to buy with");
        let mut last = Value::Null;
        for step in example["calls"].as_array().expect("calls") {
            // #944 — every argument an example's call passes is one its tool declares: a
            // misnamed one would be ignored (AGT-040) and the example would say otherwise.
            let tool = step["tool"].as_str().expect("a tool");
            let declared = super::definitions::definitions()
                .into_iter()
                .find(|definition| definition.name == tool)
                .unwrap_or_else(|| panic!("{}: no tool {tool}", rule["topic"]))
                .input_schema;
            for key in step["arguments"].as_object().expect("arguments").keys() {
                assert!(
                    declared["properties"].get(key).is_some(),
                    "{}: {tool} takes no {key}",
                    rule["topic"]
                );
            }
            last = call(
                step["tool"].as_str().expect("a tool"),
                step["arguments"].clone(),
            )
            .await
            .unwrap_or_else(|refusal| panic!("{}: {refusal:?}", rule["topic"]));
        }
        let at = example["answers"]["at"].as_str().expect("a pointer");
        assert_eq!(
            last.pointer(at),
            Some(&example["answers"]["value"]),
            "{}",
            rule["topic"]
        );
    }
}

// AGT-063A / AGT-065D / #884 — a session records free shares and a split with the fraction
// sold for cash, each line marked and counted, and a Fraction on its own joining an operation;
// each previewed first; a group past the session's limit is refused.
#[tokio::test]
async fn agt_063a_a_session_records_a_fraction_with_its_operation_and_alone() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    let call = |tool: &'static str, arguments: Value| {
        let (tools, granted) = (&bench.tools, &granted);
        async move { tools.call(granted, tool, &arguments).await }
    };
    call(
        "record_deposit",
        json!({ "account": "PEA", "amount": 2000, "date": "2019-01-15" }),
    )
    .await
    .expect("deposited");
    call(
        "record_purchase",
        json!({ "account": "PEA", "asset": "CW8", "quantity": 10, "price": 100, "date": "2019-03-01" }),
    )
    .await
    .expect("bought");

    // Free shares: 1 delivered, 0.5 sold for 30.
    let free = json!({ "account": "PEA", "asset": "CW8", "quantity": 1, "date": "2019-04-01",
        "fraction": { "quantity": "0.5", "cash": "30" } });
    let previewed = call(
        "preview_recording",
        json!({ "tool": "record_free_shares", "arguments": free.clone() }),
    )
    .await
    .expect("previewed");
    assert_eq!(previewed["fraction"]["brought_in"], "1.5");
    let recorded = call("record_free_shares", free).await.expect("recorded");
    let lines = recorded["transactions"].as_array().expect("lines");
    assert_eq!(
        (&lines[0]["transaction_type"], &lines[1]["transaction_type"]),
        (&json!("FreeShares"), &json!("Fraction"))
    );
    assert_eq!(
        lines[0]["operation_group_id"],
        lines[1]["operation_group_id"]
    );

    // A split 3 for 2, 0.5 sold for 20; then, days later, a Fraction joining it alone.
    let split = call(
        "record_split",
        json!({ "account": "PEA", "asset": "CW8", "new": 3, "old": 2, "date": "2019-05-01",
            "fraction": { "quantity": "0.5", "cash": "20" } }),
    )
    .await
    .expect("a split with its fraction");
    let group = split["transactions"][0]["operation_group_id"].clone();
    assert!(group.is_string());
    let alone = json!({ "account": "PEA", "asset": "CW8", "quantity": "0.25", "cash": "8",
        "date": "2019-05-08", "operation_group_id": group.clone() });
    let previewed = call(
        "preview_recording",
        json!({ "tool": "record_fraction", "arguments": alone.clone() }),
    )
    .await
    .expect("previewed");
    assert_eq!(previewed["fraction"]["quantity"], "0.25");
    let joined = call("record_fraction", alone)
        .await
        .expect("recorded alone");
    assert_eq!(joined["transaction"]["operation_group_id"], group);

    let told = bench.connections.sessions().remove(0);
    assert_eq!(
        told.recordings, 7,
        "the deposit, the purchase, two groups of two and one"
    );

    // A split previewed with its fraction; free shares with none delivered.
    let previewed = call(
        "preview_recording",
        json!({ "tool": "record_split", "arguments": { "account": "PEA", "asset": "CW8",
            "new": 2, "old": 1, "date": "2019-06-01", "fraction": { "quantity": "0.5", "cash": "10" } } }),
    )
    .await
    .expect("a split previewed");
    assert!(
        previewed["fraction"]["brought_in"].is_null(),
        "a split's factor gives it"
    );
    let previewed = call(
        "preview_recording",
        json!({ "tool": "record_free_shares", "arguments": { "account": "PEA", "asset": "CW8",
            "quantity": 0, "date": "2019-06-01", "fraction": { "quantity": "0.5", "cash": "10" } } }),
    )
    .await
    .expect("the fraction alone delivered");
    assert_eq!(previewed["fraction"]["brought_in"], "0.5");

    // AGT-063A / AGT-065D — each line is corrected and cancelled on its own, as the agent's.
    let joined_id = joined["transaction"]["id"]
        .as_str()
        .expect("an id")
        .to_string();
    let corrected = call(
        "correct_recording",
        json!({ "transaction": joined_id.clone(), "total": "9" }),
    )
    .await
    .expect("the Fraction alone corrected");
    assert_eq!(corrected["transaction"]["total_amount"], "9");
    for line in [
        joined_id,
        split["transactions"][1]["id"]
            .as_str()
            .expect("an id")
            .to_string(),
        lines[1]["id"].as_str().expect("an id").to_string(),
        lines[0]["id"].as_str().expect("an id").to_string(),
    ] {
        call("cancel_recording", json!({ "transaction": line }))
            .await
            .expect("cancelled alone");
    }

    // A group of two does not fit in one place.
    for _ in 7..super::sessions::MAX_RECORDINGS - 1 {
        granted.count_recording();
    }
    assert_eq!(
        call(
            "record_free_shares",
            json!({ "account": "PEA", "asset": "CW8", "quantity": 1,
                "fraction": { "quantity": "0.5", "cash": "30" } }),
        )
        .await
        .expect_err("refused")
        .code,
        "SessionLimitReached"
    );
}

// #1170 / FRA-030 — a Fraction corrected by its quantity alone keeps the cash it brought in,
// in the preview as in the record; a purchase's total follows its price (AGT-050).
#[tokio::test]
async fn agt_055_a_fraction_corrected_by_its_quantity_keeps_its_cash() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    let call = |tool: &'static str, arguments: Value| {
        let (tools, granted) = (&bench.tools, &granted);
        async move { tools.call(granted, tool, &arguments).await }
    };
    call(
        "record_deposit",
        json!({ "account": "PEA", "amount": 2000, "date": "2019-01-15" }),
    )
    .await
    .expect("deposited");
    call(
        "record_purchase",
        json!({ "account": "PEA", "asset": "CW8", "quantity": 10, "price": 100, "date": "2019-03-01" }),
    )
    .await
    .expect("bought");
    let recorded = call(
        "record_free_shares",
        json!({ "account": "PEA", "asset": "CW8", "quantity": 1, "date": "2019-04-01",
            "fraction": { "quantity": "0.5", "cash": "30" } }),
    )
    .await
    .expect("recorded");
    let fraction = recorded["transactions"][1]["id"]
        .as_str()
        .expect("an id")
        .to_string();

    let previewed = call(
        "preview_recording",
        json!({ "tool": "correct_recording",
            "arguments": { "transaction": fraction.clone(), "quantity": "0.4" } }),
    )
    .await
    .expect("previewed");
    assert_eq!(previewed["transaction"]["total_amount"], "30");
    assert_eq!(previewed["after"]["cash"], previewed["before"]["cash"]);

    let corrected = call(
        "correct_recording",
        json!({ "transaction": fraction, "quantity": "0.4" }),
    )
    .await
    .expect("corrected");
    assert_eq!(corrected["transaction"]["quantity"], "0.4");
    assert_eq!(corrected["transaction"]["total_amount"], "30");
    let cash_now = call(
        "preview_recording",
        json!({ "tool": "record_deposit",
            "arguments": { "account": "PEA", "amount": 1, "date": "2019-04-02" } }),
    )
    .await
    .expect("previewed");
    assert_eq!(
        cash_now["before"]["cash"], "1030",
        "2000 - 1000 + 30, as recorded"
    );
}

// AGT-065D / AGT-S7, AGT-S8 — a Fraction recorded alone names its operation by the id of its
// line: previewed (FRA-025A), then recorded, it shares a new group with free shares the owner
// typed (FRA-013B, AGT-046); an operation of another asset, or both a group and an operation,
// is refused as the window refuses it (FRA-013A).
#[tokio::test]
async fn agt_065d_a_fraction_names_its_operation() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    let call = |tool: &'static str, arguments: Value| {
        let (tools, granted) = (&bench.tools, &granted);
        async move { tools.call(granted, tool, &arguments).await }
    };
    call(
        "record_deposit",
        json!({ "account": "PEA", "amount": 2000, "date": "2019-01-15" }),
    )
    .await
    .expect("deposited");
    let bought = call(
        "record_purchase",
        json!({ "account": "PEA", "asset": "CW8", "quantity": 25, "price": 50, "date": "2019-03-01" }),
    )
    .await
    .expect("bought");
    let (account_id, asset_id) = (
        bought["transaction"]["account_id"]
            .as_str()
            .expect("an account")
            .to_string(),
        bought["transaction"]["asset_id"]
            .as_str()
            .expect("an asset")
            .to_string(),
    );
    // The owner types 2.5 free shares in the window: their line carries no group.
    let free = bench
        .splits
        .record_free_shares(
            &account_id,
            asset_id,
            entered("2019-06-12"),
            250_000_000,
            None,
        )
        .await
        .expect("typed by the owner");
    assert_eq!(free.operation_group_id, None);

    let fraction = json!({ "account": "PEA", "asset": "CW8", "quantity": "0.5", "cash": "18.40",
        "date": "2019-07-03", "operation_id": free.id.clone() });
    let previewed = call(
        "preview_recording",
        json!({ "tool": "record_fraction", "arguments": fraction.clone() }),
    )
    .await
    .expect("previewed");
    assert_eq!(previewed["fraction"]["quantity"], "0.5");
    assert_eq!(
        previewed["fraction"]["held_after"], "27",
        "25 bought, 2.5 free, 0.5 sold"
    );
    let untouched = call(
        "list_transactions",
        json!({ "account": "PEA", "transaction_type": "FreeShares" }),
    )
    .await
    .expect("listed");
    assert!(
        untouched["transactions"][0]["operation_group_id"].is_null(),
        "a preview gives the operation no group"
    );
    // AGT-065D — an operation left `null` is none.
    let alone = call(
        "preview_recording",
        json!({ "tool": "record_fraction", "arguments": { "account": "PEA", "asset": "CW8",
            "quantity": "0.5", "cash": "18.40", "date": "2019-07-03", "operation_id": null } }),
    )
    .await
    .expect("previewed with no operation");
    assert_eq!(alone["fraction"]["quantity"], "0.5");
    let recorded = call("record_fraction", fraction).await.expect("recorded");
    let group = recorded["transaction"]["operation_group_id"].clone();
    assert!(group.is_string(), "a new group, given to both");
    let listed = call(
        "list_transactions",
        json!({ "account": "PEA", "transaction_type": "FreeShares" }),
    )
    .await
    .expect("listed");
    assert_eq!(listed["transactions"][0]["operation_group_id"], group);
    // AGT-S7 — 27 shares held, 18.40 more cash, the Fraction marked as the agent's.
    let account = call(
        "preview_recording",
        json!({ "tool": "record_deposit",
            "arguments": { "account": "PEA", "amount": 1, "date": "2019-07-04" } }),
    )
    .await
    .expect("previewed");
    assert_eq!(account["before"]["holdings"][0]["quantity"], "27");
    assert_eq!(account["before"]["cash"], "768.4", "2000 - 25 × 50 + 18.40");
    let fractions = call(
        "list_transactions",
        json!({ "account": "PEA", "transaction_type": "Fraction" }),
    )
    .await
    .expect("listed");
    assert_eq!(fractions["transactions"][0]["recorded_by"]["by"], "session");

    // AGT-S8 — an operation of another asset; both a group and an operation.
    call(
        "add_asset",
        json!({ "name": "Ardent", "reference": "ARD", "currency": "EUR", "kind": "Custom" }),
    )
    .await
    .expect("added");
    call(
        "record_purchase",
        json!({ "account": "PEA", "asset": "ARD", "quantity": 1, "price": 100, "date": "2019-03-01" }),
    )
    .await
    .expect("bought another");
    for (arguments, code, sentence) in [
        (
            json!({ "account": "PEA", "asset": "ARD", "quantity": "0.5", "cash": "5",
                "date": "2019-07-03", "operation_id": free.id.clone() }),
            "FractionOperationOfAnotherAsset",
            "another asset",
        ),
        (
            json!({ "account": "PEA", "asset": "CW8", "quantity": "0.5", "cash": "5",
                "date": "2019-07-03", "operation_id": free.id.clone(), "operation_group_id": "g" }),
            "FractionGroupAndOperation",
            "not both",
        ),
        (
            json!({ "account": "PEA", "asset": "CW8", "quantity": "0.5", "cash": "5",
                "date": "2019-07-03", "operation_id": "no-such-line" }),
            "FractionOperationNotFound",
            "not found",
        ),
        (
            json!({ "account": "PEA", "asset": "CW8", "quantity": "0.5", "cash": "5",
                "date": "2019-07-03", "operation_id": bought["transaction"]["id"].clone() }),
            "FractionOperationOfAnotherType",
            "split",
        ),
    ] {
        let refused = call("record_fraction", arguments)
            .await
            .expect_err("refused");
        assert_eq!(refused.code, code);
        assert!(refused.message.contains(sentence), "{}", refused.message);
    }
}

// AGT-053 / AGT-065C — the owner's removal of a session's recordings counts each part of an
// exchange and its Fraction removed, though the first removal of a part takes the others.
#[tokio::test]
async fn agt_053_an_exchange_and_its_fraction_count_as_removed() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    let call = |tool: &'static str, arguments: Value| {
        let (tools, granted) = (&bench.tools, &granted);
        async move { tools.call(granted, tool, &arguments).await }
    };
    call(
        "record_deposit",
        json!({ "account": "PEA", "amount": 2000, "date": "2019-01-15" }),
    )
    .await
    .expect("deposited");
    call(
        "record_purchase",
        json!({ "account": "PEA", "asset": "CW8", "quantity": 10, "price": 100, "date": "2019-03-01" }),
    )
    .await
    .expect("bought");
    call(
        "add_asset",
        json!({ "name": "MERGED", "reference": "MERGED", "currency": "EUR", "kind": "Custom" }),
    )
    .await
    .expect("the asset received");
    call(
        "record_share_exchange",
        json!({ "account": "PEA", "given": "CW8", "received": "MERGED", "quantity_given": 10,
            "quantity_received": 4, "date": "2019-06-01", "cash": 100, "value": 200,
            "fraction": { "quantity": "0.5", "cash": "30" } }),
    )
    .await
    .expect("recorded");

    let removal = bench
        .correction
        .remove_recorded_in_session(&granted.key)
        .await
        .expect("removed");
    assert_eq!(
        (removal.removed, removal.kept),
        (6, 0),
        "the deposit, the purchase, the three parts and the Fraction"
    );
}

// AGT-065C / #884 — a session records a spin-off with the percentage of the original's cost
// the company published, and an exchange with the fraction of the shares received sold for
// cash: previewed, then recorded, every line marked and counted.
#[tokio::test]
async fn agt_065c_a_session_records_a_spin_off_and_a_fraction() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    let call = |tool: &'static str, arguments: Value| {
        let (tools, granted) = (&bench.tools, &granted);
        async move { tools.call(granted, tool, &arguments).await }
    };
    call(
        "record_deposit",
        json!({ "account": "PEA", "amount": 2000, "date": "2019-01-15" }),
    )
    .await
    .expect("deposited");
    call(
        "record_purchase",
        json!({ "account": "PEA", "asset": "CW8", "quantity": 10, "price": 100, "date": "2019-03-01" }),
    )
    .await
    .expect("bought");
    for reference in ["SPUN", "MERGED"] {
        call(
            "add_asset",
            json!({ "name": reference, "reference": reference, "currency": "EUR", "kind": "Custom" }),
        )
        .await
        .expect("an asset received");
    }

    // A spin-off: CW8 kept, SPUN received at 25 % of its cost.
    let spun = call(
        "record_share_exchange",
        json!({ "account": "PEA", "given": "CW8", "received": "SPUN", "quantity_received": 2,
            "spin_off": true, "spin_off_percentage": "25", "date": "2019-05-01" }),
    )
    .await
    .expect("a spin-off");
    let received = spun["transactions"]
        .as_array()
        .expect("parts")
        .iter()
        .find(|part| part["transaction_type"] == "ShareExchangeReceived")
        .expect("the shares received")
        .clone();
    assert_eq!(received["total_amount"], "250", "25 % of 1000");
    assert_eq!(
        call(
            "record_share_exchange",
            json!({ "account": "PEA", "given": "CW8", "received": "SPUN", "quantity_received": 2,
                "spin_off": "yes" }),
        )
        .await
        .expect_err("refused")
        .code,
        "InvalidArguments"
    );
    for (extra, code) in [
        (json!({ "fraction": "0.5" }), "InvalidArguments"),
        (
            json!({ "fraction": { "quantity": "0.5" } }),
            "MissingArgument",
        ),
        (
            json!({ "spin_off": true, "quantity_given": 3 }),
            "SpinOffWithQuantityGiven",
        ),
    ] {
        let mut arguments = json!({ "account": "PEA", "given": "CW8", "received": "SPUN",
            "quantity_given": null, "quantity_received": 2, "spin_off": true, "date": "2019-05-02" });
        if extra.get("spin_off").is_none() {
            arguments["spin_off"] = json!(false);
            arguments["quantity_given"] = json!(10);
        }
        for (key, value) in extra.as_object().expect("an object") {
            arguments[key] = value.clone();
        }
        assert_eq!(
            call("record_share_exchange", arguments.clone())
                .await
                .expect_err("refused")
                .code,
            code,
            "{arguments}"
        );
    }

    // An exchange with a fraction: 4 MERGED delivered, 0.5 sold for 30.
    let exchange = json!({ "account": "PEA", "given": "CW8", "received": "MERGED",
        "quantity_given": 10, "quantity_received": 4, "date": "2019-06-01",
        "fraction": { "quantity": "0.5", "cash": "30" } });
    let previewed = call(
        "preview_recording",
        json!({ "tool": "record_share_exchange", "arguments": exchange.clone() }),
    )
    .await
    .expect("previewed");
    // Its lines share a group once recorded: none is shown before.
    for part in previewed["transactions"].as_array().expect("parts") {
        for id in ["id", "share_exchange_id", "operation_group_id"] {
            assert_eq!(part.get(id), Some(&Value::Null), "{id}");
        }
    }
    assert_eq!(previewed["fraction"]["quantity"], "0.5");
    assert_eq!(previewed["fraction"]["brought_in"], "4.5");
    assert_eq!(previewed["fraction"]["held_after"], "4");
    // AGT-072 / #1367 — the account itself is told, without the exchange and with it.
    let held = |evening: &str| -> Vec<String> {
        let holdings = previewed[evening]["holdings"].as_array();
        let holdings = holdings.expect("the account told");
        let shown = holdings.iter();
        shown
            .map(|held| format!("{} {}", held["asset"], held["quantity"]).replace('"', ""))
            .collect()
    };
    assert_eq!(held("before"), ["CW8 10", "SPUN 2"]);
    assert_eq!(held("after"), ["MERGED 4", "SPUN 2"]);

    let recorded = call("record_share_exchange", exchange)
        .await
        .expect("recorded");
    let lines = recorded["transactions"].as_array().expect("lines");
    assert_eq!(lines.len(), 3, "given, received, Fraction");
    assert_eq!(
        lines[1]["quantity"], "4.5",
        "the whole entitlement received"
    );
    // AGT-065C / SHX-040 — while its Fraction stands, a part is not cancelled: the Fraction
    // sold what the exchange brought in.
    let given_id = lines[0]["id"].as_str().expect("an id").to_string();
    assert!(call("cancel_recording", json!({ "transaction": given_id }))
        .await
        .is_err());
    assert_eq!(lines[2]["transaction_type"], "Fraction");
    assert!(lines[0]["operation_group_id"].is_string());
    assert!(lines
        .iter()
        .all(|line| line["operation_group_id"] == lines[0]["operation_group_id"]));
    let told = bench.connections.sessions().remove(0);
    assert_eq!(
        told.recordings, 7,
        "the deposit, the purchase, the spin-off's two parts and the exchange's three lines"
    );
    assert_eq!(
        told.last_recording.as_ref().map(|last| last.kind),
        Some(crate::context::account::TransactionType::Fraction),
        "the session's last recording is the Fraction, recorded last"
    );
    // AGT-065C — its Fraction is corrected and cancelled alone.
    let fraction_id = lines[2]["id"].as_str().expect("an id").to_string();
    let corrected = call(
        "correct_recording",
        json!({ "transaction": fraction_id, "total": "35" }),
    )
    .await
    .expect("corrected");
    assert_eq!(corrected["transaction"]["total_amount"], "35");
    call("cancel_recording", json!({ "transaction": fraction_id }))
        .await
        .expect("cancelled");
    let left = call(
        "list_transactions",
        json!({ "account": "PEA", "transaction_type": "ShareExchangeReceived" }),
    )
    .await
    .expect("listed");
    assert_eq!(left["total"], 2, "both exchanges' received sides stay");
}

// AGT-065B — a session records a share exchange: refused as the window refuses it, previewed
// on its account, each part marked and counted, never corrected part by part, and cancelled
// whole.
#[tokio::test]
async fn agt_065b_a_session_records_a_share_exchange() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    let call = |tool: &'static str, arguments: Value| {
        let (tools, granted) = (&bench.tools, &granted);
        async move { tools.call(granted, tool, &arguments).await }
    };
    call(
        "record_deposit",
        json!({ "account": "PEA", "amount": 2000, "date": "2019-01-15" }),
    )
    .await
    .expect("deposited");
    call(
        "record_purchase",
        json!({ "account": "PEA", "asset": "CW8", "quantity": 10, "price": 100, "date": "2019-03-01" }),
    )
    .await
    .expect("bought");
    call(
        "add_asset",
        json!({ "name": "NEWCO", "reference": "NEWCO", "currency": "EUR", "kind": "Custom" }),
    )
    .await
    .expect("the asset received");

    let base = json!({ "account": "PEA", "given": "CW8", "received": "NEWCO",
        "quantity_given": 10, "quantity_received": 4, "date": "2019-06-01" });
    let with = |extra: Value| {
        let mut arguments = base.clone();
        for (key, value) in extra.as_object().expect("an object") {
            arguments[key] = value.clone();
        }
        arguments
    };
    for (arguments, code) in [
        (with(json!({ "received": "CW8" })), "ShareExchangeSameAsset"),
        (with(json!({ "received": "NOPE" })), "AssetNotFound"),
        (with(json!({ "quantity_given": 20 })), "Oversell"),
        (with(json!({ "cash": 100 })), "ShareExchangeValueMissing"),
        (
            with(json!({ "cash_rate": 1 })),
            "ShareExchangeRateWithoutCash",
        ),
    ] {
        assert_eq!(
            call("record_share_exchange", arguments.clone())
                .await
                .expect_err("refused")
                .code,
            code,
            "{arguments}"
        );
    }

    // Previewed on its account, nothing written.
    let previewed = call(
        "preview_recording",
        json!({ "tool": "record_share_exchange", "arguments": with(json!({ "cash": 100, "value": 200 })) }),
    )
    .await
    .expect("previewed");
    assert_eq!(previewed["status"], "previewed");
    let kinds: Vec<&str> = previewed["transactions"]
        .as_array()
        .expect("parts")
        .iter()
        .map(|part| {
            for id in ["id", "share_exchange_id", "operation_group_id"] {
                assert_eq!(part.get(id), Some(&Value::Null), "{id}");
            }
            part["transaction_type"].as_str().expect("a type")
        })
        .collect();
    assert_eq!(
        kinds,
        [
            "ShareExchangeGiven",
            "ShareExchangeReceived",
            "ShareExchangeCash"
        ]
    );
    assert!(previewed["before"].is_object() && previewed["after"].is_object());

    // Recorded, each part marked and counted.
    let recorded = call(
        "record_share_exchange",
        with(json!({ "cash": 100, "value": 200 })),
    )
    .await
    .expect("recorded");
    assert_eq!(recorded["status"], "recorded");
    assert_eq!(
        (
            &recorded["account"],
            &recorded["given"],
            &recorded["received"]
        ),
        (&json!("PEA"), &json!("CW8"), &json!("NEWCO"))
    );
    let parts = recorded["transactions"].as_array().expect("parts");
    assert_eq!(parts.len(), 3);
    let told = bench.connections.sessions().remove(0);
    assert_eq!(
        told.last_recording.as_ref().map(|last| last.kind),
        Some(crate::context::account::TransactionType::ShareExchangeReceived),
        "the session's last recording is the received side"
    );
    assert_eq!(
        told.recordings, 5,
        "the deposit, the purchase and the three parts"
    );

    // A part is never corrected alone.
    let received = parts
        .iter()
        .find(|part| part["transaction_type"] == "ShareExchangeReceived")
        .expect("a received side");
    let refused = call(
        "correct_recording",
        json!({ "transaction": received["id"], "quantity": 5 }),
    )
    .await
    .expect_err("refused");
    assert_eq!(refused.code, "PartOfShareExchange");

    // Cancelling a part cancels the whole exchange.
    call("cancel_recording", json!({ "transaction": received["id"] }))
        .await
        .expect("cancelled");
    let listed = call("list_transactions", json!({ "account": "PEA" }))
        .await
        .expect("listed");
    let types: Vec<&str> = listed["transactions"]
        .as_array()
        .expect("transactions")
        .iter()
        .map(|row| row["transaction_type"].as_str().expect("a type"))
        .collect();
    assert!(
        types.iter().all(|kind| !kind.starts_with("ShareExchange")),
        "every part removed: {types:?}"
    );
    assert!(types.contains(&"Purchase"), "the purchase stays: {types:?}");
}

/// A session's portfolio for an exchange: 10 CW8 bought in PEA, and the asset NEWCO.
async fn ready_to_exchange(bench: &Workbench, granted: &super::sessions::Granted) {
    for (tool, arguments) in [
        (
            "record_deposit",
            json!({ "account": "PEA", "amount": 2000, "date": "2019-01-15" }),
        ),
        (
            "record_purchase",
            json!({ "account": "PEA", "asset": "CW8", "quantity": 10, "price": 100, "date": "2019-03-01" }),
        ),
        (
            "add_asset",
            json!({ "name": "NEWCO", "reference": "NEWCO", "currency": "EUR", "kind": "Custom" }),
        ),
    ] {
        bench
            .tools
            .call(granted, tool, &arguments)
            .await
            .expect("ready");
    }
}

/// Neither request asks the owner about a part of an operation the owner typed, and both say
/// that the window does it.
async fn refused_as_a_part(
    bench: &Workbench,
    granted: &super::sessions::Granted,
    parts: &[crate::context::account::Transaction],
    code: &str,
) {
    for id in parts.iter().map(|part| &part.id) {
        for (tool, ask) in [
            ("request_removal", json!({ "transaction": id })),
            (
                "request_change",
                json!({ "transaction": id, "amount": "1" }),
            ),
        ] {
            // Refused at once: a call that waits for the owner has asked.
            let refused = tokio::time::timeout(
                std::time::Duration::from_secs(5),
                bench.tools.call(granted, tool, &ask),
            )
            .await
            .expect("refused before asking, not waiting for the owner")
            .expect_err("refused");
            assert_eq!(refused.code, code, "{tool} {ask}");
            assert!(refused.message.contains("window"), "{}", refused.message);
        }
    }
}

// AGT-080 / AGT-065B — an agent's ask to remove a part of a share exchange the owner typed is
// refused at once: its deletion removes the whole exchange.
#[tokio::test]
async fn agt_065b_a_part_the_owner_typed_is_not_asked_about() {
    use crate::use_cases::transaction::share_exchange::{
        ShareExchangeRequest, ShareExchangeUseCase,
    };
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    ready_to_exchange(&bench, &granted).await;
    let assets = bench.assets.get_all_assets().await.expect("assets");
    let id_of = |reference: &str| {
        assets
            .iter()
            .find(|asset| asset.reference == reference)
            .expect("an asset")
            .id
            .clone()
    };
    let account = bench
        .accounts
        .get_all()
        .await
        .expect("accounts")
        .into_iter()
        .find(|account| account.name == "PEA")
        .expect("PEA")
        .id;
    let parts = ShareExchangeUseCase::new(
        Arc::clone(&bench.accounts) as _,
        Arc::clone(&bench.assets) as _,
        Arc::clone(&bench.currencies),
    )
    .record_share_exchange(
        &account,
        ShareExchangeRequest {
            asset_given_id: id_of("CW8"),
            asset_received_id: id_of("NEWCO"),
            date: entered("2019-06-01"),
            quantity_given: 1_000_000_000,
            quantity_received: 400_000_000,
            cash_paid: None,
            cash_rate: None,
            value_received: None,
            value_rate: None,
            note: None,
            spin_off: false,
            spin_off_percentage: None,
            fraction: None,
        },
    )
    .await
    .expect("the owner's exchange");

    refused_as_a_part(&bench, &granted, &parts, "PartOfShareExchange").await;
}

// AGT-047 / AGT-065B — every part of a share exchange takes a place of the session's limit,
// checked before the exchange: one that would pass it is refused whole.
#[tokio::test]
async fn agt_065b_a_share_exchange_fits_within_the_limit() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    ready_to_exchange(&bench, &granted).await;
    for _ in 3..super::sessions::MAX_RECORDINGS - 2 {
        granted.count_recording();
    }
    let exchange = |extra: Value| {
        let mut arguments = json!({ "account": "PEA", "given": "CW8", "received": "NEWCO",
            "quantity_given": 10, "quantity_received": 4, "date": "2019-06-01" });
        for (key, value) in extra.as_object().expect("an object") {
            arguments[key] = value.clone();
        }
        arguments
    };
    assert_eq!(
        bench
            .tools
            .call(
                &granted,
                "record_share_exchange",
                &exchange(json!({ "cash": 100, "value": 200 }))
            )
            .await
            .expect_err("three parts do not fit in two places")
            .code,
        "SessionLimitReached"
    );
    // AGT-065C — a Fraction takes a place as a part does.
    assert_eq!(
        bench
            .tools
            .call(
                &granted,
                "record_share_exchange",
                &exchange(json!({ "fraction": { "quantity": "0.5", "cash": "30" } }))
            )
            .await
            .expect_err("two parts and a Fraction do not fit in two places")
            .code,
        "SessionLimitReached"
    );
    let recorded = bench
        .tools
        .call(&granted, "record_share_exchange", &exchange(json!({})))
        .await
        .expect("two parts fit");
    assert_eq!(recorded["transactions"].as_array().map(Vec::len), Some(2));
    assert!(!granted.may_record_one_more());
}

// AGT-049 / AGT-065B — a share exchange whose parts cannot be marked is not recorded: the
// parts and their marks are one write.
// AGT-049 / AGT-063A / AGT-065D — free shares with their fraction, and a Fraction on its own,
// whose marks cannot be written are not recorded.
#[tokio::test]
async fn agt_063a_a_fraction_that_cannot_be_marked_is_not_recorded() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    ready_to_exchange(&bench, &granted).await;
    sqlx::query("DROP TABLE agent_recordings")
        .execute(&bench.pool)
        .await
        .expect("the marks cannot be written");

    for (tool, arguments) in [
        (
            "record_free_shares",
            json!({ "account": "PEA", "asset": "CW8", "quantity": 1, "date": "2019-06-01",
                "fraction": { "quantity": "0.5", "cash": "30" } }),
        ),
        (
            "record_fraction",
            json!({ "account": "PEA", "asset": "CW8", "quantity": "0.5", "cash": "30",
                "date": "2019-06-01" }),
        ),
    ] {
        let refused = bench
            .tools
            .call(&granted, tool, &arguments)
            .await
            .expect_err("not marked");
        assert_eq!(refused.code, "NotRecorded", "{tool}");
    }
    let written: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM transactions WHERE transaction_type IN ('Fraction', 'FreeShares')",
    )
    .fetch_one(&bench.pool)
    .await
    .expect("count");
    assert_eq!(written, 0, "nothing is written");
}

#[tokio::test]
async fn agt_065b_a_share_exchange_that_cannot_be_marked_is_not_recorded() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    ready_to_exchange(&bench, &granted).await;
    sqlx::query("DROP TABLE agent_recordings")
        .execute(&bench.pool)
        .await
        .expect("the marks cannot be written");

    let refused = bench
        .tools
        .call(
            &granted,
            "record_share_exchange",
            &json!({ "account": "PEA", "given": "CW8", "received": "NEWCO",
                "quantity_given": 10, "quantity_received": 4, "date": "2019-06-01" }),
        )
        .await
        .expect_err("not marked");
    assert_eq!(refused.code, "NotRecorded");
    let parts: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM transactions WHERE share_exchange_id IS NOT NULL")
            .fetch_one(&bench.pool)
            .await
            .expect("count");
    assert_eq!(parts, 0, "nothing of the exchange is written");
}

// AGT-076 / AGT-040 — a session reads an account's cost basis method and a holding's lots,
// oldest first, a lot taken whole included; an account under the weighted average has none,
// and an account or an asset it cannot name is refused. It is a read.
#[tokio::test]
async fn agt_076_a_session_reads_a_holdings_lots() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    let call = |tool: &'static str, arguments: Value| {
        let (tools, granted) = (&bench.tools, &granted);
        async move { tools.call(granted, tool, &arguments).await }
    };
    call(
        "add_account",
        json!({ "name": "Depot", "currency": "EUR", "country": "DE" }),
    )
    .await
    .expect("account added");
    call(
        "record_deposit",
        json!({ "account": "Depot", "amount": 5000, "date": "2019-01-15" }),
    )
    .await
    .expect("deposited");
    for (date, price) in [("2019-02-01", 100), ("2019-03-01", 200)] {
        call(
            "record_purchase",
            json!({ "account": "Depot", "asset": "CW8", "quantity": 10, "price": price, "date": date }),
        )
        .await
        .expect("bought");
    }
    call(
        "record_sale",
        json!({ "account": "Depot", "asset": "CW8", "quantity": 12, "price": 250, "date": "2019-04-01" }),
    )
    .await
    .expect("sold");

    let accounts = call("list_accounts", json!({})).await.expect("listed");
    let methods: Vec<(&str, &str)> = accounts
        .as_array()
        .expect("accounts")
        .iter()
        .map(|a| {
            (
                a["name"].as_str().expect("a name"),
                a["cost_basis_method"].as_str().expect("a method"),
            )
        })
        .collect();
    assert!(methods.contains(&("Depot", "Fifo")));
    assert!(methods.contains(&("PEA", "WeightedAverage")));

    let read = call("list_lots", json!({ "account": "depot", "asset": "CW8" }))
        .await
        .expect("lots read");
    assert_eq!(read["status"], "listed");
    assert_eq!(read["account"], "Depot");
    assert_eq!(read["asset"], "CW8");
    assert_eq!(read["cost_basis_method"], "Fifo");
    // AGT-014 — every figure reaches the agent as decimal text, the cost included: `call`
    // passes each answer through `figures_as_text`.
    let lots: Vec<(&str, &str, &str, &str, bool)> = read["lots"]
        .as_array()
        .expect("lots")
        .iter()
        .map(|lot| {
            (
                lot["acquired_on"].as_str().expect("a date"),
                lot["quantity"].as_str().expect("units"),
                lot["cost"].as_str().expect("a cost"),
                lot["remaining"].as_str().expect("units left"),
                lot["free"].as_bool().expect("free"),
            )
        })
        .collect();
    assert_eq!(
        lots,
        [
            ("2019-02-01", "10", "1000", "0", false),
            ("2019-03-01", "10", "2000", "8", false),
        ]
    );
    // CBM-034A — the weighted average gives no lot.
    let none = call("list_lots", json!({ "account": "PEA", "asset": "CW8" }))
        .await
        .expect("lots read");
    assert_eq!(none["cost_basis_method"], "WeightedAverage");
    assert_eq!(none["lots"], json!([]));
    // AGT-070 — what cannot be named is refused.
    for (arguments, code) in [
        (
            json!({ "account": "Nope", "asset": "CW8" }),
            "AccountNotFound",
        ),
        (
            json!({ "account": "Depot", "asset": "NOPE" }),
            "AssetNotFound",
        ),
        (json!({ "asset": "CW8" }), "MissingArgument"),
        (json!({ "account": "Depot" }), "MissingArgument"),
    ] {
        let refused = call("list_lots", arguments).await.expect_err("refused");
        assert_eq!(refused.code, code);
    }
}

// AGT-070 — a session lists an account's transactions, oldest first and in pages, with the
// id of each and who recorded it: the owner, an agent, or this session. It is a read.
#[tokio::test]
async fn agt_070_a_session_lists_the_transactions_of_an_account() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    let other = session(&bench.connections).await;
    let call = |tool: &'static str, arguments: Value| {
        let (tools, granted) = (&bench.tools, &granted);
        async move { tools.call(granted, tool, &arguments).await }
    };

    // The owner typed a deposit on 2026-01-02 (the seed); this session records two
    // transactions and another session one.
    call(
        "record_deposit",
        json!({ "account": "PEA", "amount": 2000, "date": "2019-01-15" }),
    )
    .await
    .expect("deposited");
    let purchase = call(
        "record_purchase",
        json!({ "account": "PEA", "asset": "CW8", "quantity": 10, "price": 100, "date": "2019-03-01", "note": "statement 2019" }),
    )
    .await
    .expect("bought");
    bench
        .tools
        .call(
            &other,
            "record_deposit",
            &json!({ "account": "PEA", "amount": 50, "date": "2019-05-01" }),
        )
        .await
        .expect("deposited by another session");

    let all = call("list_transactions", json!({ "account": "pea" }))
        .await
        .expect("listed");
    assert_eq!(all["status"], "listed");
    assert_eq!(all["account"], "PEA");
    assert_eq!(all["currency"], "EUR");
    assert_eq!(
        (
            all["total"].clone(),
            all["page"].clone(),
            all["pages"].clone()
        ),
        (json!(4), json!(1), json!(1))
    );
    let rows = all["transactions"].as_array().expect("transactions");
    let seen: Vec<(&str, &str, &str)> = rows
        .iter()
        .map(|row| {
            (
                row["date"].as_str().expect("a date"),
                row["transaction_type"].as_str().expect("a type"),
                row["recorded_by"]["by"].as_str().expect("who"),
            )
        })
        .collect();
    assert_eq!(
        seen,
        [
            ("2019-01-15", "Deposit", "session"),
            ("2019-03-01", "Purchase", "session"),
            ("2019-05-01", "Deposit", "agent"),
            ("2026-01-02", "Deposit", "owner"),
        ]
    );
    // A row says what a recording's answer says: the id, the figures as decimal text, the
    // asset by its reference — none for cash — the note, and the agent that recorded it.
    let bought = &rows[1];
    assert_eq!(bought["id"], purchase["transaction"]["id"]);
    assert_eq!(bought["asset"], "CW8");
    assert_eq!(bought["quantity"], "10");
    assert_eq!(bought["unit_price"], "100");
    assert_eq!(bought["total_amount"], "1000");
    assert_eq!(bought["fees"], "0");
    assert_eq!(bought["exchange_rate"], "1");
    assert_eq!(bought["note"], "statement 2019");
    assert_eq!(bought["recorded_by"]["agent"], "claude-code");
    assert_eq!(rows[0]["asset"], Value::Null);
    assert_eq!(rows[3]["recorded_by"], json!({ "by": "owner" }));

    // Each filter keeps its rows, and they combine.
    for (arguments, dates) in [
        (
            json!({ "account": "PEA", "asset": "cw8" }),
            vec!["2019-03-01"],
        ),
        (
            json!({ "account": "PEA", "from": "2019-02-01", "to": "2019-12-31" }),
            vec!["2019-03-01", "2019-05-01"],
        ),
        (
            json!({ "account": "PEA", "transaction_type": "deposit" }),
            vec!["2019-01-15", "2019-05-01", "2026-01-02"],
        ),
        (
            json!({ "account": "PEA", "recorded_by": "owner" }),
            vec!["2026-01-02"],
        ),
        (
            json!({ "account": "PEA", "recorded_by": "agent" }),
            vec!["2019-01-15", "2019-03-01", "2019-05-01"],
        ),
        (
            json!({ "account": "PEA", "recorded_by": "session" }),
            vec!["2019-01-15", "2019-03-01"],
        ),
        (
            json!({ "account": "PEA", "recorded_by": "session", "transaction_type": "Deposit", "to": "2019-01-15" }),
            vec!["2019-01-15"],
        ),
        (json!({ "account": "PEA", "from": "2030-01-01" }), vec![]),
    ] {
        let listed = call("list_transactions", arguments.clone())
            .await
            .expect("listed");
        let found: Vec<&str> = listed["transactions"]
            .as_array()
            .expect("transactions")
            .iter()
            .map(|row| row["date"].as_str().expect("a date"))
            .collect();
        assert_eq!(found, dates, "{arguments}");
    }

    // What is missing or misread is refused, naming only what was sent (AGT-042).
    for (arguments, code) in [
        (json!({}), "MissingArgument"),
        (json!({ "account": "NOPE" }), "AccountNotFound"),
        (
            json!({ "account": "PEA", "asset": "NOPE" }),
            "AssetNotFound",
        ),
        (
            json!({ "account": "PEA", "from": "january" }),
            "InvalidDate",
        ),
        (json!({ "account": "PEA", "to": 20190101 }), "InvalidDate"),
        (
            json!({ "account": "PEA", "transaction_type": "transfer" }),
            "InvalidArguments",
        ),
        (
            json!({ "account": "PEA", "recorded_by": "me" }),
            "InvalidArguments",
        ),
        (json!({ "account": "PEA", "page": 0 }), "InvalidArguments"),
        (
            json!({ "account": "PEA", "page": "two" }),
            "InvalidArguments",
        ),
    ] {
        assert_eq!(
            call("list_transactions", arguments.clone())
                .await
                .expect_err("refused")
                .code,
            code,
            "{arguments}"
        );
    }

    // It is a read: counted as one each time it is answered, never as a recording, and the
    // id it gives is the one this session cancels with.
    let told = bench.connections.sessions().remove(0);
    assert_eq!(told.reads, 9);
    assert_eq!(told.recordings, 2);
    assert!(granted.may_record_one_more());
    call(
        "cancel_recording",
        json!({ "transaction": bought["id"].clone() }),
    )
    .await
    .expect("cancelled by the listed id");

    // A page holds 100 transactions: one more than a page makes two.
    let account = bench.accounts.get_all().await.expect("accounts").remove(0);
    for nth in 1..=98 {
        bench
            .accounts
            .record_deposit(
                &account.id,
                entered(&format!("2020-01-{:02}", nth % 28 + 1)),
                M,
                None,
            )
            .await
            .expect("deposit");
    }
    let first = call("list_transactions", json!({ "account": "PEA" }))
        .await
        .expect("listed");
    assert_eq!(
        (first["total"].clone(), first["pages"].clone()),
        (json!(101), json!(2))
    );
    assert_eq!(first["transactions"].as_array().expect("rows").len(), 100);
    let second = call("list_transactions", json!({ "account": "PEA", "page": 2 }))
        .await
        .expect("listed");
    let last = second["transactions"].as_array().expect("rows");
    assert_eq!(last.len(), 1);
    assert_eq!(last[0]["date"], "2026-01-02");
    let past = call("list_transactions", json!({ "account": "PEA", "page": 3 }))
        .await
        .expect("listed");
    assert!(past["transactions"].as_array().expect("rows").is_empty());
}

// AGT-071 / AGT-040 / MKT-230/231 (#529) — get_price lists every reported split of the asset,
// whatever the date asked; list_holdings lists a holding's unrecorded splits, and a split
// recorded on that date ends it.
#[tokio::test]
async fn agt_071_an_agent_reads_the_reported_and_the_unrecorded_splits() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    let call = |tool: &'static str, arguments: Value| {
        let (tools, granted) = (&bench.tools, &granted);
        async move { tools.call(granted, tool, &arguments).await }
    };
    let asset = bench
        .assets
        .get_non_cash_assets()
        .await
        .expect("assets")
        .remove(0);
    call(
        "record_opening_balance",
        json!({ "account": "PEA", "asset": "CW8", "quantity": "10", "total_cost": 4000, "date": "2020-01-06" }),
    )
    .await
    .expect("recorded");
    bench
        .assets
        .record_reported_splits(
            &asset.id,
            day("2019-01-01"),
            &[
                crate::context::asset::DatedSplitFactor {
                    date: day("2022-07-18"),
                    new: 20,
                    old: 1,
                },
                crate::context::asset::DatedSplitFactor {
                    date: day("2024-03-04"),
                    new: 1,
                    old: 10,
                },
            ],
        )
        .await
        .expect("kept");

    let read = call("get_price", json!({ "asset": "CW8", "date": "2020-01-06" }))
        .await
        .expect("answered");
    assert_eq!(
        read["reported_splits"],
        json!([
            { "date": "2022-07-18", "new": 20, "old": 1 },
            { "date": "2024-03-04", "new": 1, "old": 10 },
        ])
    );
    assert_eq!(read.as_object().expect("an object").len(), 6);

    let unrecorded = |holdings: &Value| {
        holdings["holdings"]
            .as_array()
            .expect("holdings")
            .iter()
            .find(|holding| holding["asset_reference"] == "CW8")
            .expect("CW8 is held")["unrecorded_splits"]
            .clone()
    };
    let holdings = call("list_holdings", json!({ "account": "PEA" }))
        .await
        .expect("answered");
    assert_eq!(
        unrecorded(&holdings),
        json!([
            { "date": "2022-07-18", "new": 20, "old": 1 },
            { "date": "2024-03-04", "new": 1, "old": 10 },
        ])
    );
    call(
        "record_split",
        json!({ "account": "PEA", "asset": "CW8", "new": 20, "old": 1, "date": "2022-07-18" }),
    )
    .await
    .expect("recorded");
    let holdings = call("list_holdings", json!({ "account": "PEA" }))
        .await
        .expect("answered");
    assert_eq!(
        unrecorded(&holdings),
        json!([{ "date": "2024-03-04", "new": 1, "old": 10 }])
    );
}

// AGT-071 — a session reads the price the application holds for an asset at a date: the
// price of that date or the closest earlier one, with its own date and its source, or
// plainly that there is none. It is a read.
#[tokio::test]
async fn agt_071_a_session_reads_the_price_of_an_asset_at_a_date() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    let call = |tool: &'static str, arguments: Value| {
        let (tools, granted) = (&bench.tools, &granted);
        async move { tools.call(granted, tool, &arguments).await }
    };

    // An asset with no price says so, and is not refused.
    let none = call("get_price", json!({ "asset": "CW8" }))
        .await
        .expect("answered");
    assert_eq!(none["status"], "no_price");
    assert_eq!(none["price"], Value::Null);
    assert_eq!(none["asset"], "CW8");

    let asset = bench
        .assets
        .get_non_cash_assets()
        .await
        .expect("assets")
        .remove(0);
    bench
        .assets
        .record_asset_price(&asset.id, day("2019-12-31"), 500.0)
        .await
        .expect("typed by the owner");
    call(
        "record_price",
        json!({ "asset": "CW8", "price": 600, "date": "2020-06-30" }),
    )
    .await
    .expect("recorded by the agent");

    for (asked, found) in [
        (Some("2019-12-31"), Some(("2019-12-31", "500", "Manual"))),
        (Some("2020-03-15"), Some(("2019-12-31", "500", "Manual"))),
        (Some("2020-06-30"), Some(("2020-06-30", "600", "Agent"))),
        (Some("2020-12-31"), Some(("2020-06-30", "600", "Agent"))),
        (None, Some(("2020-06-30", "600", "Agent"))),
        (Some("2019-12-30"), None),
    ] {
        let arguments = match asked {
            Some(date) => json!({ "asset": "cw8", "date": date }),
            None => json!({ "asset": "cw8" }),
        };
        let answer = call("get_price", arguments.clone())
            .await
            .expect("answered");
        assert_eq!(answer["asset"], "CW8", "{arguments}");
        assert_eq!(answer["currency"], "EUR", "{arguments}");
        match found {
            Some((date, price, source)) => {
                assert_eq!(answer["status"], "priced", "{arguments}");
                assert_eq!(answer["price"]["date"], date, "{arguments}");
                assert_eq!(answer["price"]["price"], price, "{arguments}");
                assert_eq!(answer["price"]["source"], source, "{arguments}");
            }
            None => {
                assert_eq!(answer["status"], "no_price", "{arguments}");
                assert_eq!(answer["price"], Value::Null, "{arguments}");
            }
        }
        if let Some(date) = asked {
            assert_eq!(answer["date"], date, "{arguments}");
        }
    }

    // An archived asset keeps its prices, and they are read like any other.
    bench
        .assets
        .archive_asset(&asset.id)
        .await
        .expect("archived");
    let archived = call("get_price", json!({ "asset": "CW8", "date": "2020-01-01" }))
        .await
        .expect("answered");
    assert_eq!(archived["price"]["date"], "2019-12-31");

    for (arguments, code) in [
        (json!({}), "MissingArgument"),
        (json!({ "asset": "NOPE" }), "AssetNotFound"),
        (json!({ "asset": "CW8", "date": "december" }), "InvalidDate"),
        (json!({ "asset": "CW8", "date": 20191231 }), "InvalidDate"),
        (
            json!({ "asset": "CW8", "date": "2999-01-01" }),
            "InvalidDate",
        ),
    ] {
        assert_eq!(
            call("get_price", arguments.clone())
                .await
                .expect_err("refused")
                .code,
            code,
            "{arguments}"
        );
    }

    // Eight answers, eight reads; the one recorded price is the only place taken.
    let told = bench.connections.sessions().remove(0);
    assert_eq!(told.reads, 8);
    for _ in 1..super::sessions::MAX_RECORDINGS {
        granted.count_recording();
    }
    assert!(!granted.may_record_one_more());
}

// AGT-075 (#339) — list_prices answers an asset's prices oldest first, 100 to a page, each
// with its date, price and source, within dates both included; an asset with none in them
// is an empty page, an unknown one is refused, and each answer is a read.
#[tokio::test]
async fn agt_075_an_agent_lists_an_assets_prices_over_a_period() {
    use crate::context::asset::PRICES_PER_PAGE;

    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    let call = |tool: &'static str, arguments: Value| {
        let (tools, granted) = (&bench.tools, &granted);
        async move { tools.call(granted, tool, &arguments).await }
    };
    let asset = bench
        .assets
        .get_non_cash_assets()
        .await
        .expect("assets")
        .remove(0);

    let none = call("list_prices", json!({ "asset": "cw8" }))
        .await
        .expect("answered");
    assert_eq!(
        (
            none["total"].clone(),
            none["pages"].clone(),
            none["prices"].clone()
        ),
        (json!(0), json!(0), json!([]))
    );

    // One more price than a page holds, the newest typed first so the order is the read's.
    let first_day = jiff::civil::date(2020, 1, 1);
    let days: Vec<String> = (0..=PRICES_PER_PAGE as i64)
        .map(|offset| (first_day + jiff::Span::new().days(offset)).to_string())
        .collect();
    for (index, on) in days.iter().enumerate().rev() {
        bench
            .assets
            .record_asset_price(&asset.id, day(on), index as f64 + 1.0)
            .await
            .expect("typed by the owner");
    }
    let last_day = days.last().expect("a last day").clone();
    call(
        "record_price",
        json!({ "asset": "CW8", "price": 900, "date": last_day }),
    )
    .await
    .expect("recorded by the agent");

    let first = call("list_prices", json!({ "asset": "CW8" }))
        .await
        .expect("answered");
    assert_eq!(first["status"], "listed");
    assert_eq!(first["asset"], "CW8");
    assert_eq!(first["currency"], "EUR");
    assert_eq!(
        (
            first["total"].clone(),
            first["page"].clone(),
            first["pages"].clone()
        ),
        (json!(PRICES_PER_PAGE + 1), json!(1), json!(2))
    );
    let page = first["prices"].as_array().expect("prices");
    assert_eq!(page.len(), PRICES_PER_PAGE);
    assert_eq!(
        page[0],
        json!({ "date": "2020-01-01", "price": "1", "source": "Manual" })
    );
    assert!(page
        .windows(2)
        .all(|pair| pair[0]["date"].as_str() < pair[1]["date"].as_str()));
    let second = call("list_prices", json!({ "asset": "CW8", "page": 2 }))
        .await
        .expect("answered");
    assert_eq!(
        second["prices"],
        json!([{ "date": last_day, "price": "900", "source": "Agent" }])
    );
    let past = call("list_prices", json!({ "asset": "CW8", "page": 3 }))
        .await
        .expect("answered");
    assert_eq!(past["prices"], json!([]));

    // Both bounds included; reversed or future bounds keep none and are not refused.
    let ranged = call(
        "list_prices",
        json!({ "asset": "CW8", "from": "2020-01-02", "to": "2020-01-04" }),
    )
    .await
    .expect("answered");
    let dates: Vec<&str> = ranged["prices"]
        .as_array()
        .expect("prices")
        .iter()
        .map(|price| price["date"].as_str().expect("a date"))
        .collect();
    assert_eq!(dates, ["2020-01-02", "2020-01-03", "2020-01-04"]);
    assert_eq!(ranged["total"], 3);
    for arguments in [
        json!({ "asset": "CW8", "from": "2020-02-01", "to": "2020-01-01" }),
        json!({ "asset": "CW8", "from": "2999-01-01" }),
    ] {
        let empty = call("list_prices", arguments.clone())
            .await
            .expect("answered");
        assert_eq!(empty["total"], 0, "{arguments}");
    }

    // An archived asset keeps its prices, and they are listed like any other.
    bench
        .assets
        .archive_asset(&asset.id)
        .await
        .expect("archived");
    let archived = call("list_prices", json!({ "asset": "CW8", "to": "2020-01-01" }))
        .await
        .expect("answered");
    assert_eq!(archived["total"], 1);

    for (arguments, code) in [
        (json!({}), "MissingArgument"),
        (json!({ "asset": "NOPE" }), "AssetNotFound"),
        (json!({ "asset": "CW8", "from": "january" }), "InvalidDate"),
        (json!({ "asset": "CW8", "to": 20200101 }), "InvalidDate"),
        (json!({ "asset": "CW8", "page": 0 }), "InvalidArguments"),
        (json!({ "asset": "CW8", "page": "2" }), "InvalidArguments"),
    ] {
        assert_eq!(
            call("list_prices", arguments.clone())
                .await
                .expect_err("refused")
                .code,
            code,
            "{arguments}"
        );
    }

    // Eight answers, eight reads; the one recorded price is the only place taken.
    let told = bench.connections.sessions().remove(0);
    assert_eq!(told.reads, 8);
    for _ in 1..super::sessions::MAX_RECORDINGS {
        granted.count_recording();
    }
    assert!(!granted.may_record_one_more());
}

// AGT-036 / B45 / TODO-083 — every write an agent makes reaches the window with the session's
// change after it: an added asset, a transaction on it, a price, an account, then many recordings sent
// at once, none of them lost to the one after.
#[tokio::test]
async fn agt_036_every_write_of_an_agent_reaches_the_window() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let (gate, mut window) = application_on_bus(data_dir.path()).await;
    gate.allow(true).expect("allowed");
    let owner = owner_answers(&gate, true);
    const MANY: u32 = 40;
    let mut lines = vec![
        json!({ "jsonrpc": "2.0", "id": 0, "method": "initialize",
            "params": { "clientInfo": { "name": "claude-code" } } })
        .to_string(),
        call(
            1,
            "add_asset",
            json!({ "name": "Air Liquide", "reference": "AI",
            "currency": "EUR", "kind": "custom" }),
        ),
        call(
            2,
            "record_purchase",
            json!({ "account": "PEA", "asset": "AI",
            "quantity": "1", "price": "1", "date": "2026-02-01" }),
        ),
        call(
            3,
            "record_price",
            json!({ "asset": "AI", "price": "2", "date": "2026-02-01" }),
        ),
        call(
            4,
            "add_account",
            json!({ "name": "Hardware wallet", "currency": "EUR" }),
        ),
    ];
    lines.extend((0..MANY).map(|n| {
        call(
            5 + n,
            "record_purchase",
            json!({ "account": "PEA", "asset": "CW8",
            "quantity": "1", "price": "1", "date": "2026-02-02" }),
        )
    }));

    let answered = answers(data_dir.path(), &lines).await;
    owner.await.expect("owner");
    assert!(answered[1..]
        .iter()
        .all(|answer| answer["result"]["isError"] == false));

    // What the window is told, call by call: the session's change closes each call, and a
    // call that wrote is told by its write's event first, once: a recording and its mark are
    // one write (AGT-049).
    let told = window.drain();
    let calls: Vec<&[Event]> = told
        .split(|event| *event == Event::AgentConnectionChanged)
        .collect();
    let mut writes = vec![
        Event::AssetUpdated,
        Event::TransactionUpdated,
        Event::AssetPriceUpdated,
        Event::AccountUpdated,
    ];
    writes.extend((0..MANY).map(|_| Event::TransactionUpdated));
    let mut told_writes = calls.iter().filter(|call| !call.is_empty());
    for write in &writes {
        let call = told_writes
            .next()
            .unwrap_or_else(|| panic!("{write:?} was not told: {told:?}"));
        assert_eq!(*call, std::slice::from_ref(write));
    }
    assert!(told_writes.next().is_none(), "{told:?}");
    assert_eq!(told.last(), Some(&Event::AgentConnectionChanged));
}

/// CW8 listed in Paris: an asset that shares its reference with the seeded CW8.
fn paris_listing() -> Value {
    json!({ "name": "Amundi MSCI World Paris", "reference": "CW8", "currency": "EUR",
        "kind": "listed", "isin": "LU1681043599", "exchange": "XPAR" })
}

/// The owner answers the next removal request of `connections`.
pub(super) async fn removal_waiting(
    connections: &AgentConnections,
) -> super::requests::RemovalRequest {
    for _ in 0..400 {
        if let Some(request) = connections.removals().into_iter().next() {
            return request;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("no removal request arrived");
}

// AGT-080 / AGT-081 / AGT-082 — an agent asks to remove a transaction the owner typed: the
// window is shown it in full, a refusal gives the agent nothing and removes nothing, the
// next ask is asked again, and a yes removes it through the window's deletion.
#[tokio::test]
async fn agt_080_an_agent_asks_and_the_owner_answers_each_removal() {
    use super::gate::{answer_removal, AnswerRefused};
    use crate::context::account::TransactionType;

    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = Arc::new(workbench(data_dir.path()).await);
    let granted = session(&bench.connections).await;
    let account = bench.accounts.get_all().await.expect("accounts").remove(0);
    let deposit = bench
        .accounts
        .get_account_journal(
            &account.id,
            &crate::context::account::JournalFilter::default(),
        )
        .await
        .expect("journal")
        .rows
        .remove(0)
        .transaction;
    let ask = |granted: super::sessions::Granted| {
        let bench = Arc::clone(&bench);
        let id = deposit.id.clone();
        tokio::spawn(async move {
            bench
                .tools
                .call(&granted, "request_removal", &json!({ "transaction": id }))
                .await
        })
    };

    // Asked, and shown in full; the call waits.
    let asked = ask(granted.clone());
    let request = removal_waiting(&bench.connections).await;
    assert_eq!(request.client, "claude-code");
    assert_eq!(request.session, granted.session_id);
    assert_eq!(request.transaction.id, deposit.id);
    assert_eq!(request.transaction.date, day("2026-01-02"));
    assert_eq!(request.transaction.account, "PEA");
    assert_eq!(request.transaction.currency, "EUR");
    assert_eq!(request.transaction.kind, TransactionType::Deposit);
    assert_eq!(request.transaction.asset_name, None);
    assert_eq!(request.transaction.amount, 5_000 * M);
    assert!(!asked.is_finished());

    // Refused: the agent is given nothing, and nothing is removed.
    answer_removal(&bench.connections, &bench.correction, request.id, false)
        .await
        .expect("answered");
    let refused = asked.await.expect("asked").expect_err("refused");
    assert_eq!(refused.code, "RemovalRefused");
    assert!(bench.connections.removals().is_empty());
    assert!(bench
        .accounts
        .get_transaction_by_id(&deposit.id)
        .await
        .expect("read")
        .is_some());
    // The request is gone once answered.
    assert_eq!(
        answer_removal(&bench.connections, &bench.correction, request.id, true).await,
        Err(AnswerRefused::Gone)
    );

    // Nothing of the refusal is kept: the same transaction is asked again, and removed.
    let asked = ask(granted.clone());
    let request = removal_waiting(&bench.connections).await;
    answer_removal(&bench.connections, &bench.correction, request.id, true)
        .await
        .expect("removed");
    let removed = asked.await.expect("asked").expect("removed");
    assert_eq!(
        removed,
        json!({ "status": "removed", "transaction": deposit.id })
    );
    assert!(bench
        .accounts
        .get_transaction_by_id(&deposit.id)
        .await
        .expect("read")
        .is_none());

    // A transaction an agent recorded is not asked about: a session cancels or corrects it.
    let of_the_agent = recorded_id(
        &bench
            .tools
            .call(
                &granted,
                "record_deposit",
                &json!({ "account": "PEA", "amount": 10, "date": "2026-01-03" }),
            )
            .await
            .expect("recorded"),
    );
    let refused = bench
        .tools
        .call(
            &granted,
            "request_removal",
            &json!({ "transaction": of_the_agent }),
        )
        .await
        .expect_err("refused");
    assert_eq!(refused.code, "NotTypedByOwner");
    assert!(bench.connections.removals().is_empty());
}

// AGT-080 / AGT-081 — what is refused before anything is asked, and a yes to a transaction that
// changed while its request waited.
#[tokio::test]
async fn agt_080_a_removal_is_refused_before_asking_or_once_the_transaction_changed() {
    use super::gate::{answer_removal, AnswerRefused};
    use crate::use_cases::transaction::trade::{Target, Trade, TradeAmount, TradeAsked};

    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = Arc::new(workbench(data_dir.path()).await);
    let granted = session(&bench.connections).await;
    for (arguments, code) in [
        (json!({}), "MissingArgument"),
        (json!({ "transaction": 7 }), "MissingArgument"),
        (
            json!({ "transaction": "no-such-transaction" }),
            "TransactionNotFound",
        ),
        (
            json!({ "transaction": "x".repeat(200) }),
            "TransactionNotFound",
        ),
    ] {
        let refused = bench
            .tools
            .call(&granted, "request_removal", &arguments)
            .await
            .expect_err("refused");
        assert_eq!(refused.code, code, "{arguments}");
    }
    assert!(bench.connections.removals().is_empty(), "nothing was asked");

    // The owner typed an opening balance and a sale that depends on it.
    let target = |date: &str, quantity: i64| Target {
        account: "PEA".to_string(),
        asset: "CW8".to_string(),
        date: Some(day(date)),
        quantity: quantity * 100,
    };
    let opened = record_trade(
        &bench,
        TradeAsked::Open {
            target: target("2026-01-05", 10 * M),
            total_cost: 4_000 * M,
            rate: None,
        },
        day("2026-10-14"),
    )
    .await
    .expect("opened");
    record_trade(
        &bench,
        TradeAsked::Sell(Trade {
            target: target("2026-03-01", 8 * M),
            amount: TradeAmount::Price(500 * M),
            fees: 0,
            rate: Some(M),
            note: None,
        }),
        day("2026-10-14"),
    )
    .await
    .expect("sold");

    // AGT-081 — a transaction that changed while its request waited is not removed: the
    // owner answered what was shown.
    let sold = bench
        .accounts
        .get_account_journal(
            &opened.transaction.account_id,
            &crate::context::account::JournalFilter::default(),
        )
        .await
        .expect("journal")
        .rows
        .into_iter()
        .find(|row| {
            row.transaction.transaction_type == crate::context::account::TransactionType::Sell
        })
        .expect("the sale")
        .transaction;
    let ask = |id: String| {
        let tools = Arc::clone(&bench);
        let granted = granted.clone();
        tokio::spawn(async move {
            tools
                .tools
                .call(&granted, "request_removal", &json!({ "transaction": id }))
                .await
        })
    };
    let asked = ask(sold.id.clone());
    let request = removal_waiting(&bench.connections).await;
    bench
        .correction
        .correct_transaction(
            &sold.account_id,
            &sold.id,
            CorrectionFields {
                date: EntryDate::on_the_day(sold.date),
                quantity: 7 * M,
                unit_price: sold.unit_price,
                currency: None,
                exchange_rate: Some(sold.exchange_rate),
                fees: sold.fees,
                total: None,
                note: None,
            },
        )
        .await
        .expect("corrected in the journal");
    assert_eq!(
        answer_removal(&bench.connections, &bench.correction, request.id, true).await,
        Err(AnswerRefused::NotDone {
            reason: "TransactionChanged".to_string()
        })
    );
    assert_eq!(
        asked.await.expect("asked").expect_err("changed").code,
        "TransactionChanged"
    );

    // One deleted in the journal while its request waited is not found.
    let asked = ask(sold.id.clone());
    let request = removal_waiting(&bench.connections).await;
    bench
        .correction
        .cancel_transaction(&sold.account_id, &sold.id)
        .await
        .expect("deleted in the journal");
    assert_eq!(
        answer_removal(&bench.connections, &bench.correction, request.id, true).await,
        Err(AnswerRefused::NotDone {
            reason: "TransactionNotFound".to_string()
        })
    );
    assert_eq!(
        asked.await.expect("asked").expect_err("gone").code,
        "TransactionNotFound"
    );

    // AGT-082 — a request whose session ends is withdrawn, and its call refused.
    let tools = Arc::clone(&bench);
    let id = opened.transaction.id.clone();
    let waiting_granted = granted.clone();
    let asked = tokio::spawn(async move {
        tools
            .tools
            .call(
                &waiting_granted,
                "request_removal",
                &json!({ "transaction": id }),
            )
            .await
    });
    removal_waiting(&bench.connections).await;
    assert!(bench.connections.end(granted.session_id));
    let refused = asked.await.expect("asked").expect_err("refused");
    assert_eq!(refused.code, "RemovalRefused");
    assert!(bench.connections.removals().is_empty());
}

// AGT-070 — the listing's edges: no page when nothing is kept, bounds the wrong way round
// keep nothing, arguments that are not text, the order within one date, a split's factor
// as its quantity, when the recording session started, and a name that matches two assets.
#[tokio::test]
async fn agt_070_the_edges_of_a_listing() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    let call = |tool: &'static str, arguments: Value| {
        let (tools, granted) = (&bench.tools, &granted);
        async move { tools.call(granted, tool, &arguments).await }
    };

    let nothing = call(
        "list_transactions",
        json!({ "account": "PEA", "from": "2030-01-01" }),
    )
    .await
    .expect("listed");
    assert_eq!(nothing["total"], 0);
    assert_eq!(nothing["pages"], 0, "{nothing}");
    let reversed = call(
        "list_transactions",
        json!({ "account": "PEA", "from": "2026-12-31", "to": "2019-01-01" }),
    )
    .await
    .expect("listed, not refused");
    assert_eq!(reversed["total"], 0);

    // Three transactions on one date come in the order they were entered; a split's
    // quantity is its factor; a marked one says when its session started.
    for (tool, arguments) in [
        (
            "record_deposit",
            json!({ "account": "PEA", "amount": 2000, "date": "2019-03-01" }),
        ),
        (
            "record_purchase",
            json!({ "account": "PEA", "asset": "CW8", "quantity": 10, "price": 100, "date": "2019-03-01" }),
        ),
        (
            "record_split",
            json!({ "account": "PEA", "asset": "CW8", "new": 3, "old": 1, "date": "2019-03-01" }),
        ),
    ] {
        call(tool, arguments).await.expect("recorded");
    }
    let listed = call(
        "list_transactions",
        json!({ "account": "PEA", "to": "2019-12-31" }),
    )
    .await
    .expect("listed");
    let rows = listed["transactions"].as_array().expect("rows");
    let kinds: Vec<&str> = rows
        .iter()
        .map(|row| row["transaction_type"].as_str().expect("a kind"))
        .collect();
    assert_eq!(kinds, ["Deposit", "Purchase", "Split"]);
    assert_eq!(rows[2]["quantity"], "3");
    assert_eq!(
        rows[0]["recorded_by"]["session_started_at"],
        json!(granted.started_at)
    );

    // An asset whose reference another shares is ambiguous by that reference.
    call("add_asset", paris_listing()).await.expect("added");
    for (arguments, code) in [
        (
            json!({ "account": "PEA", "asset": "CW8" }),
            "AssetAmbiguous",
        ),
        (json!({ "account": "PEA", "page": "2" }), "InvalidArguments"),
        (json!({ "account": 7 }), "MissingArgument"),
        (json!({ "account": "PEA", "asset": 7 }), "InvalidArguments"),
        (
            json!({ "account": "PEA", "transaction_type": 7 }),
            "InvalidArguments",
        ),
        (
            json!({ "account": "PEA", "recorded_by": true }),
            "InvalidArguments",
        ),
    ] {
        assert_eq!(
            call("list_transactions", arguments.clone())
                .await
                .expect_err("refused")
                .code,
            code,
            "{arguments}"
        );
    }
}

// AGT-071 — the date answered when none is asked is today; a fetched price names its
// provider; the price carries its date, its figure and its source, and nothing else; a
// name that matches two assets is refused.
#[tokio::test]
async fn agt_071_the_edges_of_a_price_read() {
    use crate::context::asset::DatedClose;

    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    let call = |tool: &'static str, arguments: Value| {
        let (tools, granted) = (&bench.tools, &granted);
        async move { tools.call(granted, tool, &arguments).await }
    };
    let asset = bench
        .assets
        .get_non_cash_assets()
        .await
        .expect("assets")
        .remove(0);
    bench
        .assets
        .record_daily_closes(
            &asset.id,
            vec![DatedClose {
                date: day("2020-01-02"),
                price: 300 * M,
            }],
        )
        .await
        .expect("fetched");

    let read = call("get_price", json!({ "asset": "CW8" }))
        .await
        .expect("answered");
    assert_eq!(read["date"], jiff::ZonedDateTime::now().date().to_string());
    assert_eq!(
        read["price"],
        json!({ "date": "2020-01-02", "price": "300", "source": "YahooFinance" })
    );

    call("add_asset", paris_listing()).await.expect("added");
    assert_eq!(
        call("get_price", json!({ "asset": "CW8" }))
            .await
            .expect_err("refused")
            .code,
        "AssetAmbiguous"
    );
}

// AGT-064 — the edges of an addition: what the form refuses, with its codes and the
// reason of a duplicate; the exchange read with case ignored; a shared reference; a refused
// addition takes no place of the limit; an added asset is no recording.
#[tokio::test]
async fn agt_064_the_edges_of_an_addition() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    let call = |tool: &'static str, arguments: Value| {
        let (tools, granted) = (&bench.tools, &granted);
        async move { tools.call(granted, tool, &arguments).await }
    };

    for (arguments, code) in [
        (
            json!({ "name": "", "reference": "MC", "currency": "EUR", "kind": "custom" }),
            "MissingArgument",
        ),
        (
            json!({ "name": 7, "reference": "MC", "currency": "EUR", "kind": "custom" }),
            "MissingArgument",
        ),
        (
            json!({ "name": "LVMH", "reference": "", "currency": "EUR", "kind": "custom" }),
            "MissingArgument",
        ),
        (
            json!({ "name": "LVMH", "reference": "MC", "currency": 7, "kind": "custom" }),
            "MissingArgument",
        ),
        (
            json!({ "name": "LVMH", "reference": "MC", "currency": "EUR", "class": "cash" }),
            "InvalidArguments",
        ),
        (
            json!({ "name": "LVMH", "reference": "MC", "currency": "EUR", "kind": 7 }),
            "InvalidArguments",
        ),
        (
            json!({ "name": "LVMH", "reference": "MC", "currency": "EUR", "kind": "listed", "isin": "FR123" }),
            "InvalidIsinFormat",
        ),
        (
            json!({ "name": "LVMH", "reference": "MC", "currency": "EUR", "kind": "listed", "isin": "FR0000121014", "exchange": "NOPE" }),
            "InvalidExchange",
        ),
        (
            json!({ "name": "Flat", "reference": "FLAT", "currency": "EUR", "kind": "custom", "exchange": "XPAR" }),
            "ExchangeNotAllowed",
        ),
        (
            json!({ "name": "Ether", "reference": "ETH", "currency": "EUR", "kind": "crypto", "class": "realestate" }),
            "ClassNotAllowed",
        ),
    ] {
        let refused = call("add_asset", arguments.clone())
            .await
            .expect_err("refused");
        assert_eq!(code_or_field(&refused), code, "{arguments}");
    }

    // The exchange is read with case ignored; another asset sharing the reference is said.
    let paris = call(
        "add_asset",
        json!({ "name": "Amundi MSCI World Paris", "reference": "CW8", "currency": "EUR", "kind": "listed", "isin": "LU1681043599", "exchange": "xpar" }),
    )
    .await
    .expect("added");
    assert_eq!(paris["asset"]["exchange"], "XPAR");
    assert_eq!(paris["reference_shared"], true);

    // A duplicate is refused, an archived one included, and the reason names nothing.
    let lvmh = json!({ "name": "LVMH", "reference": "MC", "currency": "EUR", "kind": "listed", "isin": "FR0000121014" });
    call("add_asset", lvmh.clone()).await.expect("added");
    let duplicate = call("add_asset", lvmh.clone()).await.expect_err("refused");
    assert_eq!(duplicate.code, "AssetAlreadyExists");
    assert!(!duplicate.message.contains("LVMH") && !duplicate.message.contains("MC"));
    let added = bench
        .assets
        .get_non_cash_assets_by_name(true)
        .await
        .expect("assets")
        .into_iter()
        .find(|asset| asset.name == "LVMH")
        .expect("LVMH");
    bench
        .assets
        .archive_asset(&added.id)
        .await
        .expect("archived");
    assert_eq!(
        call("add_asset", lvmh).await.expect_err("refused").code,
        "AssetAlreadyExists"
    );

    // An added asset is no recording: the session's tools do not name it, and removing
    // everything the session recorded leaves it.
    assert_eq!(
        call(
            "cancel_recording",
            json!({ "transaction": added.id.clone() })
        )
        .await
        .expect_err("refused")
        .code,
        "NotYourRecording"
    );
    bench
        .correction
        .remove_recorded_in_session(&granted.key)
        .await
        .expect("removed");
    assert!(bench
        .assets
        .get_non_cash_assets_by_name(true)
        .await
        .expect("assets")
        .iter()
        .any(|asset| asset.id == added.id));

    // A refused addition takes no place: with one place left, a refusal leaves it free.
    for _ in 2..super::sessions::MAX_RECORDINGS - 1 {
        granted.count_recording();
    }
    assert_eq!(
        call("add_asset", json!({ "name": "LVMH", "reference": "MC", "currency": "EUR", "kind": "listed", "isin": "FR0000121014" }))
            .await
            .expect_err("refused")
            .code,
        "AssetAlreadyExists"
    );
    call(
        "add_asset",
        json!({ "name": "Air Liquide", "reference": "AI", "currency": "EUR", "kind": "custom" }),
    )
    .await
    .expect("the last place");
    assert_eq!(
        call(
            "add_asset",
            json!({ "name": "Bitcoin", "reference": "BTC", "currency": "EUR", "kind": "crypto" }),
        )
        .await
        .expect_err("refused")
        .code,
        "SessionLimitReached"
    );
}

// AGT-063 — the edges of a split and free shares through the tool: the ratio's forms, the
// window's refusals with their codes, no price recorded, and a split removed with the
// session's recordings.
#[tokio::test]
async fn agt_063_the_edges_of_a_split_and_free_shares() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    let call = |tool: &'static str, arguments: Value| {
        let (tools, granted) = (&bench.tools, &granted);
        async move { tools.call(granted, tool, &arguments).await }
    };
    call(
        "record_purchase",
        json!({ "account": "PEA", "asset": "CW8", "quantity": 10, "price": 100, "date": "2026-02-01" }),
    )
    .await
    .expect("bought");

    for (tool, arguments, code) in [
        (
            "record_split",
            json!({ "account": "PEA", "asset": "CW8", "new": "99999999999999999999", "old": 1 }),
            "InvalidFigure",
        ),
        (
            "record_split",
            json!({ "account": "PEA", "asset": "CW8", "new": 99_999_999_999_999_i64, "old": 1 }),
            "SplitFactorNotPositive",
        ),
        // The account's cash is never named (CSH-018): a split or free shares of it is not found.
        (
            "record_split",
            json!({ "account": "PEA", "asset": "EUR", "new": 2, "old": 1 }),
            "AssetNotFound",
        ),
        (
            "record_free_shares",
            json!({ "account": "PEA", "asset": "EUR", "quantity": 1 }),
            "AssetNotFound",
        ),
    ] {
        assert_eq!(
            call(tool, arguments.clone())
                .await
                .expect_err("refused")
                .code,
            code,
            "{tool} {arguments}"
        );
    }

    // A split that leaves less than a millionth of a share collapses the position.
    call(
        "add_asset",
        json!({ "name": "Tiny", "reference": "TINY", "currency": "EUR", "kind": "custom" }),
    )
    .await
    .expect("added");
    call(
        "record_purchase",
        json!({ "account": "PEA", "asset": "TINY", "quantity": "0.000001", "price": 1, "date": "2026-02-01" }),
    )
    .await
    .expect("bought a millionth");
    assert_eq!(
        call(
            "record_split",
            json!({ "account": "PEA", "asset": "TINY", "new": 1, "old": 1000, "date": "2026-03-01" }),
        )
        .await
        .expect_err("refused")
        .code,
        "SplitCollapsesPosition"
    );

    // A sign and spaces around the digits are read; no price is recorded with the split.
    let split = call(
        "record_split",
        json!({ "account": "PEA", "asset": "CW8", "new": " +2 ", "old": "1", "date": "2026-03-01" }),
    )
    .await
    .expect("split");
    assert_eq!(split["transaction"]["quantity"], "2");
    for asset in bench.assets.get_non_cash_assets().await.expect("assets") {
        assert!(bench
            .assets
            .get_asset_prices(&asset.id)
            .await
            .expect("prices")
            .is_empty());
    }

    // All 20 sold, 5 bought again: a split of a half before the sale leaves it oversold,
    // and one while nothing was held splits a closed position.
    for (tool, arguments) in [
        (
            "record_sale",
            json!({ "account": "PEA", "asset": "CW8", "quantity": 20, "price": 60, "date": "2026-05-01" }),
        ),
        (
            "record_purchase",
            json!({ "account": "PEA", "asset": "CW8", "quantity": 5, "price": 60, "date": "2026-07-01" }),
        ),
    ] {
        call(tool, arguments).await.expect("recorded");
    }
    for (arguments, code) in [
        (
            json!({ "account": "PEA", "asset": "CW8", "new": 1, "old": 2, "date": "2026-04-01" }),
            "CascadingOversell",
        ),
        (
            json!({ "account": "PEA", "asset": "CW8", "new": 2, "old": 1, "date": "2026-06-01" }),
            "ClosedPosition",
        ),
    ] {
        assert_eq!(
            call("record_split", arguments.clone())
                .await
                .expect_err("refused")
                .code,
            code,
            "{arguments}"
        );
    }

    // Removed with the session's recordings, the split with them.
    let removal = bench
        .correction
        .remove_recorded_in_session(&granted.key)
        .await
        .expect("removed");
    assert_eq!((removal.removed, removal.kept), (5, 0));
    assert!(bench
        .accounts
        .get_transaction_by_id(&recorded_id(&split))
        .await
        .expect("read")
        .is_none());
}

// AGT-084 — the session counts every transaction it recorded, whatever became of it: a
// cancelling lowers what still exists, never what was recorded.
#[tokio::test]
async fn agt_084_the_session_counts_every_transaction_it_recorded() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    let deposit = json!({ "account": "PEA", "amount": 10, "date": "2026-02-01" });
    let first = bench
        .tools
        .call(&granted, "record_deposit", &deposit)
        .await
        .expect("recorded");
    bench
        .tools
        .call(
            &granted,
            "cancel_recording",
            &json!({ "transaction": recorded_id(&first) }),
        )
        .await
        .expect("cancelled");
    bench
        .tools
        .call(&granted, "record_deposit", &deposit)
        .await
        .expect("recorded again");
    // A price and a refused recording are no transaction recorded.
    bench
        .tools
        .call(
            &granted,
            "record_price",
            &json!({ "asset": "CW8", "price": 500, "date": "2026-02-01" }),
        )
        .await
        .expect("priced");
    bench
        .tools
        .call(
            &granted,
            "record_deposit",
            &json!({ "account": "PEA", "amount": 0 }),
        )
        .await
        .expect_err("refused");

    let told = bench.connections.sessions().remove(0);
    assert_eq!((told.transactions_recorded, told.recordings), (2, 1));
}

/// An agent client speaking to the bridge as it goes: what it writes reaches the bridge at
/// once, and what the bridge answers is read line by line.
pub(super) struct LiveClient {
    writing: tokio::io::DuplexStream,
    reading: tokio::io::BufReader<tokio::io::DuplexStream>,
    served: tokio::task::JoinHandle<std::io::Result<()>>,
}

impl LiveClient {
    pub(super) fn start(data_dir: &Path) -> Self {
        let (writing, input) = tokio::io::duplex(64 * 1024);
        let (output, reading) = tokio::io::duplex(64 * 1024);
        let connector = reaching(data_dir);
        let served = tokio::spawn(async move { bridge::serve(input, output, connector).await });
        Self {
            writing,
            reading: tokio::io::BufReader::new(reading),
            served,
        }
    }

    pub(super) async fn say(&mut self, message: Value) {
        use tokio::io::AsyncWriteExt;
        let mut line = message.to_string();
        line.push('\n');
        self.writing.write_all(line.as_bytes()).await.expect("said");
    }

    pub(super) async fn heard(&mut self) -> Value {
        use tokio::io::AsyncBufReadExt;
        let mut line = String::new();
        tokio::time::timeout(Duration::from_secs(5), self.reading.read_line(&mut line))
            .await
            .expect("an answer in time")
            .expect("read");
        serde_json::from_str(&line).expect("json")
    }
}

fn cancelled(id: u32) -> Value {
    json!({ "jsonrpc": "2.0", "method": "notifications/cancelled",
        "params": { "requestId": id, "reason": "the user gave up" } })
}

async fn until(what: &str, mut holds: impl FnMut() -> bool) {
    for _ in 0..400 {
        if holds() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("{what} did not happen");
}

// AGT-085 — a call the agent client cancels while its connection waits for the owner
// withdraws the request: the dialog leaves the window, and the call is not answered.
#[tokio::test]
async fn agt_085_a_cancelled_call_withdraws_its_connection_request() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let gate = application(data_dir.path()).await;
    gate.allow(true).expect("allowed");
    let mut client = LiveClient::start(data_dir.path());
    client
        .say(json!({ "jsonrpc": "2.0", "id": 0, "method": "initialize",
            "params": { "clientInfo": { "name": "claude-code" } } }))
        .await;
    client.heard().await;
    client
        .say(serde_json::from_str(&call(1, "list_accounts", json!({}))).expect("json"))
        .await;
    until("the request", || !gate.connections().requests().is_empty()).await;

    client.say(cancelled(1)).await;
    until("the withdrawal", || {
        gate.connections().requests().is_empty()
    })
    .await;

    // The client goes on: a ping is answered, and the cancelled call never is.
    client
        .say(json!({ "jsonrpc": "2.0", "id": 2, "method": "ping" }))
        .await;
    assert_eq!(client.heard().await["id"], 2);
    assert!(gate.connections().sessions().is_empty());
    drop(client.writing);
    client.served.await.expect("served").expect("ended");
}

// AGT-085 — a cancel for a call of a session already allowed changes nothing of it: the
// call is answered, and the session stays.
#[tokio::test]
async fn agt_085_a_cancel_in_an_allowed_session_changes_nothing() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let gate = application(data_dir.path()).await;
    gate.allow(true).expect("allowed");
    let owner = owner_answers(&gate, true);
    let mut client = LiveClient::start(data_dir.path());
    client
        .say(json!({ "jsonrpc": "2.0", "id": 0, "method": "initialize",
            "params": { "clientInfo": { "name": "claude-code" } } }))
        .await;
    client.heard().await;
    client
        .say(serde_json::from_str(&call(1, "list_accounts", json!({}))).expect("json"))
        .await;
    assert_eq!(client.heard().await["id"], 1);
    owner.await.expect("owner");

    client
        .say(serde_json::from_str(&call(2, "list_assets", json!({}))).expect("json"))
        .await;
    client.say(cancelled(2)).await;
    let answered = client.heard().await;
    assert_eq!(answered["id"], 2);
    assert_eq!(answered["result"]["isError"], false);
    assert_eq!(gate.connections().sessions().len(), 1);
}

// AGT-082 / AGT-086 — an agent that goes away while its removal request waits withdraws it.
#[tokio::test]
async fn agt_086_an_agent_that_goes_away_withdraws_its_removal_request() {
    use crate::context::account::JournalFilter;

    let data_dir = tempfile::tempdir().expect("tempdir");
    let (gate, accounts) = application_with_accounts(data_dir.path()).await;
    gate.allow(true).expect("allowed");
    let owner = owner_answers(&gate, true);
    let account = accounts.get_all().await.expect("accounts").remove(0);
    let deposit = accounts
        .get_account_journal(&account.id, &JournalFilter::default())
        .await
        .expect("journal")
        .rows
        .remove(0)
        .transaction;
    let mut client = LiveClient::start(data_dir.path());
    client
        .say(json!({ "jsonrpc": "2.0", "id": 0, "method": "initialize",
            "params": { "clientInfo": { "name": "claude-code" } } }))
        .await;
    client.heard().await;
    client
        .say(
            serde_json::from_str(&call(
                1,
                "request_removal",
                json!({ "transaction": deposit.id }),
            ))
            .expect("json"),
        )
        .await;
    owner.await.expect("owner");
    until("the removal request", || {
        !gate.connections().removals().is_empty()
    })
    .await;

    drop(client.writing);
    until("the withdrawal", || {
        gate.connections().removals().is_empty()
    })
    .await;
    until("the session's end", || {
        gate.connections().sessions().is_empty()
    })
    .await;
}

// AGT-085 — a line the client writes in part while a call waits holds nothing back: the
// call is answered, and the line is read whole once its end comes.
#[tokio::test]
async fn agt_085_a_line_written_in_part_holds_nothing_back() {
    use tokio::io::AsyncWriteExt;

    let data_dir = tempfile::tempdir().expect("tempdir");
    let gate = application(data_dir.path()).await;
    gate.allow(true).expect("allowed");
    let mut client = LiveClient::start(data_dir.path());
    client
        .say(json!({ "jsonrpc": "2.0", "id": 0, "method": "initialize",
            "params": { "clientInfo": { "name": "claude-code" } } }))
        .await;
    client.heard().await;
    client
        .say(serde_json::from_str(&call(1, "list_accounts", json!({}))).expect("json"))
        .await;
    until("the request", || !gate.connections().requests().is_empty()).await;

    client
        .writing
        .write_all(br#"{"jsonrpc":"2.0","id":5,"me"#)
        .await
        .expect("half a line");
    owner_answers(&gate, true).await.expect("owner");
    assert_eq!(client.heard().await["id"], 1);

    client
        .writing
        .write_all(b"thod\":\"ping\"}\n")
        .await
        .expect("the rest");
    assert_eq!(client.heard().await["id"], 5);
}

/// The owner answers the next change request of `connections`.
pub(super) async fn change_waiting(
    connections: &AgentConnections,
) -> super::requests::ChangeRequest {
    for _ in 0..400 {
        if let Some(request) = connections.changes().into_iter().next() {
            return request;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("no change request arrived");
}

/// The deposit the workbench seeds, as the owner typed it.
async fn typed_deposit(bench: &Workbench) -> crate::context::account::Transaction {
    let account = bench.accounts.get_all().await.expect("accounts").remove(0);
    let id = bench
        .accounts
        .get_account_journal(
            &account.id,
            &crate::context::account::JournalFilter::default(),
        )
        .await
        .expect("journal")
        .rows
        .remove(0)
        .transaction
        .id;
    bench
        .accounts
        .get_transaction_by_id(&id)
        .await
        .expect("read")
        .expect("the deposit")
}

// AGT-087 / AGT-088 / AGT-082 — an agent asks to change a transaction the owner typed: the
// window is shown it as it is and as it would become, a refusal gives the agent nothing and
// changes nothing, the next ask is asked again, and a yes changes it through the window's
// correction.
#[tokio::test]
async fn agt_087_an_agent_asks_and_the_owner_answers_each_change() {
    use super::gate::{answer_change, AnswerRefused};
    use super::requests::ShownValue;

    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = Arc::new(workbench(data_dir.path()).await);
    let granted = session(&bench.connections).await;
    let deposit = typed_deposit(&bench).await;
    let ask = |granted: super::sessions::Granted| {
        let bench = Arc::clone(&bench);
        let id = deposit.id.clone();
        tokio::spawn(async move {
            bench
                .tools
                .call(
                    &granted,
                    "request_change",
                    &json!({ "transaction": id, "amount": "4500", "date": "2026-01-03" }),
                )
                .await
        })
    };

    // Asked, and shown as it is and as it would become; the call waits.
    let asked = ask(granted.clone());
    let request = change_waiting(&bench.connections).await;
    assert_eq!(request.client, "claude-code");
    assert_eq!(request.session, granted.session_id);
    assert_eq!(request.transaction.id, deposit.id);
    assert_eq!(request.transaction.date, day("2026-01-02"));
    assert_eq!(request.transaction.amount, 5_000 * M);
    assert_eq!(request.becomes.id, deposit.id);
    assert_eq!(request.becomes.date, day("2026-01-03"));
    assert_eq!(request.becomes.amount, 4_500 * M);
    assert_eq!(request.becomes.account, "PEA");
    // A deposit holds its amount as its quantity too.
    assert_eq!(
        request.moved,
        vec![ShownValue::Date, ShownValue::Quantity, ShownValue::Amount]
    );
    assert!(!asked.is_finished());

    // Refused: the agent is given nothing, and nothing is changed.
    answer_change(&bench.connections, &bench.correction, request.id, false)
        .await
        .expect("answered");
    let refused = asked.await.expect("asked").expect_err("refused");
    assert_eq!(refused.code, "ChangeRefused");
    assert!(bench.connections.changes().is_empty());
    let stored = bench
        .accounts
        .get_transaction_by_id(&deposit.id)
        .await
        .expect("read")
        .expect("kept");
    assert_eq!(stored.total_amount, 5_000 * M);
    assert_eq!(
        answer_change(&bench.connections, &bench.correction, request.id, true).await,
        Err(AnswerRefused::Gone)
    );

    // Nothing of the refusal is kept: the same change is asked again, and made.
    let asked = ask(granted.clone());
    let request = change_waiting(&bench.connections).await;
    answer_change(&bench.connections, &bench.correction, request.id, true)
        .await
        .expect("changed");
    let changed = asked.await.expect("asked").expect("changed");
    assert_eq!(changed["status"], "changed");
    assert_eq!(changed["transaction"]["id"], json!(deposit.id));
    let stored = bench
        .accounts
        .get_transaction_by_id(&deposit.id)
        .await
        .expect("read")
        .expect("kept");
    assert_eq!(stored.date, day("2026-01-03"));
    assert_eq!(stored.total_amount, 4_500 * M);

    // A transaction an agent recorded is not asked about.
    let of_the_agent = recorded_id(
        &bench
            .tools
            .call(
                &granted,
                "record_deposit",
                &json!({ "account": "PEA", "amount": 10, "date": "2026-01-04" }),
            )
            .await
            .expect("recorded"),
    );
    let refused = bench
        .tools
        .call(
            &granted,
            "request_change",
            &json!({ "transaction": of_the_agent, "amount": 11 }),
        )
        .await
        .expect_err("refused");
    assert_eq!(refused.code, "NotTypedByOwner");
    assert!(bench.connections.changes().is_empty());
}

// AGT-087 — what is refused before anything is asked: the arguments, the arguments a type
// does not take, and what the window's correction refuses, checked with nothing written.
#[tokio::test]
async fn agt_087_a_change_is_refused_before_asking() {
    use crate::use_cases::transaction::trade::{Target, Trade, TradeAmount, TradeAsked};

    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = Arc::new(workbench(data_dir.path()).await);
    let granted = session(&bench.connections).await;
    let deposit = typed_deposit(&bench).await;
    let target = |date: &str, quantity: i64| Target {
        account: "PEA".to_string(),
        asset: "CW8".to_string(),
        date: Some(day(date)),
        quantity: quantity * 100,
    };
    let opened = record_trade(
        &bench,
        TradeAsked::Open {
            target: target("2026-01-05", 10 * M),
            total_cost: 4_000 * M,
            rate: None,
        },
        day("2026-10-17"),
    )
    .await
    .expect("opened");
    record_trade(
        &bench,
        TradeAsked::Sell(Trade {
            target: target("2026-03-01", 8 * M),
            amount: TradeAmount::Price(500 * M),
            fees: 0,
            rate: Some(M),
            note: None,
        }),
        day("2026-10-17"),
    )
    .await
    .expect("sold");
    let opening = opened.transaction.id.clone();
    for (arguments, code) in [
        (json!({ "amount": 1 }), "MissingArgument"),
        (json!({ "transaction": deposit.id }), "MissingArgument"),
        (
            json!({ "transaction": "no-such-transaction", "amount": 1 }),
            "TransactionNotFound",
        ),
        (
            json!({ "transaction": deposit.id, "price": 1 }),
            "InvalidArguments",
        ),
        (
            json!({ "transaction": opening, "price": 1, "total": 2 }),
            "InvalidArguments",
        ),
        (
            json!({ "transaction": opening, "fees": 1 }),
            "InvalidArguments",
        ),
        (
            json!({ "transaction": deposit.id, "amount": "1,5" }),
            "InvalidFigure",
        ),
        (
            json!({ "transaction": deposit.id, "date": "yesterday" }),
            "InvalidDate",
        ),
        // What would leave the transaction as it stands changes nothing.
        (
            json!({ "transaction": deposit.id, "amount": 5000, "date": "2026-01-02" }),
            "MissingArgument",
        ),
        // A split's ratio takes both its parts.
        (
            json!({ "transaction": opening, "new": 2 }),
            "InvalidArguments",
        ),
        // The sale of 8 depends on the 10 opened: 5 would oversell it.
        (
            json!({ "transaction": opening, "quantity": 5 }),
            "CascadingOversell",
        ),
    ] {
        let refused = bench
            .tools
            .call(&granted, "request_change", &arguments)
            .await
            .expect_err("refused");
        assert_eq!(refused.code, code, "{arguments}");
    }
    assert!(bench.connections.changes().is_empty(), "nothing was asked");
    let stored = bench
        .accounts
        .get_transaction_by_id(&opening)
        .await
        .expect("read")
        .expect("kept");
    assert_eq!(stored.quantity, 1_000 * M, "nothing was written");
}

// AGT-087 — a split is changed by its ratio, a purchase's total follows its unit price when
// its quantity changes, as the window's correction makes them.
#[tokio::test]
async fn agt_087_each_type_takes_what_its_correction_takes() {
    use super::gate::answer_change;
    use crate::use_cases::transaction::trade::{Target, Trade, TradeAmount, TradeAsked};

    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = Arc::new(workbench(data_dir.path()).await);
    let granted = session(&bench.connections).await;
    let target = |date: &str, quantity: i64| Target {
        account: "PEA".to_string(),
        asset: "CW8".to_string(),
        date: Some(day(date)),
        quantity: quantity * 100,
    };
    let bought = record_trade(
        &bench,
        TradeAsked::Buy(Trade {
            target: target("2026-01-05", 4 * M),
            amount: TradeAmount::Price(100 * M),
            fees: 0,
            rate: Some(M),
            note: None,
        }),
        day("2026-10-17"),
    )
    .await
    .expect("bought");
    let split = bench
        .splits
        .record_split(
            &bought.transaction.account_id,
            bought.transaction.asset_id.clone(),
            entered("2026-02-01"),
            2 * M,
            None,
        )
        .await
        .expect("split");
    let ask = |arguments: Value| {
        let bench = Arc::clone(&bench);
        let granted = granted.clone();
        tokio::spawn(async move {
            bench
                .tools
                .call(&granted, "request_change", &arguments)
                .await
        })
    };

    let asked = ask(json!({ "transaction": split.id, "new": 3, "old": 1 }));
    let request = change_waiting(&bench.connections).await;
    assert_eq!(request.transaction.quantity, "2");
    assert_eq!(request.becomes.quantity, "3");
    answer_change(&bench.connections, &bench.correction, request.id, false)
        .await
        .expect("answered");
    asked.await.expect("asked").expect_err("refused");

    let refused = bench
        .tools
        .call(
            &granted,
            "request_change",
            &json!({ "transaction": split.id, "new": 3 }),
        )
        .await
        .expect_err("refused");
    assert_eq!(refused.code, "InvalidArguments");

    let asked = ask(json!({ "transaction": bought.transaction.id, "quantity": 5 }));
    let request = change_waiting(&bench.connections).await;
    assert_eq!(request.transaction.amount, 400 * M);
    assert_eq!(request.becomes.quantity, "5");
    assert_eq!(request.becomes.amount, 500 * M);
    answer_change(&bench.connections, &bench.correction, request.id, true)
        .await
        .expect("changed");
    asked.await.expect("asked").expect("changed");
}

// AGT-088 — a transaction that changed while its request waited is not changed; a session
// that ends withdraws its request (AGT-082); removal and change requests share one order.
#[tokio::test]
async fn agt_088_a_change_answers_what_was_shown_and_requests_share_one_order() {
    use super::gate::{answer_change, AnswerRefused};

    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = Arc::new(workbench(data_dir.path()).await);
    let granted = session(&bench.connections).await;
    let deposit = typed_deposit(&bench).await;
    let ask = |granted: super::sessions::Granted| {
        let bench = Arc::clone(&bench);
        let id = deposit.id.clone();
        tokio::spawn(async move {
            bench
                .tools
                .call(
                    &granted,
                    "request_change",
                    &json!({ "transaction": id, "amount": 4000 }),
                )
                .await
        })
    };

    let asked = ask(granted.clone());
    let request = change_waiting(&bench.connections).await;
    bench
        .correction
        .correct_transaction(
            &deposit.account_id,
            &deposit.id,
            CorrectionFields {
                date: EntryDate::on_the_day(deposit.date),
                quantity: 4_800 * M,
                unit_price: deposit.unit_price,
                currency: None,
                exchange_rate: Some(deposit.exchange_rate),
                fees: deposit.fees,
                total: None,
                note: None,
            },
        )
        .await
        .expect("corrected in the journal");
    assert_eq!(
        answer_change(&bench.connections, &bench.correction, request.id, true).await,
        Err(AnswerRefused::NotDone {
            reason: "TransactionChanged".to_string()
        })
    );
    assert_eq!(
        asked.await.expect("asked").expect_err("changed").code,
        "TransactionChanged"
    );
    let stored = bench
        .accounts
        .get_transaction_by_id(&deposit.id)
        .await
        .expect("read")
        .expect("kept");
    assert_eq!(stored.total_amount, 4_800 * M);

    // A note the owner typed meanwhile is not overwritten either: the transaction is
    // checked in full, its note, fees, rate and price included.
    let asked = ask(granted.clone());
    let request = change_waiting(&bench.connections).await;
    bench
        .correction
        .correct_transaction(
            &deposit.account_id,
            &deposit.id,
            CorrectionFields {
                date: EntryDate::on_the_day(deposit.date),
                quantity: 4_800 * M,
                unit_price: deposit.unit_price,
                currency: None,
                exchange_rate: Some(deposit.exchange_rate),
                fees: deposit.fees,
                total: None,
                note: Some("typed meanwhile".to_string()),
            },
        )
        .await
        .expect("noted in the journal");
    assert_eq!(
        answer_change(&bench.connections, &bench.correction, request.id, true).await,
        Err(AnswerRefused::NotDone {
            reason: "TransactionChanged".to_string()
        })
    );
    assert_eq!(
        asked.await.expect("asked").expect_err("changed").code,
        "TransactionChanged"
    );

    // One order: a removal asked by another session after this change comes after it.
    let asked = ask(granted.clone());
    let change = change_waiting(&bench.connections).await;
    let other = session(&bench.connections).await;
    let tools = Arc::clone(&bench);
    let id = deposit.id.clone();
    let removal_asked = tokio::spawn(async move {
        tools
            .tools
            .call(&other, "request_removal", &json!({ "transaction": id }))
            .await
    });
    let removal = removal_waiting(&bench.connections).await;
    assert!(change.id < removal.id);

    // The session ends: its change request is withdrawn and its call refused.
    assert!(bench.connections.end(granted.session_id));
    assert_eq!(
        asked.await.expect("asked").expect_err("withdrawn").code,
        "ChangeRefused"
    );
    assert!(bench.connections.changes().is_empty());
    bench.connections.end_all();
    assert_eq!(
        removal_asked
            .await
            .expect("asked")
            .expect_err("withdrawn")
            .code,
        "RemovalRefused"
    );
}

// AGT-070 / AGT-071 / AGT-080 / AGT-081 — a portfolio that cannot be read is refused with
// `DatabaseError`: a listing, a price, a removal asked, and the owner's yes to one waiting.
#[tokio::test]
async fn agt_080_a_portfolio_that_cannot_be_read_is_a_database_error() {
    use super::gate::{answer_removal, AnswerRefused};

    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = Arc::new(workbench(data_dir.path()).await);
    let granted = session(&bench.connections).await;
    let deposit = typed_deposit(&bench).await;

    let tools = Arc::clone(&bench);
    let waiting_granted = granted.clone();
    let id = deposit.id.clone();
    let asked = tokio::spawn(async move {
        tools
            .tools
            .call(
                &waiting_granted,
                "request_removal",
                &json!({ "transaction": id }),
            )
            .await
    });
    let request = removal_waiting(&bench.connections).await;

    for table in ["transactions", "asset_prices", "currency_rates"] {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "ALTER TABLE {table} RENAME TO {table}_unreadable"
        )))
        .execute(&bench.pool)
        .await
        .expect("made unreadable");
    }

    assert_eq!(
        answer_removal(&bench.connections, &bench.correction, request.id, true).await,
        Err(AnswerRefused::Unreadable)
    );
    assert_eq!(
        asked.await.expect("asked").expect_err("unreadable").code,
        "DatabaseError"
    );
    for (tool, arguments) in [
        ("list_transactions", json!({ "account": "PEA" })),
        ("get_price", json!({ "asset": "CW8", "date": "2026-01-02" })),
        ("list_prices", json!({ "asset": "CW8" })),
        // AGT-103 / AGT-105 (#887) — a rate read that fails.
        ("get_rate", json!({ "from": "USD", "to": "EUR" })),
        ("list_rates", json!({ "from": "USD", "to": "EUR" })),
        ("request_removal", json!({ "transaction": deposit.id })),
    ] {
        let refused = bench
            .tools
            .call(&granted, tool, &arguments)
            .await
            .expect_err("unreadable");
        assert_eq!(refused.code, "DatabaseError", "{tool}");
    }
}

// AGT-080 / AGT-081 — a removal request takes no place of the session's limit: a session at
// its limit still asks; two sessions may ask for one transaction, and once it is removed the
// other's yes finds it no more; a split's quantity is shown as its factor.
#[tokio::test]
async fn agt_080_two_sessions_ask_for_one_transaction_outside_the_limit() {
    use super::gate::{answer_removal, AnswerRefused};
    use super::sessions::MAX_RECORDINGS;
    use crate::use_cases::transaction::trade::{Target, TradeAsked};

    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = Arc::new(workbench(data_dir.path()).await);
    let first = session(&bench.connections).await;
    let second = session(&bench.connections).await;
    for _ in 0..MAX_RECORDINGS {
        first.count_recording();
    }
    let opened = record_trade(
        &bench,
        TradeAsked::Open {
            target: Target {
                account: "PEA".to_string(),
                asset: "CW8".to_string(),
                date: Some(day("2026-01-05")),
                quantity: 10 * 100 * M,
            },
            total_cost: 4_000 * M,
            rate: None,
        },
        day("2026-10-17"),
    )
    .await
    .expect("opened");
    let split = bench
        .splits
        .record_split(
            &opened.transaction.account_id,
            opened.transaction.asset_id.clone(),
            entered("2026-02-01"),
            3 * M,
            None,
        )
        .await
        .expect("split");
    let ask = |granted: super::sessions::Granted| {
        let bench = Arc::clone(&bench);
        let id = split.id.clone();
        tokio::spawn(async move {
            bench
                .tools
                .call(&granted, "request_removal", &json!({ "transaction": id }))
                .await
        })
    };

    let by_first = ask(first.clone());
    removal_waiting(&bench.connections).await;
    let by_second = ask(second.clone());
    until("two removal requests", || {
        bench.connections.removals().len() == 2
    })
    .await;
    let requests = bench.connections.removals();
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[0].session, first.session_id);
    assert_eq!(requests[0].transaction.quantity, "3", "a split's factor");

    answer_removal(&bench.connections, &bench.correction, requests[0].id, true)
        .await
        .expect("removed");
    by_first.await.expect("asked").expect("removed");
    assert_eq!(
        answer_removal(&bench.connections, &bench.correction, requests[1].id, true).await,
        Err(AnswerRefused::NotDone {
            reason: "TransactionNotFound".to_string()
        })
    );
    assert_eq!(
        by_second.await.expect("asked").expect_err("gone").code,
        "TransactionNotFound"
    );
}

// AGT-052 — a recording the owner deletes in the journal is not told at once: the session's
// next write tells what is left.
#[tokio::test]
async fn agt_052_a_deletion_in_the_journal_is_told_at_the_next_write() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    let call = |tool: &'static str, arguments: Value| {
        let (tools, granted) = (&bench.tools, &granted);
        async move { tools.call(granted, tool, &arguments).await }
    };

    let first = recorded_id(
        &call(
            "record_deposit",
            json!({ "account": "PEA", "amount": 10, "date": "2026-02-01" }),
        )
        .await
        .expect("recorded"),
    );
    let deleted = bench
        .accounts
        .get_transaction_by_id(&first)
        .await
        .expect("read")
        .expect("recorded");
    bench
        .correction
        .cancel_transaction(&deleted.account_id, &deleted.id)
        .await
        .expect("deleted in the journal");
    assert_eq!(
        bench.connections.sessions().remove(0).recordings,
        1,
        "not told yet"
    );

    call(
        "record_deposit",
        json!({ "account": "PEA", "amount": 20, "date": "2026-02-02" }),
    )
    .await
    .expect("recorded");
    let told = bench.connections.sessions().remove(0);
    assert_eq!(told.recordings, 1);
    assert_eq!(
        told.last_recording.expect("a last recording").date,
        "2026-02-02"
    );
}

/// A live client that said hello and whose first call waits for the owner's answer.
async fn waiting_for_the_owner(data_dir: &Path, gate: &Arc<AgentGate>) -> LiveClient {
    let mut client = LiveClient::start(data_dir);
    client
        .say(json!({ "jsonrpc": "2.0", "id": 0, "method": "initialize",
            "params": { "clientInfo": { "name": "claude-code" } } }))
        .await;
    client.heard().await;
    client
        .say(serde_json::from_str(&call(1, "list_accounts", json!({}))).expect("json"))
        .await;
    until("the connection request", || {
        !gate.connections().requests().is_empty()
    })
    .await;
    client
}

// AGT-085 — a cancel naming no call being answered is ignored: the connection request
// still waits, and the call is answered once the owner allows.
#[tokio::test]
async fn agt_085_a_cancel_naming_no_call_is_ignored() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let gate = application(data_dir.path()).await;
    gate.allow(true).expect("allowed");
    let mut client = waiting_for_the_owner(data_dir.path(), &gate).await;

    client.say(cancelled(99)).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(gate.connections().requests().len(), 1, "still waiting");

    owner_answers(&gate, true).await.expect("owner");
    let answered = client.heard().await;
    assert_eq!(answered["id"], 1);
    assert_eq!(answered["result"]["isError"], false);
}

// AGT-085 — past 64 lines sent while a call waits, the bridge stops reading the agent: a
// cancel sent after them is not read, so the connection request still waits; it is read
// once the call is answered.
#[tokio::test]
async fn agt_085_the_bridge_stops_reading_after_64_waiting_lines() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let gate = application(data_dir.path()).await;
    gate.allow(true).expect("allowed");
    let mut client = waiting_for_the_owner(data_dir.path(), &gate).await;

    for _ in 0..64 {
        client
            .say(json!({ "jsonrpc": "2.0", "method": "notifications/progress" }))
            .await;
    }
    client.say(cancelled(1)).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(
        gate.connections().requests().len(),
        1,
        "the cancel past the 64 lines was not read"
    );

    owner_answers(&gate, true).await.expect("owner");
    assert_eq!(client.heard().await["id"], 1);
}

// AGT-085 — up to 64 lines are read while a call waits: a cancel that is the 64th is read,
// and withdraws the connection request.
#[tokio::test]
async fn agt_085_the_64th_waiting_line_is_still_read() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let gate = application(data_dir.path()).await;
    gate.allow(true).expect("allowed");
    let mut client = waiting_for_the_owner(data_dir.path(), &gate).await;

    for _ in 0..63 {
        client
            .say(json!({ "jsonrpc": "2.0", "method": "notifications/progress" }))
            .await;
    }
    client.say(cancelled(1)).await;
    until("the withdrawal", || {
        gate.connections().requests().is_empty()
    })
    .await;
}

// AGT-085 — once granted, a cancel of a call whose removal request waits on the owner
// changes nothing: the request still waits, and the call is answered with the owner's
// refusal.
#[tokio::test]
async fn agt_085_a_cancel_while_a_removal_request_waits_changes_nothing() {
    use super::requests::RemovalAnswer;
    use crate::context::account::JournalFilter;

    let data_dir = tempfile::tempdir().expect("tempdir");
    let (gate, accounts) = application_with_accounts(data_dir.path()).await;
    gate.allow(true).expect("allowed");
    let owner = owner_answers(&gate, true);
    let account = accounts.get_all().await.expect("accounts").remove(0);
    let deposit = accounts
        .get_account_journal(&account.id, &JournalFilter::default())
        .await
        .expect("journal")
        .rows
        .remove(0)
        .transaction;
    let mut client = LiveClient::start(data_dir.path());
    client
        .say(json!({ "jsonrpc": "2.0", "id": 0, "method": "initialize",
            "params": { "clientInfo": { "name": "claude-code" } } }))
        .await;
    client.heard().await;
    client
        .say(
            serde_json::from_str(&call(
                1,
                "request_removal",
                json!({ "transaction": deposit.id }),
            ))
            .expect("json"),
        )
        .await;
    owner.await.expect("owner");
    until("the removal request", || {
        !gate.connections().removals().is_empty()
    })
    .await;

    client.say(cancelled(1)).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    let waiting = gate.connections().removals();
    assert_eq!(waiting.len(), 1, "the cancel changed nothing");

    gate.connections()
        .take_removal(waiting[0].id)
        .expect("waiting")
        .tell(RemovalAnswer::Refused);
    let answered = client.heard().await;
    assert_eq!(answered["id"], 1);
    assert_eq!(answered["result"]["isError"], true);
    assert!(answered["result"]["content"][0]["text"]
        .as_str()
        .is_some_and(|text| text.contains("did not remove")));
    assert_eq!(gate.connections().sessions().len(), 1);
}

/// A live client in a session the owner allowed, its first call answered.
async fn allowed_client(data_dir: &Path, gate: &Arc<AgentGate>) -> LiveClient {
    let owner = owner_answers(gate, true);
    let mut client = LiveClient::start(data_dir);
    client
        .say(json!({ "jsonrpc": "2.0", "id": 0, "method": "initialize",
            "params": { "clientInfo": { "name": "claude-code" } } }))
        .await;
    client.heard().await;
    client
        .say(serde_json::from_str(&call(1, "list_accounts", json!({}))).expect("json"))
        .await;
    assert_eq!(client.heard().await["id"], 1);
    owner.await.expect("owner");
    client
}

/// The window's events until `wanted` of them are `TransactionUpdated`.
async fn transactions_told(window: &mut EventReceiver, wanted: usize) -> Vec<Event> {
    let mut told = Vec::new();
    for _ in 0..400 {
        told.extend(window.drain());
        if told
            .iter()
            .filter(|event| **event == Event::TransactionUpdated)
            .count()
            >= wanted
        {
            return told;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("the window was told {told:?}");
}

// AGT-036 / AGT-081 — the owner's removal of a transaction an agent asked about publishes
// `TransactionUpdated`.
#[tokio::test]
async fn agt_036_the_owners_removal_reaches_the_window() {
    use super::gate::answer_removal;

    let data_dir = tempfile::tempdir().expect("tempdir");
    let mut on_bus = owner_on_bus(data_dir.path()).await;
    on_bus.gate.allow(true).expect("allowed");
    let typed: String = sqlx::query_scalar("SELECT id FROM transactions LIMIT 1")
        .fetch_one(&on_bus.pool)
        .await
        .expect("the seeded deposit");

    // The owner's removal on an agent's request.
    let mut client = allowed_client(data_dir.path(), &on_bus.gate).await;
    on_bus.window.drain();
    client
        .say(
            serde_json::from_str(&call(2, "request_removal", json!({ "transaction": typed })))
                .expect("json"),
        )
        .await;
    until("the removal request", || {
        !on_bus.gate.connections().removals().is_empty()
    })
    .await;
    let request = on_bus.gate.connections().removals().remove(0);
    assert!(
        !on_bus.window.drain().contains(&Event::TransactionUpdated),
        "nothing is told before the owner's answer"
    );
    answer_removal(
        on_bus.gate.connections(),
        &on_bus.correction,
        request.id,
        true,
    )
    .await
    .expect("removed");
    assert_eq!(client.heard().await["id"], 2);
    transactions_told(&mut on_bus.window, 1).await;
}

/// What a write would change: the rows of every table a recording, a holding or an asset
/// seeded touches.
pub(super) async fn written_rows(bench: &Workbench) -> Vec<i64> {
    let mut sizes = Vec::new();
    for table in ["transactions", "holdings", "assets", "agent_recordings"] {
        let rows: i64 =
            sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT COUNT(*) FROM {table}")))
                .fetch_one(&bench.pool)
                .await
                .expect("counted");
        sizes.push(rows);
    }
    sizes
}

// AGT-072 — a preview of each of the four recordings writes nothing and answers the
// transaction as it would be recorded, and the account on the evening of its date without
// it and with it.
#[tokio::test]
async fn agt_072_a_preview_changes_nothing_and_shows_the_account_before_and_after() {
    use crate::use_cases::transaction::trade::{Target, Trade, TradeAmount, TradeAsked};

    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    let preview = |tool: &'static str, arguments: Value| {
        let (tools, granted) = (&bench.tools, &granted);
        async move {
            tools
                .call(
                    granted,
                    "preview_recording",
                    &json!({ "tool": tool, "arguments": arguments }),
                )
                .await
        }
    };
    let written = written_rows(&bench).await;

    let bought = preview(
        "record_purchase",
        json!({ "account": "PEA", "asset": "CW8", "quantity": 2, "price": 100, "date": "2026-02-01" }),
    )
    .await
    .expect("previewed");
    assert_eq!(bought["status"], "previewed");
    assert_eq!(bought["transaction"]["transaction_type"], "Purchase");
    assert_eq!(bought["transaction"]["total_amount"], "200");
    assert_eq!(bought["transaction"]["id"], Value::Null);
    assert_eq!(bought["account"], "PEA");
    assert_eq!(bought["currency"], "EUR");
    assert_eq!(bought["date"], "2026-02-01");
    assert_eq!(bought["before"]["cash"], "5000");
    assert_eq!(bought["before"]["holdings"], json!([]));
    assert_eq!(bought["after"]["cash"], "4800");
    assert_eq!(
        bought["after"]["holdings"],
        json!([{ "asset": "CW8", "name": "Amundi MSCI World", "quantity": "2", "average_price": "100" }])
    );

    let opened = preview(
        "record_opening_balance",
        json!({ "account": "PEA", "asset": "CW8", "quantity": 10, "total_cost": 4000, "date": "2026-01-05" }),
    )
    .await
    .expect("previewed");
    assert_eq!(opened["transaction"]["transaction_type"], "OpeningBalance");
    assert_eq!(
        opened["after"]["holdings"],
        json!([{ "asset": "CW8", "name": "Amundi MSCI World", "quantity": "10", "average_price": "400" }])
    );
    assert_eq!(written_rows(&bench).await, written, "nothing was written");

    // A position to sell and split.
    record_trade(
        &bench,
        TradeAsked::Buy(Trade {
            target: Target {
                account: "PEA".to_string(),
                asset: "CW8".to_string(),
                date: Some(day("2026-02-01")),
                quantity: 4 * 100 * M,
            },
            amount: TradeAmount::Price(100 * M),
            fees: 0,
            rate: Some(M),
            note: None,
        }),
        day("2026-10-17"),
    )
    .await
    .expect("bought");
    let written = written_rows(&bench).await;
    let sold = preview(
        "record_sale",
        json!({ "account": "PEA", "asset": "CW8", "quantity": 1, "price": 150, "date": "2026-03-01" }),
    )
    .await
    .expect("previewed");
    assert_eq!(sold["before"]["holdings"][0]["quantity"], "4");
    assert_eq!(sold["after"]["holdings"][0]["quantity"], "3");
    assert_eq!(sold["after"]["cash"], "4750");
    let split = preview(
        "record_split",
        json!({ "account": "PEA", "asset": "CW8", "new": 2, "old": 1, "date": "2026-03-01" }),
    )
    .await
    .expect("previewed");
    assert_eq!(split["transaction"]["transaction_type"], "Split");
    assert_eq!(split["after"]["holdings"][0]["quantity"], "8");
    assert_eq!(written_rows(&bench).await, written, "nothing was written");
}

// AGT-072 / DEBT-135 — an account built from opening balances alone holds no transaction on
// its cash line: the cash its sale brings is still shown, as the account will hold it.
#[tokio::test]
async fn agt_072_the_cash_of_an_account_built_from_opening_balances_is_previewed() {
    use crate::use_cases::transaction::trade::{Target, TradeAsked};

    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let accounts = Arc::clone(&bench.accounts) as _;
    let assets: Arc<dyn AssetServiceContract> = Arc::clone(&bench.assets) as _;
    AccountCreationUseCase::new(accounts, assets, Arc::clone(&bench.transactions))
        .create_with_method(
            AccountEntry {
                name: "CTO".to_string(),
                bank_name: String::new(),
                currency: "EUR".to_string(),
                management_fees_enabled: false,
                country: None,
                wrapper: None,
            },
            None,
            None,
            None,
        )
        .await
        .expect("account");
    record_trade(
        &bench,
        TradeAsked::Open {
            target: Target {
                account: "CTO".to_string(),
                asset: "CW8".to_string(),
                date: Some(day("2026-01-05")),
                quantity: 10 * 100 * M,
            },
            total_cost: 100 * M,
            rate: None,
        },
        day("2026-10-17"),
    )
    .await
    .expect("opened");
    let granted = session(&bench.connections).await;

    let sold = bench
        .tools
        .call(
            &granted,
            "preview_recording",
            &json!({ "tool": "record_sale", "arguments": { "account": "CTO", "asset": "CW8", "quantity": 10, "price": 15, "date": "2026-03-01" } }),
        )
        .await
        .expect("previewed");

    assert_eq!(sold["before"]["cash"], "0");
    assert_eq!(sold["after"]["cash"], "150");
    assert_eq!(sold["after"]["holdings"], json!([]));
}

// AGT-072 — a preview gives the refusal the real call gives, for each kind; a tool it does
// not preview is refused, naming those it does.
#[tokio::test]
async fn agt_072_a_preview_gives_the_refusal_of_the_real_call() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    for (tool, arguments) in [
        (
            "record_sale",
            json!({ "account": "PEA", "asset": "CW8", "quantity": 1000, "price": 1, "date": "2026-03-01" }),
        ),
        (
            "record_purchase",
            json!({ "account": "PEA", "asset": "NOPE", "quantity": 1, "price": 1, "date": "2026-03-01" }),
        ),
        (
            "record_purchase",
            json!({ "account": "PEA", "asset": "CW8", "quantity": 1, "price": 1000000, "date": "2026-03-01" }),
        ),
        (
            "record_opening_balance",
            json!({ "account": "PEA", "asset": "CW8", "quantity": 0, "total_cost": 10, "date": "2026-01-05" }),
        ),
        (
            "record_split",
            json!({ "account": "PEA", "asset": "CW8", "new": 2, "old": 1, "date": "2026-03-01" }),
        ),
        (
            "record_purchase",
            json!({ "account": "PEA", "asset": "CW8", "quantity": 1, "price": 1, "date": "2099-01-01" }),
        ),
        (
            "record_transfer",
            json!({ "from": "PEA", "to": "PEA", "asset": "CW8", "quantity": 1, "date": "2026-03-01" }),
        ),
        (
            "record_transfer",
            json!({ "from": "PEA", "to": "NOPE", "asset": "CW8", "quantity": 1, "date": "2026-03-01" }),
        ),
    ] {
        let previewed = bench
            .tools
            .call(
                &granted,
                "preview_recording",
                &json!({ "tool": tool, "arguments": arguments }),
            )
            .await
            .expect_err("refused");
        let real = bench
            .tools
            .call(&granted, tool, &arguments)
            .await
            .expect_err("refused");
        assert_eq!(previewed.code, real.code, "{tool} {arguments}");
        assert_eq!(previewed.message, real.message, "{tool} {arguments}");
    }

    for (arguments, code) in [
        (json!({ "arguments": {} }), "MissingArgument"),
        (
            json!({ "tool": "add_asset", "arguments": {} }),
            "InvalidArguments",
        ),
        (
            json!({ "tool": "record_purchase", "arguments": "CW8" }),
            "InvalidArguments",
        ),
    ] {
        let refused = bench
            .tools
            .call(&granted, "preview_recording", &arguments)
            .await
            .expect_err("refused");
        assert_eq!(refused.code, code, "{arguments}");
    }
    let refused = bench
        .tools
        .call(
            &granted,
            "preview_recording",
            &json!({ "tool": "add_asset", "arguments": {} }),
        )
        .await
        .expect_err("refused");
    for named in [
        "record_purchase",
        "record_sale",
        "record_opening_balance",
        "record_split",
    ] {
        assert!(refused.message.contains(named), "{}", refused.message);
    }
}

// AGT-072 — a preview counts as one of the session's reads, takes no place of its limit and
// is not announced: a session at its limit still previews.
#[tokio::test]
async fn agt_072_a_preview_is_a_read_outside_the_limit() {
    use super::sessions::MAX_RECORDINGS;

    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    for _ in 0..MAX_RECORDINGS {
        granted.count_recording();
    }
    let before = bench.connections.sessions().remove(0);

    bench
        .tools
        .call(
            &granted,
            "preview_recording",
            &json!({ "tool": "record_purchase", "arguments": { "account": "PEA", "asset": "CW8", "quantity": 1, "price": 1, "date": "2026-03-01" } }),
        )
        .await
        .expect("previewed at the limit");
    let after = bench.connections.sessions().remove(0);
    assert_eq!(after.reads, before.reads + 1);
    assert_eq!(after.transactions_recorded, before.transactions_recorded);
    assert_eq!(after.recordings, before.recordings);
}

// AGT-072 / TODO-090 — a deposit, a withdrawal, a dividend and free shares are previewed as
// the four recordings are: nothing written, the account on the evening of the date without
// them and with them.
#[tokio::test]
async fn agt_072_cash_a_dividend_and_free_shares_are_previewed() {
    use crate::use_cases::transaction::trade::{Target, Trade, TradeAmount, TradeAsked};

    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    record_trade(
        &bench,
        TradeAsked::Buy(Trade {
            target: Target {
                account: "PEA".to_string(),
                asset: "CW8".to_string(),
                date: Some(day("2026-02-01")),
                quantity: 4 * 100 * M,
            },
            amount: TradeAmount::Price(100 * M),
            fees: 0,
            rate: Some(M),
            note: None,
        }),
        day("2026-10-17"),
    )
    .await
    .expect("bought");
    let written = written_rows(&bench).await;
    let preview = |tool: &'static str, arguments: Value| {
        let (tools, granted) = (&bench.tools, &granted);
        async move {
            tools
                .call(
                    granted,
                    "preview_recording",
                    &json!({ "tool": tool, "arguments": arguments }),
                )
                .await
                .expect("previewed")
        }
    };

    let deposit = preview(
        "record_deposit",
        json!({ "account": "PEA", "amount": 100, "date": "2026-03-01" }),
    )
    .await;
    assert_eq!(deposit["transaction"]["transaction_type"], "Deposit");
    assert_eq!(deposit["before"]["cash"], "4600");
    assert_eq!(deposit["after"]["cash"], "4700");

    let withdrawal = preview(
        "record_withdrawal",
        json!({ "account": "PEA", "amount": 600, "date": "2026-03-01" }),
    )
    .await;
    assert_eq!(withdrawal["after"]["cash"], "4000");

    let dividend = preview(
        "record_dividend",
        json!({ "account": "PEA", "asset": "CW8", "amount": 12, "date": "2026-03-01" }),
    )
    .await;
    assert_eq!(dividend["transaction"]["transaction_type"], "Dividend");
    assert_eq!(dividend["after"]["cash"], "4612");
    assert_eq!(dividend["after"]["holdings"][0]["quantity"], "4");

    let free_shares = preview(
        "record_free_shares",
        json!({ "account": "PEA", "asset": "CW8", "quantity": 1, "date": "2026-03-01" }),
    )
    .await;
    assert_eq!(free_shares["transaction"]["transaction_type"], "FreeShares");
    assert_eq!(free_shares["after"]["holdings"][0]["quantity"], "5");
    assert_eq!(written_rows(&bench).await, written, "nothing was written");
}

// AGT-072 / TODO-090 — a price is previewed with the price it would replace at that date,
// or none; nothing is written.
#[tokio::test]
async fn agt_072_a_price_is_previewed_with_the_price_it_would_replace() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    let preview = |date: &'static str| {
        let (tools, granted) = (&bench.tools, &granted);
        async move {
            tools
                .call(
                    granted,
                    "preview_recording",
                    &json!({ "tool": "record_price", "arguments": { "asset": "CW8", "price": "512.5", "date": date } }),
                )
                .await
                .expect("previewed")
        }
    };

    let first = preview("2026-03-02").await;
    assert_eq!(first["status"], "previewed");
    assert_eq!(first["price"]["price"], "512.5");
    assert_eq!(first["asset"], "CW8");
    assert_eq!(first["replaces"], Value::Null);

    bench
        .tools
        .call(
            &granted,
            "record_price",
            &json!({ "asset": "CW8", "price": "500", "date": "2026-03-02" }),
        )
        .await
        .expect("recorded");
    let prices = bench
        .assets
        .get_asset_prices(
            &bench
                .assets
                .get_all_assets()
                .await
                .expect("assets")
                .into_iter()
                .find(|asset| asset.reference == "CW8")
                .expect("CW8")
                .id,
        )
        .await
        .expect("prices")
        .len();
    let second = preview("2026-03-02").await;
    assert_eq!(second["replaces"]["price"], "500");
    let after = bench
        .assets
        .get_asset_prices(
            &bench
                .assets
                .get_all_assets()
                .await
                .expect("assets")
                .into_iter()
                .find(|asset| asset.reference == "CW8")
                .expect("CW8")
                .id,
        )
        .await
        .expect("prices");
    assert_eq!(after.len(), prices, "nothing was written");
    assert_eq!(after[0].price, 500 * M);
}

// AGT-072 / TODO-090 — a correction of what the session recorded is previewed: the account
// on the evening of the corrected date without the correction and with it; nothing written.
#[tokio::test]
async fn agt_072_a_correction_is_previewed() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    let bought = recorded_id(
        &bench
            .tools
            .call(
                &granted,
                "record_purchase",
                &json!({ "account": "PEA", "asset": "CW8", "quantity": 2, "price": 100, "date": "2026-02-01" }),
            )
            .await
            .expect("recorded"),
    );
    let written = written_rows(&bench).await;

    let corrected = bench
        .tools
        .call(
            &granted,
            "preview_recording",
            &json!({ "tool": "correct_recording", "arguments": { "transaction": bought, "quantity": 3 } }),
        )
        .await
        .expect("previewed");
    assert_eq!(corrected["transaction"]["id"], json!(bought));
    assert_eq!(corrected["transaction"]["quantity"], "3");
    assert_eq!(corrected["before"]["holdings"][0]["quantity"], "2");
    assert_eq!(corrected["after"]["holdings"][0]["quantity"], "3");
    assert_eq!(corrected["after"]["cash"], "4700");
    assert_eq!(written_rows(&bench).await, written, "nothing was written");
}

// AGT-072 / TODO-090 — each kind gives the refusal the real call gives.
#[tokio::test]
async fn agt_072_the_rest_gives_the_refusal_of_the_real_call() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    let deposit = recorded_id(
        &bench
            .tools
            .call(
                &granted,
                "record_deposit",
                &json!({ "account": "PEA", "amount": 10, "date": "2026-02-01" }),
            )
            .await
            .expect("recorded"),
    );
    for (tool, arguments) in [
        (
            "record_withdrawal",
            json!({ "account": "PEA", "amount": 999999, "date": "2026-03-01" }),
        ),
        ("record_deposit", json!({ "account": "NOPE", "amount": 1 })),
        ("record_deposit", json!({ "account": "PEA", "amount": 0 })),
        (
            "record_dividend",
            json!({ "account": "PEA", "asset": "CW8", "amount": 1, "date": "2026-03-01" }),
        ),
        (
            "record_free_shares",
            json!({ "account": "PEA", "asset": "CW8", "quantity": 1, "date": "2026-03-01" }),
        ),
        ("record_price", json!({ "asset": "NOPE", "price": 1 })),
        (
            "record_price",
            json!({ "asset": "CW8", "price": 0, "date": "2026-03-01" }),
        ),
        (
            "record_price",
            json!({ "asset": "CW8", "price": 1, "date": "2099-01-01" }),
        ),
        (
            "correct_recording",
            json!({ "transaction": deposit, "amount": 1, "quantity": 2 }),
        ),
        (
            "correct_recording",
            json!({ "transaction": "no-such-transaction", "quantity": 2 }),
        ),
    ] {
        let previewed = bench
            .tools
            .call(
                &granted,
                "preview_recording",
                &json!({ "tool": tool, "arguments": arguments }),
            )
            .await
            .expect_err("refused");
        let real = bench
            .tools
            .call(&granted, tool, &arguments)
            .await
            .expect_err("refused");
        assert_eq!(previewed.code, real.code, "{tool} {arguments}");
        assert_eq!(previewed.message, real.message, "{tool} {arguments}");
    }
}

// AGT-065A — a session records a transfer through the window's transfer (TRF): refused as
// the window refuses it, previewed on both accounts, each part marked and counted, never
// corrected part by part, cancelled whole, and removed with the session's recordings.
#[tokio::test]
async fn agt_065a_a_session_records_a_transfer() {
    use crate::context::account::TransactionType;

    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    let call = |tool: &'static str, arguments: Value| {
        let (tools, granted) = (&bench.tools, &granted);
        async move { tools.call(granted, tool, &arguments).await }
    };
    let accounts = Arc::clone(&bench.accounts) as _;
    let assets: Arc<dyn AssetServiceContract> = Arc::clone(&bench.assets) as _;
    AccountCreationUseCase::new(accounts, assets, Arc::clone(&bench.transactions))
        .create_with_method(
            AccountEntry {
                name: "Wallet".to_string(),
                bank_name: String::new(),
                currency: "EUR".to_string(),
                management_fees_enabled: false,
                country: None,
                wrapper: None,
            },
            None,
            None,
            None,
        )
        .await
        .expect("account");
    call(
        "record_deposit",
        json!({ "account": "PEA", "amount": 2000, "date": "2019-01-15" }),
    )
    .await
    .expect("deposited");
    call(
        "record_purchase",
        json!({ "account": "PEA", "asset": "CW8", "quantity": 10, "price": 100, "date": "2019-03-01" }),
    )
    .await
    .expect("bought");

    let base = json!({ "from": "PEA", "to": "Wallet", "asset": "CW8", "quantity": 4, "date": "2019-06-01" });
    let with = |extra: Value| {
        let mut arguments = base.clone();
        for (key, value) in extra.as_object().expect("an object") {
            arguments[key] = value.clone();
        }
        arguments
    };
    for (arguments, code) in [
        (
            json!({ "to": "Wallet", "asset": "CW8", "quantity": 1 }),
            "MissingArgument",
        ),
        (with(json!({ "to": "PEA" })), "TransferToSameAccount"),
        (with(json!({ "to": "NOPE" })), "AccountNotFound"),
        (with(json!({ "asset": "NOPE" })), "AssetNotFound"),
        (with(json!({ "quantity": 0 })), "QuantityNotPositive"),
        (with(json!({ "received": 5 })), "TransferReceivedAboveSent"),
        (with(json!({ "rate": 2 })), "TransferRateNotOne"),
        (with(json!({ "date": "2019-02-01" })), "ClosedPosition"),
        (with(json!({ "quantity": 20 })), "Oversell"),
    ] {
        assert_eq!(
            call("record_transfer", arguments.clone())
                .await
                .expect_err("refused")
                .code,
            code,
            "{arguments}"
        );
    }

    // Previewed on both accounts, nothing written.
    let previewed = call(
        "preview_recording",
        json!({ "tool": "record_transfer", "arguments": with(json!({ "received": "3.5" })) }),
    )
    .await
    .expect("previewed");
    assert_eq!(previewed["status"], "previewed");
    let kinds: Vec<&str> = previewed["transactions"]
        .as_array()
        .expect("parts")
        .iter()
        .map(|part| {
            for id in ["id", "transfer_id", "operation_group_id"] {
                assert_eq!(part.get(id), Some(&Value::Null), "{id}");
            }
            part["transaction_type"].as_str().expect("a type")
        })
        .collect();
    assert_eq!(kinds, ["WriteOff", "TransferOut", "TransferIn"]);
    let quantities: Vec<&str> = previewed["transactions"]
        .as_array()
        .expect("parts")
        .iter()
        .map(|part| part["quantity"].as_str().expect("decimal text"))
        .collect();
    assert_eq!(quantities, ["0.5", "3.5", "3.5"]);
    assert_eq!(previewed["from"]["account"], "PEA");
    assert_eq!(previewed["from"]["after"]["holdings"][0]["quantity"], "6");
    assert_eq!(
        previewed["from"]["after"]["cash"],
        previewed["from"]["before"]["cash"]
    );
    assert_eq!(previewed["to"]["account"], "Wallet");
    assert_eq!(previewed["to"]["before"]["holdings"], json!([]));
    assert_eq!(previewed["to"]["after"]["holdings"][0]["quantity"], "3.5");
    assert_eq!(
        previewed["to"]["after"]["holdings"][0]["average_price"],
        "100"
    );
    assert_eq!(
        bench.connections.sessions()[0].recordings,
        2,
        "nothing written"
    );

    let recorded = call(
        "record_transfer",
        with(json!({ "received": "3.5", "note": "to cold storage" })),
    )
    .await
    .expect("recorded");
    assert_eq!(recorded["status"], "recorded");
    assert_eq!(
        [
            &recorded["from"],
            &recorded["from_currency"],
            &recorded["to"],
            &recorded["to_currency"],
            &recorded["asset"]
        ],
        [
            &json!("PEA"),
            &json!("EUR"),
            &json!("Wallet"),
            &json!("EUR"),
            &json!("CW8")
        ]
    );
    let parts = recorded["transactions"].as_array().expect("parts").clone();
    assert_eq!(parts.len(), 3);
    for part in &parts {
        let mark = bench
            .accounts
            .agent_recording_of(part["id"].as_str().expect("an id"))
            .await
            .expect("read")
            .expect("a mark");
        assert_eq!(mark.session, granted.key);
        assert_eq!(part["note"], "to cold storage");
    }
    let told = bench.connections.sessions().remove(0);
    assert_eq!(told.recordings, 5, "each part is a transaction recorded");
    assert_eq!(told.transactions_recorded, 5);
    assert_eq!(
        told.last_recording.expect("a last recording").kind,
        TransactionType::TransferIn
    );

    // A part is not corrected alone (TRF-031); cancelling any part cancels the transfer.
    let part_id = |kind: &str| {
        parts
            .iter()
            .find(|part| part["transaction_type"] == kind)
            .and_then(|part| part["id"].as_str())
            .expect("the part")
            .to_string()
    };
    assert_eq!(
        call(
            "correct_recording",
            json!({ "transaction": part_id("TransferIn"), "quantity": 1 }),
        )
        .await
        .expect_err("refused")
        .code,
        "PartOfTransfer"
    );
    call(
        "cancel_recording",
        json!({ "transaction": part_id("TransferOut") }),
    )
    .await
    .expect("cancelled");
    assert_eq!(bench.connections.sessions()[0].recordings, 2);

    // AGT-053 — removed with the session's recordings, each part counted.
    call("record_transfer", base.clone())
        .await
        .expect("recorded");
    let removal = bench
        .correction
        .remove_recorded_in_session(&granted.key)
        .await
        .expect("removed");
    assert_eq!((removal.removed, removal.kept), (4, 0));

    // TRF-022 — between currencies a rate is needed: none stored refuses the transfer.
    let accounts = Arc::clone(&bench.accounts) as _;
    let assets: Arc<dyn AssetServiceContract> = Arc::clone(&bench.assets) as _;
    AccountCreationUseCase::new(accounts, assets, Arc::clone(&bench.transactions))
        .create_with_method(
            AccountEntry {
                name: "US Broker".to_string(),
                bank_name: String::new(),
                currency: "USD".to_string(),
                management_fees_enabled: false,
                country: None,
                wrapper: None,
            },
            None,
            None,
            None,
        )
        .await
        .expect("account");
    // The removal took the session's deposit and purchase with it.
    call(
        "record_deposit",
        json!({ "account": "PEA", "amount": 2000, "date": "2019-01-15" }),
    )
    .await
    .expect("deposited");
    call("record_purchase", json!({ "account": "PEA", "asset": "CW8", "quantity": 10, "price": 100, "date": "2019-03-01" }))
        .await
        .expect("bought");
    assert_eq!(
        call("record_transfer", with(json!({ "to": "US Broker" })))
            .await
            .expect_err("refused")
            .code,
        "TransferRateMissing"
    );
    assert_eq!(
        call(
            "record_transfer",
            with(json!({ "to": "US Broker", "rate": 0 }))
        )
        .await
        .expect_err("refused")
        .code,
        "ExchangeRateNotPositive"
    );
    let converted = call(
        "record_transfer",
        with(json!({ "to": "US Broker", "rate": "1.1" })),
    )
    .await
    .expect("recorded");
    assert_eq!(converted["to_currency"], "USD");
    assert_eq!(converted["transactions"][1]["exchange_rate"], "1.1");
}

// AGT-047 / AGT-065A — every part of a transfer takes a place of the session's limit, checked
// before the transfer: one that would pass it is refused whole.
#[tokio::test]
async fn agt_065a_a_transfer_fits_within_the_limit() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    let accounts = Arc::clone(&bench.accounts) as _;
    let assets: Arc<dyn AssetServiceContract> = Arc::clone(&bench.assets) as _;
    AccountCreationUseCase::new(accounts, assets, Arc::clone(&bench.transactions))
        .create_with_method(
            AccountEntry {
                name: "Wallet".to_string(),
                bank_name: String::new(),
                currency: "EUR".to_string(),
                management_fees_enabled: false,
                country: None,
                wrapper: None,
            },
            None,
            None,
            None,
        )
        .await
        .expect("account");
    bench
        .tools
        .call(
            &granted,
            "record_deposit",
            &json!({ "account": "PEA", "amount": 2000, "date": "2019-01-15" }),
        )
        .await
        .expect("deposited");
    bench
        .tools
        .call(&granted, "record_purchase", &json!({ "account": "PEA", "asset": "CW8", "quantity": 10, "price": 100, "date": "2019-03-01" }))
        .await
        .expect("bought");
    for _ in 2..super::sessions::MAX_RECORDINGS - 2 {
        granted.count_recording();
    }
    let transfer = |received: i64| json!({ "from": "PEA", "to": "Wallet", "asset": "CW8", "quantity": 4, "received": received, "date": "2019-06-01" });
    assert_eq!(
        bench
            .tools
            .call(&granted, "record_transfer", &transfer(3))
            .await
            .expect_err("three parts do not fit in two places")
            .code,
        "SessionLimitReached"
    );
    let recorded = bench
        .tools
        .call(&granted, "record_transfer", &transfer(4))
        .await
        .expect("two parts fit");
    assert_eq!(recorded["transactions"].as_array().map(Vec::len), Some(2));
    assert!(!granted.may_record_one_more());
}

// AGT-049 / AGT-065A — a transfer whose parts cannot be marked is not recorded: the parts and
// their marks are one write.
#[tokio::test]
async fn agt_065a_a_transfer_that_cannot_be_marked_is_not_recorded() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    let accounts = Arc::clone(&bench.accounts) as _;
    let assets: Arc<dyn AssetServiceContract> = Arc::clone(&bench.assets) as _;
    AccountCreationUseCase::new(accounts, assets, Arc::clone(&bench.transactions))
        .create_with_method(
            AccountEntry {
                name: "Wallet".to_string(),
                bank_name: String::new(),
                currency: "EUR".to_string(),
                management_fees_enabled: false,
                country: None,
                wrapper: None,
            },
            None,
            None,
            None,
        )
        .await
        .expect("account");
    for (tool, arguments) in [
        (
            "record_deposit",
            json!({ "account": "PEA", "amount": 2000, "date": "2019-01-15" }),
        ),
        (
            "record_purchase",
            json!({ "account": "PEA", "asset": "CW8", "quantity": 10, "price": 100, "date": "2019-03-01" }),
        ),
    ] {
        bench
            .tools
            .call(&granted, tool, &arguments)
            .await
            .expect("recorded");
    }
    sqlx::query("DROP TABLE agent_recordings")
        .execute(&bench.pool)
        .await
        .expect("the marks cannot be written");

    let refused = bench
        .tools
        .call(
            &granted,
            "record_transfer",
            &json!({ "from": "PEA", "to": "Wallet", "asset": "CW8", "quantity": 4, "received": 3, "date": "2019-06-01" }),
        )
        .await
        .expect_err("not marked");
    assert_eq!(refused.code, "NotRecorded");
    let parts: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM transactions WHERE transfer_id IS NOT NULL")
            .fetch_one(&bench.pool)
            .await
            .expect("count");
    assert_eq!(parts, 0, "nothing of the transfer is written");
}

/// The first replacement request waiting.
pub(super) async fn replacement_waiting(
    connections: &AgentConnections,
) -> super::requests::ReplacementRequest {
    for _ in 0..400 {
        if let Some(request) = connections.replacements().into_iter().next() {
            return request;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("no replacement request arrived");
}

/// An account of `name` in euros, created as the window creates it.
async fn euro_account(bench: &Workbench, name: &str) -> String {
    account_in(bench, name, "EUR").await
}

/// An account of `name` in `currency`, created as the window creates it.
pub(super) async fn account_in(bench: &Workbench, name: &str, currency: &str) -> String {
    let accounts = Arc::clone(&bench.accounts) as _;
    let assets: Arc<dyn AssetServiceContract> = Arc::clone(&bench.assets) as _;
    AccountCreationUseCase::new(accounts, assets, Arc::clone(&bench.transactions))
        .create_with_method(
            AccountEntry {
                name: name.to_string(),
                bank_name: String::new(),
                currency: currency.to_string(),
                management_fees_enabled: false,
                country: None,
                wrapper: None,
            },
            None,
            None,
            None,
        )
        .await
        .expect("account")
        .id
}

/// Records what the owner typed, through the window's recording: the transaction recorded.
pub(super) async fn typed(
    bench: &Workbench,
    typed: owner::Typed,
) -> crate::context::account::Transaction {
    let recorded = match typed {
        owner::Typed::Trade(asked) => record_trade(bench, asked, day("2026-10-24")).await,
        owner::Typed::Cash(cash, way) => {
            let uc = crate::use_cases::transaction::cash::CashUseCase::new(
                bench.accounts.clone(),
                bench.assets.clone(),
            );
            let by_name = names_of(bench);
            record_cash(&by_name, &uc, cash, way, day("2026-10-24"))
                .await
                .map_err(Into::into)
        }
        owner::Typed::Dividend(dividend) => {
            let uc = crate::use_cases::transaction::income::IncomeUseCase::new(
                bench.accounts.clone(),
                bench.assets.clone(),
            );
            record_named_dividend(&names_of(bench), &uc, dividend, day("2026-10-24")).await
        }
    };
    *recorded.expect("recorded").transaction
}

/// Records an opening balance, a purchase or a sale the owner typed.
async fn record_trade(
    bench: &Workbench,
    asked: TradeAsked,
    today: jiff::civil::Date,
) -> Result<Recorded, crate::use_cases::transaction::shared::Refusal> {
    let uc = TradeUseCase::new(bench.accounts.clone(), bench.assets.clone());
    record_named_trade(&names_of(bench), &uc, asked, today).await
}

fn names_of(bench: &Workbench) -> ByName {
    ByName::new(Arc::new(PortfolioNames {
        accounts: bench.accounts.clone(),
        assets: bench.assets.clone(),
    }))
}

/// What the owner typed, by kind: a trade of CW8 at `price`, or cash of `amount`.
pub(super) mod owner {
    use crate::shared::domain::iso_date::day;
    use crate::use_cases::transaction::cash::{Cash, CashAmount};
    use crate::use_cases::transaction::income::DividendAmount;
    use crate::use_cases::transaction::trade::{Target, Trade, TradeAmount, TradeAsked};

    /// What the owner typed: a trade, cash moved, or a dividend.
    pub enum Typed {
        Trade(TradeAsked),
        Cash(CashAmount, Cash),
        Dividend(DividendAmount),
    }

    const M: i64 = 1_000_000;

    fn trade(account: &str, date: &str, quantity: i64, price: i64) -> Trade {
        Trade {
            target: Target {
                account: account.to_string(),
                asset: "CW8".to_string(),
                date: Some(day(date)),
                quantity: quantity * 100 * M,
            },
            amount: TradeAmount::Price(price * M),
            fees: 0,
            rate: Some(M),
            note: None,
        }
    }

    fn cash(account: &str, date: &str, amount: i64) -> CashAmount {
        CashAmount {
            account: account.to_string(),
            date: Some(day(date)),
            amount: amount * M,
            note: None,
        }
    }

    pub fn buy(account: &str, date: &str, quantity: i64, price: i64) -> Typed {
        Typed::Trade(TradeAsked::Buy(trade(account, date, quantity, price)))
    }

    pub fn sell(account: &str, date: &str, quantity: i64, price: i64) -> Typed {
        Typed::Trade(TradeAsked::Sell(trade(account, date, quantity, price)))
    }

    pub fn deposit(account: &str, date: &str, amount: i64) -> Typed {
        Typed::Cash(cash(account, date, amount), Cash::PaidIn)
    }

    pub fn withdraw(account: &str, date: &str, amount: i64) -> Typed {
        Typed::Cash(cash(account, date, amount), Cash::TakenOut)
    }

    pub fn dividend(account: &str, date: &str, amount: i64) -> Typed {
        Typed::Dividend(DividendAmount {
            account: account.to_string(),
            asset: "CW8".to_string(),
            date: Some(day(date)),
            paid: crate::context::account::AmountPaid::new(amount * M, None, None),
            note: None,
        })
    }
}

/// An account's figures as the owner reads them, whatever ids its transactions carry: each
/// transaction's kind, date and amounts, and each holding.
async fn figures_of(bench: &Workbench, account_id: &str) -> (Vec<String>, Vec<String>) {
    let journal = bench
        .accounts
        .get_account_journal(
            account_id,
            &crate::context::account::JournalFilter::default(),
        )
        .await
        .expect("journal");
    let mut transactions: Vec<String> = journal
        .rows
        .iter()
        .map(|row| {
            let t = &row.transaction;
            format!(
                "{} {:?} {} q{} u{} f{} r{} t{} pnl{:?} cash{}",
                t.date,
                t.transaction_type,
                t.asset_id,
                t.quantity,
                t.unit_price,
                t.fees,
                t.exchange_rate,
                t.total_amount,
                t.realized_pnl,
                row.cash_balance
            )
        })
        .collect();
    transactions.sort();
    let mut holdings: Vec<String> = bench
        .accounts
        .get_holdings_for_account(account_id)
        .await
        .expect("holdings")
        .iter()
        .map(|h| {
            format!(
                "{} q{} avg{} pnl{} sold{:?}",
                h.asset_id, h.quantity, h.average_price, h.total_realized_pnl, h.last_sold_date
            )
        })
        .collect();
    holdings.sort();
    (transactions, holdings)
}

// AGT-090 / AGT-091 — a sale, a withdrawal, a deposit and a purchase forming a past transfer
// are replaced by one transfer on the owner's yes, and both accounts then stand exactly as
// if the transfer had been recorded from the start.
#[tokio::test]
async fn agt_091_four_transactions_replaced_stand_as_the_transfer_recorded_from_the_start() {
    replaced_stands_as_recorded(4).await;
}

// AGT-091 / TRF-021 — a purchase of less than was sold is a transfer with a fee in kind: the
// replacement records it as the transfer recorded so from the start does.
#[tokio::test]
async fn agt_091_less_received_than_sent_is_replaced_with_its_fee_in_kind() {
    replaced_stands_as_recorded(3).await;
}

/// The four-step way of 4 CW8 from A1 to A2, `received` of them bought again for the 600
/// withdrawn, replaced on the owner's yes, beside B1 to B2 recorded as the transfer.
async fn replaced_stands_as_recorded(received: i64) {
    use super::gate::answer_replacement;
    use crate::context::account::TransactionType;
    use crate::use_cases::transaction::transfer::TransferFigures;

    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = Arc::new(workbench(data_dir.path()).await);
    let granted = session(&bench.connections).await;
    let (a1, a2) = (
        euro_account(&bench, "A1").await,
        euro_account(&bench, "A2").await,
    );
    let (b1, b2) = (
        euro_account(&bench, "B1").await,
        euro_account(&bench, "B2").await,
    );
    // The same history in both pairs: 10 CW8 bought at 100.
    for account in ["A1", "B1"] {
        typed(&bench, owner::deposit(account, "2019-01-15", 2000)).await;
        typed(&bench, owner::buy(account, "2019-03-01", 10, 100)).await;
    }
    // A1 to A2 the four-step way, on four days, at 150.
    let sale = typed(&bench, owner::sell("A1", "2019-06-01", 4, 150)).await;
    let withdrawal = typed(&bench, owner::withdraw("A1", "2019-06-02", 600)).await;
    let deposit = typed(&bench, owner::deposit("A2", "2019-06-03", 600)).await;
    let purchase = typed(
        &bench,
        owner::buy("A2", "2019-06-04", received, 600 / received),
    )
    .await;
    // B1 to B2 as the transfer, from the start.
    bench
        .transfers
        .record_transfer(
            &b1,
            &b2,
            sale.asset_id.clone(),
            TransferFigures {
                date: entered("2019-06-01"),
                quantity_sent: 400 * M,
                quantity_received: 100 * received * M,
                exchange_rate: None,
                note: None,
            },
        )
        .await
        .expect("transferred");
    // A later sale in both receiving accounts, whose result the replacement moves.
    for account in ["A2", "B2"] {
        typed(&bench, owner::sell(account, "2019-09-01", 1, 200)).await;
    }

    let asking = {
        let (bench, granted) = (Arc::clone(&bench), granted.clone());
        // Given in any order.
        let ids = json!([purchase.id, sale.id, deposit.id, withdrawal.id]);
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
    let request = replacement_waiting(&bench.connections).await;
    let kinds: Vec<_> = request
        .transactions
        .iter()
        .map(|t| t.transaction.kind)
        .collect();
    let moved: Vec<_> = request
        .transactions
        .iter()
        .map(|t| (t.holding_moved.clone(), t.cash_moved))
        .collect();
    assert_eq!(
        moved,
        [
            (Some("-4".to_string()), 600 * M),
            (None, -600 * M),
            (None, 600 * M),
            (Some(received.to_string()), -600 * M)
        ],
        "each step's quantity and cash, signed by the core"
    );
    assert_eq!(
        kinds,
        [
            TransactionType::Sell,
            TransactionType::Withdrawal,
            TransactionType::Deposit,
            TransactionType::Purchase
        ],
        "shown in the order of the steps"
    );
    let super::requests::ReplacedWith::Transfer(transfer) = &request.transfer else {
        panic!("four transactions become a transfer of the asset");
    };
    assert_eq!(transfer.from_account, "A1");
    assert_eq!(transfer.to_account, "A2");
    assert_eq!(transfer.date, "2019-06-01", "the sale's date");
    assert_eq!(transfer.quantity_sent, 400 * M);
    assert_eq!(transfer.quantity_received, 100 * received * M);
    assert_eq!(
        transfer.quantity_not_received,
        (received < 4).then_some(100 * (4 - received) * M),
        "the fee in kind, when less is received"
    );
    assert_eq!(
        transfer.cost,
        received * 100 * M,
        "what is received, at the average price of 100 (TRF-057)"
    );
    assert_eq!(transfer.exchange_rate, None, "one currency");
    let (before_a1, _) = figures_of(&bench, &a1).await;
    assert!(
        before_a1.iter().any(|t| t.contains("Sell")),
        "nothing replaced before the owner's answer"
    );

    answer_replacement(&bench.connections, &bench.transfers, request.id, true)
        .await
        .expect("replaced");
    let answered = asking.await.expect("asked").expect("replaced");
    assert_eq!(answered["status"], "replaced");
    assert_eq!(answered["transfer"]["quantity_sent"], "4");
    assert!(
        bench.connections.replacements().is_empty(),
        "the request is gone"
    );

    assert_eq!(figures_of(&bench, &a1).await, figures_of(&bench, &b1).await);
    assert_eq!(figures_of(&bench, &a2).await, figures_of(&bench, &b2).await);
    for id in [&sale.id, &withdrawal.id, &deposit.id, &purchase.id] {
        assert!(
            bench
                .accounts
                .get_transaction_by_id(id)
                .await
                .expect("read")
                .is_none(),
            "the four are removed"
        );
    }
    // AGT-045 — the transfer is the owner's: no part carries an agent's mark.
    let journal = bench
        .accounts
        .get_account_journal(&a2, &crate::context::account::JournalFilter::default())
        .await
        .expect("journal");
    let parts: Vec<_> = journal.rows.iter().map(|row| &row.transaction).collect();
    assert!(
        parts.iter().any(|t| t.transfer_id.is_some()),
        "the transfer is in A2"
    );
    for part in parts.iter().filter(|t| t.transfer_id.is_some()) {
        assert!(
            bench
                .accounts
                .agent_recording_of(&part.id)
                .await
                .expect("read")
                .is_none(),
            "unmarked"
        );
    }
}

// AGT-090 — what is not four transactions the owner typed forming a transfer, or what the
// window's transfer would refuse on the accounts without them, is refused before asking.
#[tokio::test]
async fn agt_090_what_is_no_transfer_is_refused_before_asking() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    euro_account(&bench, "A1").await;
    euro_account(&bench, "A2").await;
    typed(&bench, owner::deposit("A1", "2019-01-15", 2000)).await;
    typed(&bench, owner::buy("A1", "2019-03-01", 10, 100)).await;
    let sale = typed(&bench, owner::sell("A1", "2019-06-01", 4, 150)).await;
    let withdrawal = typed(&bench, owner::withdraw("A1", "2019-06-02", 600)).await;
    // More is deposited than the purchase took, and spent later: without the deposit the
    // cash of A2 cannot pay it.
    let deposit = typed(&bench, owner::deposit("A2", "2019-06-03", 700)).await;
    let purchase = typed(&bench, owner::buy("A2", "2019-06-04", 4, 150)).await;
    let spent = typed(&bench, owner::withdraw("A2", "2019-07-01", 100)).await;
    let other_sale = typed(&bench, owner::sell("A1", "2019-08-01", 1, 150)).await;
    let marked = bench
        .tools
        .call(
            &granted,
            "record_deposit",
            &json!({ "account": "A1", "amount": 5, "date": "2019-09-01" }),
        )
        .await
        .expect("recorded");
    let marked = recorded_id(&marked);

    let four = |ids: [&String; 4]| json!({ "transactions": ids });
    for (arguments, code) in [
        (json!({}), "MissingArgument"),
        (json!({ "transactions": [1, 2, 3, 4] }), "MissingArgument"),
        (
            json!({ "transactions": [sale.id, withdrawal.id, deposit.id] }),
            "InvalidArguments",
        ),
        (
            four([&sale.id, &sale.id, &deposit.id, &purchase.id]),
            "InvalidArguments",
        ),
        // AGT-048A — an id is bounded as any text an agent sends.
        (
            json!({ "transactions": [sale.id, withdrawal.id, deposit.id, "x".repeat(201)] }),
            "InvalidArguments",
        ),
        (
            json!({ "transactions": [sale.id, withdrawal.id, deposit.id, "no-such-id"] }),
            "TransactionNotFound",
        ),
        (
            four([&sale.id, &marked, &deposit.id, &purchase.id]),
            "NotTypedByOwner",
        ),
        (
            four([&sale.id, &other_sale.id, &deposit.id, &purchase.id]),
            "NotATransfer",
        ),
        // The withdrawal is not in the sale's account.
        (
            four([&sale.id, &spent.id, &deposit.id, &purchase.id]),
            "NotATransfer",
        ),
        (
            json!({ "transactions": [sale.id, withdrawal.id, deposit.id, purchase.id], "rate": 2 }),
            "TransferRateNotOne",
        ),
        (
            four([&sale.id, &withdrawal.id, &deposit.id, &purchase.id]),
            "InsufficientCash",
        ),
    ] {
        let refused = bench
            .tools
            .call(&granted, "request_transfer_replacement", &arguments)
            .await
            .expect_err("refused");
        assert_eq!(refused.code, code, "{arguments}");
    }
    assert!(
        bench.connections.replacements().is_empty(),
        "nothing was asked"
    );
    assert!(
        bench
            .accounts
            .get_transaction_by_id(&sale.id)
            .await
            .expect("read")
            .is_some(),
        "nothing was written"
    );
}

// AGT-090 / AGT-091 / DIV-045 (#852) — a replacement whose transfer in comes after a
// dividend the purchase it removes made held is refused, as the window refuses a transfer in
// moved after it: on the owner's yes when the dividend came while the request waited, nothing
// written; before asking once it is there.
#[tokio::test]
async fn agt_090_a_replacement_leaving_a_dividend_before_any_holding_is_refused() {
    use super::gate::{answer_replacement, AnswerRefused};
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = Arc::new(workbench(data_dir.path()).await);
    let granted = session(&bench.connections).await;
    euro_account(&bench, "A1").await;
    euro_account(&bench, "A2").await;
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
    bench
        .tools
        .call(
            &granted,
            "record_dividend",
            &json!({ "account": "A2", "asset": "CW8", "amount": 4, "date": "2019-03-01" }),
        )
        .await
        .expect("held since the purchase");
    assert_eq!(
        answer_replacement(&bench.connections, &bench.transfers, request.id, true).await,
        Err(AnswerRefused::NotDone {
            reason: "DividendBeforeHolding".to_string()
        })
    );
    assert_eq!(
        asked.await.expect("asked").expect_err("not replaced").code,
        "DividendBeforeHolding"
    );
    for kept in [&sale, &withdrawal, &deposit, &purchase] {
        let stored = bench
            .accounts
            .get_transaction_by_id(&kept.id)
            .await
            .expect("read")
            .expect("nothing was removed");
        assert_eq!(stored.transfer_id, None, "the four stand as typed");
    }

    // A request not refused waits for the owner's answer: the bound keeps that a failure.
    let refused = tokio::time::timeout(Duration::from_secs(10), ask())
        .await
        .expect("refused before asking")
        .expect("asked")
        .expect_err("the transfer in comes after the dividend");
    assert_eq!(refused.code, "DividendBeforeHolding");
    assert!(
        bench.connections.replacements().is_empty(),
        "nothing was asked"
    );
}

// AGT-087 / DIV-022A (#734) — a change asked to a dividend the owner typed in the account's own
// currency, at a rate other than one, is refused before the owner is asked.
#[tokio::test]
async fn agt_087_a_change_to_a_rate_other_than_one_within_one_currency_is_refused() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    euro_account(&bench, "A1").await;
    typed(&bench, owner::deposit("A1", "2019-01-15", 2000)).await;
    typed(&bench, owner::buy("A1", "2019-01-20", 10, 100)).await;
    let paid = typed(&bench, owner::dividend("A1", "2019-03-01", 4)).await;

    let refused = tokio::time::timeout(
        Duration::from_secs(10),
        bench.tools.call(
            &granted,
            "request_change",
            &json!({ "transaction": paid.id, "rate": 0.5 }),
        ),
    )
    .await
    .expect("refused before asking")
    .expect_err("one currency, a rate of 0.5");
    assert_eq!(refused.code, "ExchangeRateNotOne");
}

// AGT-091 — a refusal replaces nothing; a yes on four that changed since the owner was shown
// them replaces nothing and says so; an answer to a request no longer waiting is refused;
// a session that ends withdraws its request.
#[tokio::test]
async fn agt_091_a_refusal_or_a_change_since_replaces_nothing() {
    use super::gate::{answer_replacement, AnswerRefused};

    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = Arc::new(workbench(data_dir.path()).await);
    let granted = session(&bench.connections).await;
    let a2 = {
        euro_account(&bench, "A1").await;
        euro_account(&bench, "A2").await
    };
    typed(&bench, owner::deposit("A1", "2019-01-15", 2000)).await;
    typed(&bench, owner::buy("A1", "2019-03-01", 10, 100)).await;
    let sale = typed(&bench, owner::sell("A1", "2019-06-01", 4, 150)).await;
    let withdrawal = typed(&bench, owner::withdraw("A1", "2019-06-02", 600)).await;
    let deposit = typed(&bench, owner::deposit("A2", "2019-06-03", 600)).await;
    let purchase = typed(&bench, owner::buy("A2", "2019-06-04", 4, 150)).await;
    let ids = json!({ "transactions": [sale.id, withdrawal.id, deposit.id, purchase.id] });
    let ask = || {
        let (bench, granted, ids) = (Arc::clone(&bench), granted.clone(), ids.clone());
        tokio::spawn(async move {
            bench
                .tools
                .call(&granted, "request_transfer_replacement", &ids)
                .await
        })
    };
    let before = figures_of(&bench, &a2).await;

    // Refused: nothing replaced, and the agent is told nothing else.
    let asked = ask();
    let request = replacement_waiting(&bench.connections).await;
    answer_replacement(&bench.connections, &bench.transfers, request.id, false)
        .await
        .expect("answered");
    let refused = asked.await.expect("asked").expect_err("refused");
    assert_eq!(refused.code, "ReplacementRefused");
    assert_eq!(figures_of(&bench, &a2).await, before);
    assert_eq!(
        answer_replacement(&bench.connections, &bench.transfers, request.id, true).await,
        Err(AnswerRefused::Gone),
        "a request no longer waiting"
    );

    // Changed since the owner was shown it: the yes replaces nothing.
    let asked = ask();
    let request = replacement_waiting(&bench.connections).await;
    bench
        .accounts
        .correct_transaction(
            &deposit.account_id,
            &deposit.id,
            CorrectionTerms {
                date: EntryDate::on_the_day(deposit.date),
                quantity: deposit.quantity,
                unit_price: deposit.unit_price,
                exchange_rate: deposit.exchange_rate,
                fees: deposit.fees,
                total_amount: Some(deposit.total_amount),
                note: Some("typed again".to_string()),
            },
        )
        .await
        .expect("corrected");
    assert_eq!(
        answer_replacement(&bench.connections, &bench.transfers, request.id, true).await,
        Err(AnswerRefused::NotDone {
            reason: "TransactionChanged".to_string()
        })
    );
    assert_eq!(
        asked.await.expect("asked").expect_err("not replaced").code,
        "TransactionChanged"
    );
    assert!(
        bench
            .accounts
            .get_transaction_by_id(&sale.id)
            .await
            .expect("read")
            .is_some(),
        "nothing was written"
    );

    // AGT-082 — a session that ends withdraws its request: its call is refused.
    let asked = ask();
    replacement_waiting(&bench.connections).await;
    assert!(bench.connections.end(granted.session_id));
    assert_eq!(
        asked.await.expect("asked").expect_err("refused").code,
        "ReplacementRefused"
    );
    assert!(bench.connections.replacements().is_empty());

    // Deleted since the owner was shown it: the yes replaces nothing.
    let granted = session(&bench.connections).await;
    let asked = {
        let (bench, ids) = (Arc::clone(&bench), ids.clone());
        tokio::spawn(async move {
            bench
                .tools
                .call(&granted, "request_transfer_replacement", &ids)
                .await
        })
    };
    let request = replacement_waiting(&bench.connections).await;
    bench
        .accounts
        .cancel_transaction(&withdrawal.account_id, &withdrawal.id)
        .await
        .expect("deleted");
    assert_eq!(
        answer_replacement(&bench.connections, &bench.transfers, request.id, true).await,
        Err(AnswerRefused::NotDone {
            reason: "TransactionNotFound".to_string()
        })
    );
    assert_eq!(
        asked.await.expect("asked").expect_err("not replaced").code,
        "TransactionNotFound"
    );
    assert!(
        bench
            .accounts
            .get_transaction_by_id(&sale.id)
            .await
            .expect("read")
            .is_some(),
        "nothing was written"
    );
}

// AGT-080 — a part of a transfer the owner typed is refused before anything is asked: the
// window's deletion would remove the whole transfer, more than the dialog shows (TRF-040).
// The refusal says where the owner does it (#1586).
#[tokio::test]
async fn agt_080_a_part_of_a_transfer_is_refused_before_asking() {
    use crate::use_cases::transaction::transfer::TransferFigures;

    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = Arc::new(workbench(data_dir.path()).await);
    let granted = session(&bench.connections).await;
    let (from, to) = (
        euro_account(&bench, "A1").await,
        euro_account(&bench, "A2").await,
    );
    typed(&bench, owner::deposit("A1", "2019-01-15", 2000)).await;
    let bought = typed(&bench, owner::buy("A1", "2019-03-01", 10, 100)).await;
    // 4 sent, 3 received: a transfer out, a transfer in and a fee in kind.
    let parts = bench
        .transfers
        .record_transfer(
            &from,
            &to,
            bought.asset_id.clone(),
            TransferFigures {
                date: entered("2019-06-01"),
                quantity_sent: 400 * M,
                quantity_received: 300 * M,
                exchange_rate: None,
                note: None,
            },
        )
        .await
        .expect("transferred");
    assert_eq!(parts.len(), 3, "the transfer's three parts");

    refused_as_a_part(&bench, &granted, &parts, "PartOfTransfer").await;
    assert!(bench.connections.removals().is_empty(), "nothing was asked");
}

/// A1 and A2, 10 CW8 typed in A1, then the four-step way of 4 CW8 from A1 to A2 recorded by
/// `recording`: the ids of the sale, the withdrawal, the deposit and the purchase.
async fn four_steps_recorded_by_an_agent(
    bench: &Workbench,
    recording: &super::sessions::Granted,
) -> (String, String, [String; 4]) {
    let (a1, a2) = (
        euro_account(bench, "A1").await,
        euro_account(bench, "A2").await,
    );
    typed(bench, owner::deposit("A1", "2019-01-15", 2000)).await;
    typed(bench, owner::buy("A1", "2019-03-01", 10, 100)).await;
    let mut ids = Vec::new();
    for (tool, arguments) in [
        (
            "record_sale",
            json!({ "account": "A1", "asset": "CW8", "quantity": 4, "price": 150, "date": "2019-06-01" }),
        ),
        (
            "record_withdrawal",
            json!({ "account": "A1", "amount": 600, "date": "2019-06-02" }),
        ),
        (
            "record_deposit",
            json!({ "account": "A2", "amount": 600, "date": "2019-06-03" }),
        ),
        (
            "record_purchase",
            json!({ "account": "A2", "asset": "CW8", "quantity": 4, "price": 150, "date": "2019-06-04" }),
        ),
    ] {
        let recorded = bench
            .tools
            .call(recording, tool, &arguments)
            .await
            .expect("recorded");
        ids.push(recorded_id(&recorded));
    }
    (a1, a2, ids.try_into().expect("four"))
}

// AGT-093 (#675) — four transactions an earlier session recorded become one transfer in one
// call, nobody asked, its parts marked with the session that replaced them.
#[tokio::test]
async fn agt_093_a_session_replaces_four_agent_recordings_with_a_transfer_without_asking() {
    use crate::context::account::{JournalFilter, TransactionType};

    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let first = session(&bench.connections).await;
    let second = session(&bench.connections).await;
    let (a1, a2, four) = four_steps_recorded_by_an_agent(&bench, &first).await;

    let answer = bench
        .tools
        .call(
            &second,
            "replace_with_transfer",
            &json!({ "transactions": four }),
        )
        .await
        .expect("replaced");

    assert_eq!(answer["status"], "replaced");
    assert_eq!(answer["transfer"]["from_account_id"], json!(a1));
    assert_eq!(answer["transfer"]["to_account_id"], json!(a2));
    assert_eq!(answer["transfer"]["quantity_sent"], "4");
    assert!(bench.connections.replacements().is_empty(), "nobody asked");
    let told = bench
        .connections
        .sessions()
        .into_iter()
        .find(|told| told.recordings == 2)
        .expect("the replacing session, its two parts");
    assert_eq!(told.transactions_recorded, 2, "each part is counted");
    assert_eq!(
        told.last_recording.expect("a last recording").kind,
        TransactionType::TransferIn
    );
    for account in [&a1, &a2] {
        let journal = bench
            .accounts
            .get_account_journal(account, &JournalFilter::default())
            .await
            .expect("journal");
        assert!(journal
            .rows
            .iter()
            .all(|row| !four.contains(&row.transaction.id)));
        let part = journal
            .rows
            .iter()
            .find(|row| {
                matches!(
                    row.transaction.transaction_type,
                    TransactionType::TransferIn | TransactionType::TransferOut
                )
            })
            .expect("the transfer's part");
        assert_eq!(part.transaction.date, day("2019-06-01"), "the sale's date");
        assert_eq!(
            part.recorded_by.as_ref().expect("marked").session,
            second.key
        );
    }
}

// AGT-093 — one of the four with no mark is refused with AGT-051's sentence, four that are
// not a transfer with AGT-090's code, and nothing is written.
#[tokio::test]
async fn agt_093_what_no_agent_recorded_or_no_transfer_is_refused() {
    use crate::context::account::JournalFilter;

    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    let (a1, _, [sale, withdrawal, deposit, purchase]) =
        four_steps_recorded_by_an_agent(&bench, &granted).await;
    let journal = bench
        .accounts
        .get_account_journal(&a1, &JournalFilter::default())
        .await
        .expect("journal");
    let typed_by_the_owner = journal
        .rows
        .iter()
        .find(|row| row.recorded_by.is_none())
        .expect("the owner's")
        .transaction
        .id
        .clone();

    for (transactions, code) in [
        (
            json!([sale, typed_by_the_owner, deposit, purchase]),
            "NotYourRecording",
        ),
        (json!([sale, withdrawal, deposit]), "InvalidArguments"),
        (
            json!([withdrawal, sale, sale, purchase]),
            "InvalidArguments",
        ),
        (
            json!(["no-such-transaction", withdrawal, deposit, purchase]),
            "NotYourRecording",
        ),
    ] {
        let refused = bench
            .tools
            .call(
                &granted,
                "replace_with_transfer",
                &json!({ "transactions": transactions }),
            )
            .await
            .expect_err("refused");
        assert_eq!(refused.code, code, "{transactions}");
    }
    let other = recorded_id(
        &bench
            .tools
            .call(
                &granted,
                "record_deposit",
                &json!({ "account": "A1", "amount": 1, "date": "2019-06-05" }),
            )
            .await
            .expect("recorded"),
    );
    let refused = bench
        .tools
        .call(
            &granted,
            "replace_with_transfer",
            &json!({ "transactions": [other, withdrawal, deposit, purchase] }),
        )
        .await
        .expect_err("refused");
    assert_eq!(refused.code, "NotATransfer");
    let after = bench
        .accounts
        .get_account_journal(&a1, &JournalFilter::default())
        .await
        .expect("journal");
    assert_eq!(
        after.rows.len(),
        journal.rows.len() + 1,
        "only the deposit recorded here"
    );
}

// AGT-093 / AGT-047 — a full session replaces nothing, and a transfer whose parts do not fit
// is refused before anything is written.
#[tokio::test]
async fn agt_093_a_replacement_takes_places_of_the_limit() {
    use super::sessions::MAX_RECORDINGS;

    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let recording = session(&bench.connections).await;
    let (_, _, four) = four_steps_recorded_by_an_agent(&bench, &recording).await;
    let replacing = session(&bench.connections).await;
    let replace = json!({ "transactions": four });

    for _ in 0..MAX_RECORDINGS - 1 {
        replacing.count_recording();
    }
    assert_eq!(
        bench
            .tools
            .call(&replacing, "replace_with_transfer", &replace)
            .await
            .expect_err("two parts do not fit in one place")
            .code,
        "SessionLimitReached"
    );
    replacing.count_recording();
    assert_eq!(
        bench
            .tools
            .call(&replacing, "replace_with_transfer", &replace)
            .await
            .expect_err("no place left")
            .code,
        "SessionLimitReached"
    );
    for id in &four {
        assert!(bench
            .accounts
            .get_transaction_by_id(id)
            .await
            .expect("read")
            .is_some());
    }
}

// AGT-072 / AGT-093 — `preview_recording` does not take a replacement, and AGT-080's pointer
// names the two tools that change what an agent recorded.
#[tokio::test]
async fn agt_093_a_replacement_is_not_previewed_and_a_request_points_to_the_tools() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    let (_, _, four) = four_steps_recorded_by_an_agent(&bench, &granted).await;

    assert!(bench
        .tools
        .call(
            &granted,
            "preview_recording",
            &json!({ "tool": "replace_with_transfer", "arguments": { "transactions": four } }),
        )
        .await
        .is_err());
    let refused = bench
        .tools
        .call(
            &granted,
            "request_removal",
            &json!({ "transaction": four[0] }),
        )
        .await
        .expect_err("an agent recorded it");
    assert_eq!(refused.code, "NotTypedByOwner");
    for tool in ["cancel_recording", "correct_recording"] {
        assert!(refused.message.contains(tool), "{}", refused.message);
    }
}

/// AGT-014 — fails on a number that is not on the list of what counts things.
fn assert_no_figure_is_a_number(value: &Value, tool: &str) {
    match value {
        Value::Array(items) => items
            .iter()
            .for_each(|item| assert_no_figure_is_a_number(item, tool)),
        Value::Object(fields) => {
            for (name, field) in fields {
                assert!(
                    !field.is_number()
                        || crate::use_cases::transaction::shared::WHOLE_NUMBERS
                            .contains(&name.as_str()),
                    "{tool} answers {name} as a number: {field}"
                );
                assert!(
                    !name.ends_with("_micros"),
                    "{tool} names {name} after a scale"
                );
                assert_no_figure_is_a_number(field, tool);
            }
        }
        _ => {}
    }
}

#[tokio::test]
async fn agt_014_an_agent_records_back_what_it_read_unchanged() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    let call = |tool: &'static str, arguments: Value| {
        let (tools, granted) = (&bench.tools, &granted);
        async move { tools.call(granted, tool, &arguments).await }
    };
    call(
        "record_deposit",
        json!({ "account": "PEA", "amount": 2000, "date": "2019-01-15" }),
    )
    .await
    .expect("deposited");
    call(
        "record_purchase",
        json!({ "account": "PEA", "asset": "CW8", "quantity": "12.5", "price": "100.25", "date": "2019-03-01" }),
    )
    .await
    .expect("bought");

    let details = call("list_holdings", json!({ "account": "PEA" }))
        .await
        .expect("listed");
    let held = details["holdings"]
        .as_array()
        .expect("holdings")
        .iter()
        .find(|holding| holding["asset_reference"] == "CW8")
        .expect("CW8 held")
        .clone();
    assert_eq!(held["quantity"], "12.5");
    assert_eq!(held["average_price"], "100.25");

    let sold = call(
        "record_sale",
        json!({ "account": "PEA", "asset": "CW8", "quantity": held["quantity"],
            "price": held["average_price"], "date": "2019-04-01" }),
    )
    .await
    .expect("what was read is recorded back");
    assert_eq!(sold["transaction"]["quantity"], "12.5");
    assert_eq!(sold["transaction"]["unit_price"], "100.25");
}

#[tokio::test]
async fn agt_014_no_answer_carries_a_figure_as_a_number() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    let sale = json!({ "account": "PEA", "asset": "CW8", "quantity": "1", "price": "110", "date": "2019-04-01" });
    let purchase = json!({ "account": "PEA", "asset": "CW8", "quantity": "4", "price": "100.5", "date": "2019-03-01" });

    for (tool, arguments) in [
        (
            "record_deposit",
            json!({ "account": "PEA", "amount": 2000, "date": "2019-01-15" }),
        ),
        ("record_purchase", purchase),
        (
            "preview_recording",
            json!({ "tool": "record_sale", "arguments": sale }),
        ),
        ("record_sale", sale),
        (
            "record_price",
            json!({ "asset": "CW8", "price": "120.5", "date": "2019-05-01" }),
        ),
        ("portfolio_summary", json!({})),
        ("list_holdings", json!({ "account": "PEA" })),
        ("list_transactions", json!({ "account": "PEA" })),
        ("get_price", json!({ "asset": "CW8", "date": "2019-05-01" })),
        ("list_prices", json!({ "asset": "CW8" })),
        // AGT-103–105 (#887) — a rate is decimal text too.
        (
            "record_rate",
            json!({ "from": "USD", "to": "EUR", "rate": 0.92, "date": "2019-05-01" }),
        ),
        (
            "get_rate",
            json!({ "from": "USD", "to": "EUR", "date": "2019-05-01" }),
        ),
        ("list_rates", json!({ "from": "USD", "to": "EUR" })),
    ] {
        let answer = bench
            .tools
            .call(&granted, tool, &arguments)
            .await
            .unwrap_or_else(|refusal| panic!("{tool} refused: {}", refusal.message));
        assert_no_figure_is_a_number(&answer, tool);
    }
}

/// TRX-024B — a satoshi through an agent: recorded, read back, sold, a ninth decimal refused.
#[tokio::test]
async fn trx_024b_a_satoshi_is_recorded_read_back_and_sold_by_an_agent() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    let call = |tool: &'static str, arguments: Value| {
        let (tools, granted) = (&bench.tools, &granted);
        async move { tools.call(granted, tool, &arguments).await }
    };
    call(
        "record_deposit",
        json!({ "account": "PEA", "amount": 2000, "date": "2019-01-15" }),
    )
    .await
    .expect("deposited");
    let bought = call(
        "record_purchase",
        json!({ "account": "PEA", "asset": "CW8", "quantity": "0.00000002", "total": "1", "date": "2019-03-01" }),
    )
    .await
    .expect("bought");
    assert_eq!(bought["transaction"]["quantity"], "0.00000002");
    let sold = call(
        "record_sale",
        json!({ "account": "PEA", "asset": "CW8", "quantity": "0.00000001", "total": "1", "date": "2019-03-02" }),
    )
    .await
    .expect("sold, though below a millionth");
    assert_eq!(sold["transaction"]["quantity"], "0.00000001");

    let refused = call(
        "record_sale",
        json!({ "account": "PEA", "asset": "CW8", "quantity": "0.000000001", "total": "1", "date": "2019-03-03" }),
    )
    .await
    .expect_err("a ninth decimal");
    assert_eq!(refused.code, "InvalidFigure");
    let oversold = call(
        "record_sale",
        json!({ "account": "PEA", "asset": "CW8", "quantity": "1", "total": "1", "date": "2019-03-03" }),
    )
    .await
    .expect_err("more than held");
    assert_eq!(oversold.message, "only 0.00000001 held on that date, not 1");
}

/// TRX-024D, AGT-014 — a quantity sent back as it was read keeps every decimal.
#[tokio::test]
async fn agt_014_a_quantity_corrected_as_it_was_read_keeps_its_stored_decimals() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    let call = |tool: &'static str, arguments: Value| {
        let (tools, granted) = (&bench.tools, &granted);
        async move { tools.call(granted, tool, &arguments).await }
    };
    call(
        "record_deposit",
        json!({ "account": "PEA", "amount": 2000, "date": "2019-01-15" }),
    )
    .await
    .expect("deposited");
    let bought = call(
        "record_purchase",
        json!({ "account": "PEA", "asset": "CW8", "quantity": "1.234567", "price": "100", "date": "2019-03-01" }),
    )
    .await
    .expect("bought");
    let id = bought["transaction"]["id"].as_str().expect("an id");
    sqlx::query("UPDATE transactions SET quantity = 123456789 WHERE id = ?")
        .bind(id)
        .execute(&bench.pool)
        .await
        .expect("stored");

    let listed = call("list_transactions", json!({ "account": "PEA" }))
        .await
        .expect("listed");
    let read = listed["transactions"]
        .as_array()
        .expect("rows")
        .iter()
        .find(|row| row["id"] == id)
        .expect("the purchase")["quantity"]
        .clone();
    assert_eq!(read, "1.23456789");

    call(
        "correct_recording",
        json!({ "transaction": id, "quantity": read, "note": "kept" }),
    )
    .await
    .expect("corrected");
    let stored: i64 = sqlx::query_scalar("SELECT quantity FROM transactions WHERE id = ?")
        .bind(id)
        .fetch_one(&bench.pool)
        .await
        .expect("read");
    assert_eq!(stored, 123_456_789);
}

#[tokio::test]
async fn agt_014_a_percentage_reads_as_its_decimal() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    bench
        .tools
        .call(
            &granted,
            "record_opening_balance",
            &json!({ "account": "PEA", "asset": "CW8", "quantity": "2", "total_cost": "100", "date": "2019-03-01" }),
        )
        .await
        .expect("opened");
    bench
        .tools
        .call(
            &granted,
            "record_price",
            &json!({ "asset": "CW8", "price": "60", "date": "2019-03-01" }),
        )
        .await
        .expect("priced");

    let details = bench
        .tools
        .call(&granted, "list_holdings", &json!({ "account": "PEA" }))
        .await
        .expect("listed");
    let held = &details["holdings"][0];
    assert!(held.get("fee_rate_percent").is_some(), "{held}");
    assert!(held.get("fee_rate_percent_micros").is_none());
    // 120 held of 5,120 with the 5,000 of cash the seed deposited.
    assert_eq!(held["weight_pct"], "2.34375", "{held}");
}

// AGT-103 / AGT-104 (#887) — an agent reads a pair's rate at a date, as the Currency Rates
// view holds it, and records one marked `Agent`; the pair it names is followed from then on.
#[tokio::test]
async fn agt_103_104_an_agent_reads_and_records_a_currency_rate() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    let call = |tool: &'static str, arguments: Value| {
        let (tools, granted) = (&bench.tools, &granted);
        async move { tools.call(granted, tool, &arguments).await }
    };
    bench
        .currencies
        .record_currency_rate(
            "USD".to_string(),
            "EUR".to_string(),
            day("2026-03-02"),
            920_000,
        )
        .await
        .expect("the owner's rate");

    // The rate of the date or the closest earlier one, with its own date and its source.
    let read = call(
        "get_rate",
        json!({ "from": "usd", "to": "eur", "date": "2026-03-10" }),
    )
    .await
    .expect("read");
    assert_eq!(
        read,
        json!({ "status": "rated", "from": "USD", "to": "EUR", "date": "2026-03-10",
            "rate": { "date": "2026-03-02", "rate": "0.92", "source": "Manual" } })
    );
    // Before the first rate, and for the reverse pair: an answer, not a refusal.
    let before = call(
        "get_rate",
        json!({ "from": "USD", "to": "EUR", "date": "2026-03-01" }),
    )
    .await
    .expect("read");
    assert_eq!(
        (before["status"].clone(), before["rate"].clone()),
        (json!("no_rate"), Value::Null)
    );
    let reverse = call(
        "get_rate",
        json!({ "from": "EUR", "to": "USD", "date": "2026-03-10" }),
    )
    .await
    .expect("read");
    assert_eq!(reverse["status"], "no_rate");

    // The agent's rate wins on its date and is marked `Agent`.
    let recorded = call(
        "record_rate",
        json!({ "from": "usd", "to": "eur", "rate": "0.93", "date": "2026-03-02" }),
    )
    .await
    .expect("recorded");
    assert_eq!(
        recorded,
        json!({ "status": "recorded", "from": "USD", "to": "EUR",
            "rate": { "date": "2026-03-02", "rate": "0.93", "source": "Agent" } })
    );
    // A pair no one followed is declared by the write.
    call(
        "record_rate",
        json!({ "from": "CHF", "to": "EUR", "rate": 1.05, "date": "2026-03-02" }),
    )
    .await
    .expect("a new pair");
    let pairs = bench.currencies.list_currency_pairs().await.expect("pairs");
    assert!(pairs
        .iter()
        .any(|pair| pair.from_currency == "CHF" && pair.to_currency == "EUR"));

    // The rate's own refusals, and a read's.
    for (tool, arguments, code) in [
        ("get_rate", json!({ "from": "USD" }), "MissingArgument"),
        (
            "get_rate",
            json!({ "from": "XXQ", "to": "EUR" }),
            "InvalidCurrency",
        ),
        (
            "get_rate",
            json!({ "from": "EUR", "to": "eur" }),
            "IdentityPair",
        ),
        (
            "get_rate",
            json!({ "from": "USD", "to": "EUR", "date": "2999-01-01" }),
            "InvalidDate",
        ),
        (
            "record_rate",
            json!({ "from": "USD", "to": "EUR", "rate": "0" }),
            "NotPositive",
        ),
        (
            "record_rate",
            json!({ "from": "USD", "to": "EUR", "rate": "abc" }),
            "InvalidFigure",
        ),
        (
            "record_rate",
            json!({ "from": "USD", "to": "USD", "rate": "1" }),
            "IdentityPair",
        ),
        (
            "record_rate",
            json!({ "from": "USD", "to": "EUR", "rate": "1", "date": "2999-01-01" }),
            "DateInFuture",
        ),
        (
            "record_rate",
            json!({ "from": "USD", "to": "EUR", "rate": "1", "date": "2026-13-01" }),
            "InvalidDateFormat",
        ),
        (
            "record_rate",
            json!({ "from": "USD", "to": "EUR" }),
            "MissingArgument",
        ),
        (
            "record_rate",
            json!({ "from": "USD", "to": "EUR", "rate": "1", "date": 20260301 }),
            "InvalidArguments",
        ),
        (
            "record_rate",
            json!({ "from": "XXQ", "to": "EUR", "rate": "1" }),
            "InvalidCurrency",
        ),
        (
            "record_rate",
            json!({ "from": "USD", "to": "EUR", "rate": "2000000000000" }),
            "RateOutOfRange",
        ),
        (
            "get_rate",
            json!({ "from": "USD", "to": "EUR", "date": 20260301 }),
            "InvalidDate",
        ),
    ] {
        let refusal = call(tool, arguments.clone()).await.expect_err("refused");
        assert_eq!(refusal.code, code, "{tool} {arguments}");
    }

    // AGT-052 — an answered read counts as one of the session's reads; a rate is no
    // transaction, so the window is told of none.
    let reads = bench.connections.sessions().remove(0).reads;
    call("get_rate", json!({ "from": "USD", "to": "EUR" }))
        .await
        .expect("read");
    let session = bench.connections.sessions().remove(0);
    assert_eq!(session.reads, reads + 1);
    assert_eq!(session.recordings, 0);

    // AGT-047 — the two rates took two places of the session's limit: the rest filled, the
    // next rate is refused.
    for _ in 2..super::sessions::MAX_RECORDINGS {
        granted.count_recording();
    }
    let past_the_limit = call(
        "record_rate",
        json!({ "from": "USD", "to": "EUR", "rate": "0.9", "date": "2026-03-03" }),
    )
    .await
    .expect_err("refused");
    assert_eq!(past_the_limit.code, "SessionLimitReached");
}

// AGT-105 (#887) — a pair's rates over a period, oldest first, one page at a time.
#[tokio::test]
async fn agt_105_an_agent_lists_a_pairs_rates_over_a_period() {
    use super::tools::RATES_PER_PAGE;

    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    let call = |tool: &'static str, arguments: Value| {
        let (tools, granted) = (&bench.tools, &granted);
        async move { tools.call(granted, tool, &arguments).await }
    };
    let none = call("list_rates", json!({ "from": "USD", "to": "EUR" }))
        .await
        .expect("answered");
    assert_eq!(
        (
            none["total"].clone(),
            none["pages"].clone(),
            none["rates"].clone()
        ),
        (json!(0), json!(0), json!([]))
    );

    let first_day = jiff::civil::date(2020, 1, 1);
    let days: Vec<String> = (0..=RATES_PER_PAGE as i64)
        .map(|offset| (first_day + jiff::Span::new().days(offset)).to_string())
        .collect();
    for on in days.iter().rev() {
        bench
            .currencies
            .record_currency_rate("USD".to_string(), "EUR".to_string(), day(on), 900_000)
            .await
            .expect("a rate");
    }
    let first = call("list_rates", json!({ "from": "usd", "to": "eur" }))
        .await
        .expect("listed");
    assert_eq!(first["total"], json!(days.len()));
    assert_eq!(first["pages"], 2);
    assert_eq!(first["rates"][0]["date"], days[0].as_str());
    assert_eq!(first["rates"][0]["source"], "Manual");
    let second = call(
        "list_rates",
        json!({ "from": "USD", "to": "EUR", "page": 2 }),
    )
    .await
    .expect("listed");
    assert_eq!(second["rates"].as_array().expect("rates").len(), 1);
    let past = call(
        "list_rates",
        json!({ "from": "USD", "to": "EUR", "page": 3 }),
    )
    .await
    .expect("a page past the last is answered");
    assert_eq!(past["rates"], json!([]));
    let future = call(
        "list_rates",
        json!({ "from": "USD", "to": "EUR", "from_date": "2999-01-01" }),
    )
    .await
    .expect("future bounds are not refused");
    assert_eq!(future["total"], 0);

    let bounded = call(
        "list_rates",
        json!({ "from": "USD", "to": "EUR", "from_date": days[2], "to_date": days[4] }),
    )
    .await
    .expect("listed");
    assert_eq!(bounded["total"], 3);
    let inverted = call(
        "list_rates",
        json!({ "from": "USD", "to": "EUR", "from_date": days[4], "to_date": days[2] }),
    )
    .await
    .expect("not refused");
    assert_eq!(inverted["total"], 0);
    for (arguments, code) in [
        (
            json!({ "from": "USD", "to": "EUR", "from_date": 3 }),
            "InvalidDate",
        ),
        (
            json!({ "from": "USD", "to": "EUR", "page": "2" }),
            "InvalidArguments",
        ),
        (json!({ "from": "USD", "to": "USD" }), "IdentityPair"),
    ] {
        let refusal = call("list_rates", arguments.clone())
            .await
            .expect_err("refused");
        assert_eq!(refusal.code, code, "{arguments}");
    }
}

// AGT-106 (#888) — an agent reads an account's and the portfolio's performance by period:
// the window's own read, figures as text, never a second computation.
#[tokio::test]
async fn agt_106_an_agent_reads_the_performance_the_window_shows() {
    use crate::core::today::reading_at;
    use crate::use_cases::performance::global_performance::GlobalPerformanceUseCase;
    use crate::use_cases::transaction::shared::figures_as_text;

    let today = jiff::civil::date(2026, 12, 31);
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    let call = |tool: &'static str, arguments: Value| {
        let (tools, granted) = (&bench.tools, &granted);
        async move { reading_at(today, tools.call(granted, tool, &arguments)).await }
    };
    let window = GlobalPerformanceUseCase::new(
        Arc::clone(&bench.accounts) as Arc<AccountService>,
        Arc::clone(&bench.assets) as Arc<dyn AssetServiceContract>,
        Arc::clone(&bench.currencies),
    );
    let account_id = bench
        .accounts
        .get_all()
        .await
        .expect("accounts")
        .remove(0)
        .id;

    // An account's, as the window reads it.
    let read = call("get_performance", json!({ "account": "pea" }))
        .await
        .expect("read");
    let shown = figures_as_text(
        serde_json::to_value(
            reading_at(
                today,
                window.get_global_performance(Some(&account_id), None),
            )
            .await
            .expect("the window's read"),
        )
        .expect("json"),
    );
    assert_eq!(read["status"], "read");
    assert_eq!(read["account"], "PEA");
    assert_eq!(read["currency"], shown["currency"]);
    assert_eq!(read["yearly"], shown["yearly"]);
    assert_eq!(read["monthly"], shown["monthly"]);
    assert_eq!(read["yearly"][0]["year"], json!(2026));
    assert!(read["yearly"][0]["end_value"].is_string());

    // TRF-076A — no read is scoped to an account's cash: nothing shows a cash transfer as its flow.
    let cash = call(
        "get_performance",
        json!({ "account": "pea", "asset": "Cash EUR" }),
    )
    .await
    .expect_err("no tool names the cash as an asset");
    assert_eq!(cash.code, "AssetNotFound");

    // The portfolio's, with no account.
    let portfolio = call("get_performance", json!({})).await.expect("read");
    let whole = figures_as_text(
        serde_json::to_value(
            reading_at(today, window.get_global_performance(None, None))
                .await
                .expect("the window's read"),
        )
        .expect("json"),
    );
    assert_eq!(portfolio["account"], Value::Null);
    assert_eq!(portfolio["yearly"], whole["yearly"]);

    // One year's rows only.
    let one_year = call("get_performance", json!({ "account": "PEA", "year": 2026 }))
        .await
        .expect("read");
    assert!(one_year["monthly"]
        .as_array()
        .expect("rows")
        .iter()
        .all(|row| row["year"] == 2026));
    let none = call("get_performance", json!({ "account": "PEA", "year": 2019 }))
        .await
        .expect("read");
    assert_eq!(none["yearly"], json!([]));

    // AGT-106 — the reason the lifetime metrics are absent names the opening balance by
    // the account's name and the asset's reference.
    call("add_account", json!({ "name": "Gift", "currency": "EUR" }))
        .await
        .expect("an account");
    call(
        "record_opening_balance",
        json!({ "account": "Gift", "asset": "CW8", "quantity": "1", "total_cost": "0", "date": "2026-01-05" }),
    )
    .await
    .expect("an opening balance at no cost");
    let gift = call("get_performance", json!({ "account": "Gift" }))
        .await
        .expect("read");
    assert_eq!(
        gift["lifetime_unavailable"],
        json!({ "reason": "ZeroCostOpeningBalance", "account": "Gift", "asset": "CW8", "date": "2026-01-05" })
    );
    let scoped = call(
        "get_performance",
        json!({ "account": "PEA", "asset": "cw8" }),
    )
    .await
    .expect("read");
    assert_eq!(scoped["asset"], "CW8");

    // AGT-106 — a year to come keeps no row; an argument the tool does not know is ignored;
    // an answered read counts as one (AGT-052).
    let later = call(
        "get_performance",
        json!({ "account": "PEA", "year": 2999, "colour": "red" }),
    )
    .await
    .expect("read");
    assert_eq!(later["yearly"], json!([]));
    let reads = bench.connections.sessions().remove(0).reads;
    call("get_performance", json!({ "account": "PEA" }))
        .await
        .expect("read");
    assert_eq!(bench.connections.sessions().remove(0).reads, reads + 1);

    for (arguments, code) in [
        (json!({ "account": "Nowhere" }), "AccountNotFound"),
        (json!({ "account": "  " }), "InvalidArguments"),
        (json!({ "account": "PEA", "asset": "" }), "InvalidArguments"),
        (json!({ "asset": 7 }), "InvalidArguments"),
        (
            json!({ "account": "PEA", "asset": "NOPE" }),
            "AssetNotFound",
        ),
        (
            json!({ "account": "PEA", "year": "2026" }),
            "InvalidArguments",
        ),
        (json!({ "account": 3 }), "InvalidArguments"),
    ] {
        let refusal = call("get_performance", arguments.clone())
            .await
            .expect_err("refused");
        assert_eq!(refusal.code, code, "{arguments}");
    }
}

// DEM-032-E1 — while the demo is open, an AI agent's call is refused and its session stays
// open; once the demo is left, its calls are answered again.
#[tokio::test(flavor = "multi_thread")]
async fn dem_032_e1_a_call_is_refused_while_the_demo_is_open() {
    use crate::demo::{DemoPortfolio, PortfolioSwitch};
    let data_dir = tempfile::tempdir().expect("tempdir");
    let demo_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let switch = Arc::new(PortfolioSwitch::default());
    let tools = AgentTools::new(
        Arc::clone(&bench.accounts) as _,
        Arc::clone(&bench.assets) as _,
        Arc::clone(&bench.currencies),
        Arc::clone(&bench.transactions),
        Arc::clone(&bench.fee_schedules),
        Arc::clone(&bench.connections),
    )
    .with_demo_switch(Arc::clone(&switch));
    let demo = DemoPortfolio::new(
        Arc::clone(&switch),
        demo_dir.path().to_path_buf(),
        Arc::clone(&bench.currencies),
    );
    let granted = session(&bench.connections).await;

    demo.open(None).await.expect("opened");
    let refused = tools
        .call(&granted, "list_accounts", &json!({}))
        .await
        .expect_err("refused");
    assert_eq!(refused.code, "DemoOpen");

    demo.leave().expect("left");
    let answered = tools
        .call(&granted, "list_accounts", &json!({}))
        .await
        .expect("answered");
    assert_eq!(answered[0]["name"], "PEA");
}

// FST-021-E1 — while the demo is open, the first steps still read the user's portfolio: the
// services the window's use case is built on are the user's, not the demo's.
#[tokio::test(flavor = "multi_thread")]
async fn fst_021_e1_the_first_steps_read_the_users_portfolio_while_the_demo_is_open() {
    use crate::demo::{DemoPortfolio, PortfolioSwitch};
    use crate::use_cases::portfolio::first_steps::FirstStepsUseCase;
    let data_dir = tempfile::tempdir().expect("tempdir");
    let demo_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let first_steps = FirstStepsUseCase::new(
        Arc::clone(&bench.accounts) as _,
        Arc::clone(&bench.assets) as _,
        Arc::new(|| false),
        Arc::new(crate::core::PortfolioStore::new(
            bench.pool.clone(),
            data_dir.path().to_path_buf(),
            "0.29.0",
        )),
    );
    let demo = DemoPortfolio::new(
        Arc::new(PortfolioSwitch::default()),
        demo_dir.path().to_path_buf(),
        Arc::clone(&bench.currencies),
    );
    let before = first_steps.read().await;

    demo.open(None).await.expect("opened");
    let during = first_steps.read().await;
    demo.leave().expect("left");

    assert!(before.account, "the bench's portfolio holds its PEA");
    assert_eq!(during, before);
}

// ACC-041-E1, ACC-041-E2 — once the portfolio is German, an account without a country of its
// own reads as German and a French PEA stays French; ACC-041G-E1 — no AI agent tool sets the
// portfolio's country; DEM-011, ACC-041B — a German portfolio is offered its
// country's demo, a Belgian one none.
#[tokio::test(flavor = "multi_thread")]
async fn acc_041_the_portfolio_country_reaches_accounts_agents_and_the_demo() {
    use crate::demo::error::DemoError;
    use crate::demo::{DemoPortfolio, PortfolioSwitch};
    let data_dir = tempfile::tempdir().expect("tempdir");
    let demo_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    let granted = session(&bench.connections).await;
    bench
        .tools
        .call(
            &granted,
            "add_account",
            &json!({ "name": "PEA FR", "currency": "EUR", "country": "FR", "wrapper": "fr_pea" }),
        )
        .await
        .expect("created");

    bench
        .currencies
        .set_portfolio_country("DE")
        .await
        .expect("set");

    let listed = bench
        .tools
        .call(&granted, "list_accounts", &json!({}))
        .await
        .expect("listed");
    let field_of = |name: &str, field: &str| {
        listed
            .as_array()
            .and_then(|rows| rows.iter().find(|row| row["name"] == name))
            .map(|row| row[field].clone())
    };
    assert_eq!(field_of("PEA", "country"), Some(json!("DE")));
    assert_eq!(field_of("PEA FR", "country"), Some(json!("FR")));
    assert_eq!(field_of("PEA FR", "wrapper"), Some(json!("fr_pea")));

    assert!(super::definitions::definitions()
        .iter()
        .all(|tool| !tool.name.contains("country")));

    let demo = DemoPortfolio::new(
        Arc::new(PortfolioSwitch::default()),
        demo_dir.path().to_path_buf(),
        Arc::clone(&bench.currencies),
    );
    assert!(demo.state("de").await.available);
    bench
        .currencies
        .set_portfolio_country("BE")
        .await
        .expect("set");
    assert!(!demo.state("de").await.available);
    assert_eq!(demo.open(None).await, Err(DemoError::NotAvailable));
}
