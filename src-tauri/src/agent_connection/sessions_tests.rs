use super::*;
use crate::agent_connection::requests::{
    AccountShown, AgentConnectionRequest, ArchivingAnswer, ChangeAnswer, RemovalAnswer,
    TransactionShown, MAX_REQUESTS,
};
use crate::context::account::entered;
use crate::shared::domain::iso_date::day;
use crate::use_cases::transaction::correction::CorrectionFields;
use std::time::Duration;
use tokio::sync::oneshot;

fn counted() -> (Arc<AgentConnections>, Arc<AtomicU32>) {
    let changes = Arc::new(AtomicU32::new(0));
    let seen = Arc::clone(&changes);
    let connections = Arc::new(AgentConnections::new(move || {
        seen.fetch_add(1, Ordering::SeqCst);
    }));
    connections.admit();
    (connections, changes)
}

async fn waiting(connections: &AgentConnections) -> AgentConnectionRequest {
    for _ in 0..200 {
        if let Some(request) = connections.requests().into_iter().next() {
            return request;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("no request arrived");
}

// AGT-100 / AGT-100A — the session keeps the profile read right after the yes; a profile
// that cannot be read opens no session.
#[tokio::test]
async fn agt_100a_an_unreadable_profile_opens_no_session() {
    let (connections, _) = counted();
    let asking = Arc::clone(&connections);
    let asked = tokio::spawn(async move {
        asking
            .ask_in_profile("claude-code", async { Some("p-1".to_string()) })
            .await
    });
    let request = waiting(&connections).await;
    connections.answer(request.id, true);
    assert_eq!(
        asked.await.expect("asked").expect("granted").profile_id,
        "p-1"
    );

    let asking = Arc::clone(&connections);
    let asked = tokio::spawn(async move { asking.ask_in_profile("other", async { None }).await });
    let request = waiting(&connections).await;
    connections.answer(request.id, true);
    assert!(asked.await.expect("asked").is_none());
    assert_eq!(connections.sessions().len(), 1);
}

// AGT-030 / AGT-032 — a connection waits for the owner's answer: allowed, it opens a
// session under the client's name; refused, it opens none. Each step tells the window.
#[tokio::test]
async fn agt_030_a_connection_waits_for_the_owner_and_a_refusal_opens_nothing() {
    let (connections, changes) = counted();

    let asking = Arc::clone(&connections);
    let asked = tokio::spawn(async move { asking.ask("claude-code").await });
    let request = waiting(&connections).await;
    assert_eq!(request.client, "claude-code");
    assert!(connections.sessions().is_empty());
    assert!(!asked.is_finished());

    assert!(connections.answer(request.id, true));
    let granted = asked.await.expect("asked").expect("granted");
    assert_eq!(
        connections.sessions(),
        vec![AgentSession {
            id: granted.session_id,
            client: "claude-code".to_string(),
            calls: 0,
            started_at: granted.started_at.clone(),
            reads: 0,
            recordings: 0,
            transactions_recorded: 0,
            last_recording: None,
            accounts_added: 0,
            last_account: None,
            assets_added: 0,
            last_asset: None,
        }]
    );
    assert!(connections.requests().is_empty());
    assert_eq!(changes.load(Ordering::SeqCst), 3);

    let asking = Arc::clone(&connections);
    let asked = tokio::spawn(async move { asking.ask("other").await });
    let request = waiting(&connections).await;
    assert!(connections.answer(request.id, false));
    assert!(asked.await.expect("asked").is_none());
    assert_eq!(connections.sessions().len(), 1);
    assert!(!connections.answer(request.id, true));
}

// AGT-030 — a client that goes away before the answer takes its request with it.
#[tokio::test]
async fn agt_030_a_request_whose_asker_left_is_withdrawn() {
    let (connections, _) = counted();
    let asking = Arc::clone(&connections);
    let asked = tokio::spawn(async move { asking.ask("claude-code").await });
    waiting(&connections).await;

    asked.abort();
    let _ = asked.await;

    assert!(connections.requests().is_empty());
    assert!(connections.sessions().is_empty());
}

// AGT-033 / AGT-034 / AGT-035 — calls are counted per session; ending a session tells
// the connection serving it; ending all refuses who waits and ends who is connected.
#[tokio::test]
async fn agt_034_ending_a_session_tells_its_connection() {
    let (connections, _) = counted();
    let asking = Arc::clone(&connections);
    let asked = tokio::spawn(async move { asking.ask("claude-code").await });
    let request = waiting(&connections).await;
    connections.answer(request.id, true);
    let granted = asked.await.expect("asked").expect("granted");

    assert!(connections.begin_call(granted.session_id).is_some());
    assert!(connections.begin_call(granted.session_id).is_some());
    assert!(connections.begin_call(999).is_none());
    assert_eq!(connections.sessions()[0].calls, 2);

    assert!(connections.end(granted.session_id));
    tokio::time::timeout(Duration::from_secs(1), granted.ended.notified())
        .await
        .expect("the connection is told");
    assert!(connections.sessions().is_empty());
    assert!(!connections.end(granted.session_id));

    let asking = Arc::clone(&connections);
    let waiting_one = tokio::spawn(async move { asking.ask("waits").await });
    waiting(&connections).await;
    connections.end_all();
    assert!(waiting_one.await.expect("asked").is_none());
    assert!(connections.requests().is_empty());
    connections.end_all();
}

// AGT-047 — a session records up to its limit and no further.
#[tokio::test]
async fn agt_047_a_session_records_up_to_its_limit() {
    let (connections, _) = counted();
    let asking = Arc::clone(&connections);
    let asked = tokio::spawn(async move { asking.ask("claude-code").await });
    let request = waiting(&connections).await;
    connections.answer(request.id, true);
    let granted = asked.await.expect("asked").expect("granted");
    assert_eq!(granted.client, "claude-code");
    assert_eq!(granted.key.len(), 36);

    for _ in 0..MAX_RECORDINGS {
        assert!(granted.may_record_one_more());
        granted.count_recording();
    }
    assert!(!granted.may_record_one_more());
    // The count is the session's, shared by every handle on it.
    assert!(!granted.clone().may_record_one_more());
}

// AGT-035 / AGT-038 — nobody is asked for while agents are not admitted, nor beyond the
// number that may wait at once; a yes that arrives after the setting went off opens
// no session.
#[tokio::test]
async fn agt_038_nobody_is_asked_for_beyond_the_limit_or_while_not_admitted() {
    let (connections, changes) = counted();
    let mut waiting_ones = Vec::new();
    for index in 0..MAX_REQUESTS {
        let asking = Arc::clone(&connections);
        waiting_ones.push(tokio::spawn(async move {
            asking.ask(&format!("agent-{index}")).await
        }));
    }
    for _ in 0..200 {
        if connections.requests().len() == MAX_REQUESTS {
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert_eq!(connections.requests().len(), MAX_REQUESTS);
    assert!(connections.ask("one-too-many").await.is_none());
    assert_eq!(connections.requests().len(), MAX_REQUESTS);

    connections.end_all();
    for waiting_one in waiting_ones {
        assert!(waiting_one.await.expect("asked").is_none());
    }
    let before = changes.load(Ordering::SeqCst);
    assert!(connections
        .ask("after-the-setting-went-off")
        .await
        .is_none());
    assert_eq!(changes.load(Ordering::SeqCst), before, "nothing was shown");

    connections.notify();
    assert_eq!(changes.load(Ordering::SeqCst), before + 1);
}

async fn granted(connections: &Arc<AgentConnections>, client: &str) -> Granted {
    let asking = Arc::clone(connections);
    let client = client.to_string();
    let asked = tokio::spawn(async move { asking.ask(&client).await });
    let request = waiting(connections).await;
    assert!(connections.answer(request.id, true));
    asked.await.expect("asked").expect("granted")
}

fn shown(id: &str) -> TransactionShown {
    TransactionShown {
        id: id.to_string(),
        date: day("2026-01-02"),
        account: "PEA".to_string(),
        currency: "EUR".to_string(),
        kind: TransactionType::Deposit,
        asset_name: None,
        asset_reference: None,
        quantity: "5000".to_string(),
        received_currency: None,
        amount: 5_000_000_000,
        unit_price: 1_000_000,
        fees: 0,
        exchange_rate: 1_000_000,
        note: None,
    }
}

fn fields() -> CorrectionFields {
    CorrectionFields {
        date: entered("2026-01-03"),
        quantity: 4_000_000_000,
        unit_price: 1_000_000,
        currency: None,
        exchange_rate: Some(1_000_000),
        fees: 0,
        total: None,
        note: None,
    }
}

async fn until(condition: impl Fn() -> bool) {
    for _ in 0..200 {
        if condition() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("the condition never held");
}

// AGT-036 / AGT-081 / AGT-088 — a removal or change request arriving, answered or
// withdrawn tells the window; the requests wait oldest first, in one order.
#[tokio::test]
async fn agt_036_a_request_arriving_answered_or_withdrawn_tells_the_window() {
    let (connections, changes) = counted();
    let first = granted(&connections, "claude-code").await;
    let second = granted(&connections, "claude-desktop").await;
    let told = || changes.load(Ordering::SeqCst);

    // Arriving: the window is told, and the oldest is first.
    let before = told();
    let asking = Arc::clone(&connections);
    let by_first = first.clone();
    let removal = tokio::spawn(async move { asking.ask_removal(&by_first, shown("tx-1")).await });
    until(|| connections.removals().len() == 1).await;
    assert_eq!(told(), before + 1);
    let asking = Arc::clone(&connections);
    let by_second = second.clone();
    let other_removal =
        tokio::spawn(async move { asking.ask_removal(&by_second, shown("tx-2")).await });
    let asking = Arc::clone(&connections);
    let by_first = first.clone();
    let change = tokio::spawn(async move {
        asking
            .ask_change(&by_first, shown("tx-3"), shown("tx-3"), fields())
            .await
    });
    until(|| connections.removals().len() == 2 && connections.changes().len() == 1).await;
    assert_eq!(told(), before + 3);
    let removals = connections.removals();
    assert_eq!(removals[0].transaction.id, "tx-1");
    assert_eq!(removals[1].transaction.id, "tx-2");
    assert!(removals[1].id < connections.changes()[0].id);

    // Answered: the window is told it is gone.
    let answered = connections.take_removal(removals[0].id).expect("waiting");
    answered.tell(RemovalAnswer::Refused);
    assert!(matches!(
        removal.await.expect("asked"),
        RemovalAnswer::Refused
    ));
    assert_eq!(told(), before + 4);
    let change_id = connections.changes()[0].id;
    connections
        .take_change(change_id)
        .expect("waiting")
        .tell(ChangeAnswer::Refused);
    assert!(matches!(
        change.await.expect("asked"),
        ChangeAnswer::Refused
    ));
    assert_eq!(told(), before + 5);

    // Withdrawn: a call that goes away takes its request with it, and the window is told.
    other_removal.abort();
    let _ = other_removal.await;
    assert!(connections.removals().is_empty());
    assert_eq!(told(), before + 6);
    let asking = Arc::clone(&connections);
    let by_second = second.clone();
    let other_change = tokio::spawn(async move {
        asking
            .ask_change(&by_second, shown("tx-4"), shown("tx-4"), fields())
            .await
    });
    until(|| connections.changes().len() == 1).await;
    other_change.abort();
    let _ = other_change.await;
    assert!(connections.changes().is_empty());
    assert_eq!(told(), before + 8);
}

// AGT-036 / AGT-111 — an archiving request arriving, answered or withdrawn tells the window.
#[tokio::test]
async fn agt_036_an_archiving_request_arriving_answered_or_withdrawn_tells_the_window() {
    let (connections, changes) = counted();
    let session = granted(&connections, "claude-code").await;
    let told = || changes.load(Ordering::SeqCst);
    let ask = || {
        let (asking, session) = (Arc::clone(&connections), session.clone());
        let account = AccountShown {
            name: "Old Broker".to_string(),
            bank: None,
            latest_transaction: None,
        };
        tokio::spawn(async move {
            asking
                .ask_archiving(&session, "account-1".to_string(), account, true)
                .await
        })
    };

    let before = told();
    let asked = ask();
    until(|| connections.archivings().len() == 1).await;
    assert_eq!(told(), before + 1);
    let request = connections.archivings().remove(0);
    let answered = connections.take_archiving(request.id).expect("waiting");
    assert_eq!(told(), before + 2);
    answered.tell(ArchivingAnswer::Done);
    let answer = asked.await.expect("asked");
    assert_eq!(answer, ArchivingAnswer::Done);

    let given_up = ask();
    until(|| connections.archivings().len() == 1).await;
    given_up.abort();
    given_up.await.expect_err("given up");
    assert!(connections.archivings().is_empty());
    assert_eq!(told(), before + 4);
}

// BAK-027 — a restore ends every session and waiting request, then waits for what an agent
// was recording, even once the call that asked for it is gone (AGT-049); agents may ask
// again after.
#[tokio::test]
async fn bak_027_a_restore_waits_for_the_recording_under_way() {
    use crate::agent_connection::restore::ServedAgents;
    use crate::agent_connection::under_way::{serving, spawn_until_recorded};
    use crate::use_cases::shared::agents_connected::AgentsConnected;

    let (connections, _) = counted();
    let asking = Arc::clone(&connections);
    let asked = tokio::spawn(async move { asking.ask("claude-code").await });
    let request = waiting(&connections).await;
    connections.answer(request.id, true);
    let granted = asked.await.expect("asked").expect("granted");
    let asking = Arc::clone(&connections);
    let also_asked = tokio::spawn(async move { asking.ask("other").await });
    waiting(&connections).await;
    let agents = Arc::new(ServedAgents::new(Arc::clone(&connections)));
    assert_eq!(agents.names(), ["claude-code"]);

    let call = connections.begin_call(granted.session_id).expect("a call");
    let (finish, finished) = oneshot::channel::<()>();
    serving(call, async {
        spawn_until_recorded(async move {
            let _ = finished.await;
        });
    })
    .await;

    let restoring = Arc::clone(&agents);
    let mut disconnecting = tokio::spawn(async move { restoring.disconnect().await });
    let early = tokio::time::timeout(Duration::from_millis(50), &mut disconnecting).await;
    assert!(early.is_err(), "the recording is under way");
    assert!(connections.sessions().is_empty());
    let refused = also_asked.await.expect("asked");
    assert!(refused.is_none());
    assert!(connections.begin_call(granted.session_id).is_none());

    finish.send(()).expect("finishing");
    let kept_out = tokio::time::timeout(Duration::from_secs(5), disconnecting)
        .await
        .expect("the recording ended")
        .expect("disconnected");
    assert!(connections.ask("claude-code").await.is_none());
    drop(kept_out);
    let asking = Arc::clone(&connections);
    let asked = tokio::spawn(async move { asking.ask("claude-code").await });
    let request = waiting(&connections).await;
    connections.answer(request.id, true);
    let granted = asked.await.expect("asked");
    assert!(granted.is_some());
}
