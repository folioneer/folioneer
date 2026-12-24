//! What ends an allowed agent's session: another profile in use (AGT-100B, AGT-100D), the
//! setting switched off (AGT-035).

use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use tokio::sync::{oneshot, Notify};

use super::end_to_end_tests::{
    application, call, owner_answers, session, text, workbench, LiveClient, Workbench,
};
use super::gate::AgentGate;
use super::requests::AgentConnectionRequest;
use super::restore::ServedAgents;
use super::server::ToolRunner;
use super::sessions::{AgentConnections, Granted};
use super::tools::Refusal;
use super::under_way::{serving, spawn_until_recorded};
use crate::context::profile::{
    within_profile, ProfileError, ProfileService, SqliteProfileRepository, DEFAULT_PROFILE_ID,
};
use crate::use_cases::portfolio::profile_in_use::ProfileInUseUseCase;

fn profiles_of(bench: &Workbench) -> (Arc<ProfileService>, ProfileInUseUseCase) {
    let profiles = Arc::new(ProfileService::new(Box::new(SqliteProfileRepository::new(
        bench.pool.clone(),
    ))));
    let agents = Arc::new(ServedAgents::new(Arc::clone(&bench.connections)));
    let in_use = ProfileInUseUseCase::new(Arc::clone(&profiles), agents);
    (profiles, in_use)
}

async fn waiting(connections: &AgentConnections) -> AgentConnectionRequest {
    for _ in 0..400 {
        if let Some(request) = connections.requests().into_iter().next() {
            return request;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("no connection request arrived");
}

/// How many transactions the default profile's account holds, whatever the profile in use.
async fn transactions(bench: &Workbench) -> usize {
    within_profile(DEFAULT_PROFILE_ID.to_string(), async {
        let accounts = bench.accounts.get_all().await.expect("accounts");
        bench
            .accounts
            .get_all_transactions_for_account(&accounts[0].id)
            .await
            .expect("transactions")
            .len()
    })
    .await
}

// AGT-S15 — another profile chosen, the agent's session and the request of another one end;
// what was recorded stays, and the agent allowed again works in the new profile.
#[tokio::test(flavor = "multi_thread")]
async fn agt_s15_another_profile_ends_the_sessions() {
    let data_dir = tempfile::tempdir().expect("data folder");
    let bench = workbench(data_dir.path()).await;
    let (profiles, in_use) = profiles_of(&bench);
    let parents = profiles.create("Parents").await.expect("created").id;
    let held = transactions(&bench).await;
    let granted = session(&bench.connections).await;
    bench
        .tools
        .call(
            &granted,
            "record_deposit",
            &json!({ "account": "PEA", "date": "2026-02-01", "amount": 100 }),
        )
        .await
        .expect("recorded");
    let asking = Arc::clone(&bench.connections);
    let also_asked = tokio::spawn(async move { asking.ask("other").await });
    waiting(&bench.connections).await;

    in_use.choose(&parents).await.expect("chosen");

    assert!(bench.connections.sessions().is_empty());
    assert!(bench.connections.begin_call(granted.session_id).is_none());
    let also = also_asked.await.expect("asked");
    assert!(also.is_none());
    assert_eq!(transactions(&bench).await, held + 1);

    let asking = Arc::clone(&bench.connections);
    let tools = Arc::new(bench.tools);
    let asked = tokio::spawn(async move {
        asking
            .ask_in_profile("claude-code", tools.profile_in_use())
            .await
    });
    let request = waiting(&bench.connections).await.id;
    assert!(bench.connections.answer(request, true));
    let again = asked.await.expect("asked").expect("granted");
    assert_eq!(again.profile_id, parents);
}

// AGT-100D — a recording under way as the profile changes ends before the choice returns, and
// the owner's setting is left as it was: switched off meanwhile, it stays off.
#[tokio::test(flavor = "multi_thread")]
async fn agt_100d_the_change_waits_for_the_recording_under_way() {
    let data_dir = tempfile::tempdir().expect("data folder");
    let bench = workbench(data_dir.path()).await;
    let (profiles, in_use) = profiles_of(&bench);
    let parents = profiles.create("Parents").await.expect("created").id;
    let granted = session(&bench.connections).await;
    let call = bench
        .connections
        .begin_call(granted.session_id)
        .expect("a call");
    let (finish, finished) = oneshot::channel::<()>();
    serving(call, async {
        spawn_until_recorded(async move {
            let _ = finished.await;
        });
    })
    .await;

    let mut choosing = tokio::spawn(async move { in_use.choose(&parents).await });
    let early = tokio::time::timeout(Duration::from_millis(200), &mut choosing).await;
    assert!(early.is_err(), "the recording is under way");
    assert!(bench.connections.sessions().is_empty());
    bench.connections.end_all();
    finish.send(()).expect("finishing");
    tokio::time::timeout(Duration::from_secs(5), choosing)
        .await
        .expect("the recording ended")
        .expect("joined")
        .expect("chosen");

    assert!(bench.connections.ask("claude-code").await.is_none());
}

// AGT-100 / AGT-100D — a session opened in a profile that is no longer the one in use is
// ended at once.
#[tokio::test(flavor = "multi_thread")]
async fn agt_100d_a_session_opened_during_the_change_is_ended() {
    let data_dir = tempfile::tempdir().expect("data folder");
    let bench = workbench(data_dir.path()).await;
    let kept = session(&bench.connections).await;
    let mut late = session(&bench.connections).await;
    late.profile_id = "p-before".to_string();

    let kept = bench
        .tools
        .in_profile_in_use(kept, &bench.connections)
        .await;
    let late = bench
        .tools
        .in_profile_in_use(late, &bench.connections)
        .await;

    assert!(late.is_none());
    let open: Vec<u32> = bench.connections.sessions().iter().map(|s| s.id).collect();
    assert_eq!(kept.map(|kept| vec![kept.session_id]), Some(open));
}

// AGT-100D — a choice refused, the profile in use chosen again and another profile removed
// end no session.
#[tokio::test(flavor = "multi_thread")]
async fn agt_100d_a_profile_in_use_unchanged_ends_no_session() {
    let data_dir = tempfile::tempdir().expect("data folder");
    let bench = workbench(data_dir.path()).await;
    let (profiles, in_use) = profiles_of(&bench);
    let empty = profiles.create("Test").await.expect("created").id;
    session(&bench.connections).await;

    let refused = in_use.choose("nope").await;
    assert!(matches!(refused, Err(ProfileError::ProfileNotFound { .. })));
    let kept = in_use.remove(DEFAULT_PROFILE_ID).await;
    assert!(matches!(kept, Err(ProfileError::DefaultProfileKept)));
    in_use.choose(DEFAULT_PROFILE_ID).await.expect("the same");
    in_use.remove(&empty).await.expect("removed");

    assert_eq!(bench.connections.sessions().len(), 1);
}

// AGT-S17 — the profile in use removed, the sessions end and the default one is in use.
#[tokio::test(flavor = "multi_thread")]
async fn agt_s17_removing_the_profile_in_use_ends_the_sessions() {
    let data_dir = tempfile::tempdir().expect("data folder");
    let bench = workbench(data_dir.path()).await;
    let (profiles, in_use) = profiles_of(&bench);
    let test = profiles.create("Test").await.expect("created").id;
    in_use.choose(&test).await.expect("chosen");
    session(&bench.connections).await;

    in_use.remove(&test).await.expect("removed");

    assert!(bench.connections.sessions().is_empty());
    let now = profiles.in_use().await.expect("read");
    assert_eq!(now, DEFAULT_PROFILE_ID);
}

// AGT-022 / AGT-035 — the setting switched off ends the session of an agent already
// allowed, and its next call gets nothing of the portfolio.
#[tokio::test]
async fn agt_035_the_setting_switched_off_ends_an_allowed_session() {
    let data_dir = tempfile::tempdir().expect("data folder");
    let gate = application(data_dir.path()).await;
    gate.allow(true).expect("allowed");
    let owner = owner_answers(&gate, true);
    let mut client = LiveClient::start(data_dir.path());
    let list = |id| serde_json::from_str(&call(id, "list_accounts", json!({}))).expect("json");
    client.say(list(1)).await;
    let before = client.heard().await;
    owner.await.expect("owner");
    assert!(text(&before).contains("PEA"));

    gate.allow(false).expect("switched off");

    assert!(gate.connections().sessions().is_empty());
    client.say(list(2)).await;
    let after = client.heard().await;
    assert_eq!(after["result"]["isError"], true);
    assert!(!after.to_string().contains("PEA"));
}

// AGT-S29 / AGT-035 / AGT-082 — agents switched off while a removal waits for the owner: the
// agent is told it was refused before its connection ends, and the transaction stays.
#[tokio::test]
async fn agt_s29_agents_switched_off_while_a_removal_waits_tell_the_agent() {
    let data_dir = tempfile::tempdir().expect("data folder");
    let gate = application(data_dir.path()).await;
    gate.allow(true).expect("allowed");
    let owner = owner_answers(&gate, true);
    let mut client = LiveClient::start(data_dir.path());
    let send =
        |id, tool: &str, arguments| serde_json::from_str(&call(id, tool, arguments)).expect("json");
    let listing = json!({ "account": "PEA" });
    client
        .say(send(1, "list_transactions", listing.clone()))
        .await;
    let listed: serde_json::Value =
        serde_json::from_str(text(&client.heard().await)).expect("a JSON result");
    owner.await.expect("owner");
    let typed = listed["transactions"][0]["id"].clone();
    client
        .say(send(2, "request_removal", json!({ "transaction": typed })))
        .await;
    for _ in 0..400 {
        if !gate.connections().removals().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert_eq!(gate.connections().removals().len(), 1);

    gate.allow(false).expect("switched off");

    let told = client.heard().await;
    assert_eq!(told["result"]["isError"], true);
    assert_eq!(text(&told), "the owner did not remove this transaction");
    assert!(gate.connections().sessions().is_empty());

    client
        .say(send(3, "list_transactions", listing.clone()))
        .await;
    assert_eq!(text(&client.heard().await), super::bridge::CLOSED);

    gate.allow(true).expect("allowed again");
    let owner = owner_answers(&gate, true);
    client.say(send(4, "list_transactions", listing)).await;
    let after: serde_json::Value =
        serde_json::from_str(text(&client.heard().await)).expect("a JSON result");
    owner.await.expect("owner");
    assert_eq!(after["transactions"], listed["transactions"]);
}

/// A tool whose refusal comes a moment after its session ended.
struct SlowToRefuse {
    connections: Arc<AgentConnections>,
    /// Told once the call runs.
    started: Arc<Notify>,
}

#[async_trait::async_trait]
impl ToolRunner for SlowToRefuse {
    async fn run(
        &self,
        _granted: &Granted,
        _tool: &str,
        _arguments: &serde_json::Value,
    ) -> Result<serde_json::Value, Refusal> {
        self.started.notify_one();
        while !self.connections.sessions().is_empty() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
        Err(Refusal {
            code: "RemovalRefused".to_string(),
            message: "not removed".to_string(),
        })
    }

    fn answers_now(&self) -> Result<(), Refusal> {
        Ok(())
    }

    async fn profile_in_use(&self) -> Option<String> {
        Some(DEFAULT_PROFILE_ID.to_string())
    }
}

// AGT-035 / AGT-082 — agents switched off, a connection ends only once the call it was running
// is answered, however long the answer takes to come within the time given.
#[tokio::test]
async fn agt_035_the_last_answer_is_given_before_the_connection_ends() {
    let data_dir = tempfile::tempdir().expect("data folder");
    let connections = Arc::new(AgentConnections::new(|| {}));
    let started = Arc::new(Notify::new());
    let gate = Arc::new(AgentGate::new(
        data_dir.path().to_path_buf(),
        Arc::clone(&connections),
        Arc::new(SlowToRefuse {
            connections: Arc::clone(&connections),
            started: Arc::clone(&started),
        }),
    ));
    gate.allow(true).expect("allowed");
    let owner = owner_answers(&gate, true);
    let mut client = LiveClient::start(data_dir.path());
    let asked = call(1, "request_removal", json!({ "transaction": "t1" }));
    client
        .say(serde_json::from_str(&asked).expect("json"))
        .await;
    owner.await.expect("owner");
    started.notified().await;

    gate.allow(false).expect("switched off");

    assert_eq!(text(&client.heard().await), "not removed");
}

// AGT-035 — a connection that asked for nothing yet ends as agents are switched off.
#[tokio::test]
async fn agt_035_a_connection_that_asked_nothing_ends_with_the_setting() {
    use tokio::io::AsyncReadExt;
    let data_dir = tempfile::tempdir().expect("data folder");
    let gate = application(data_dir.path()).await;
    gate.allow(true).expect("allowed");
    let mut silent = super::channel::reach(data_dir.path())
        .await
        .expect("reached");
    tokio::time::sleep(Duration::from_millis(50)).await;

    gate.allow(false).expect("switched off");

    let ended = tokio::time::timeout(Duration::from_secs(1), silent.read(&mut [0; 1])).await;
    assert!(matches!(ended, Ok(Ok(0))), "{ended:?}");
}
