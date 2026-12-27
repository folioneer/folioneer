//! Who is connected (AGT-033 to AGT-035): the sessions the owner allowed and what each did, held
//! in memory by the running application with the requests that wait (`requests.rs`), and gone
//! when it closes.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serde::Serialize;
use specta::Type;
use tokio::sync::Notify;

use super::requests::{
    Pending, WaitingArchiving, WaitingChange, WaitingRemoval, WaitingReplacement,
};
use super::under_way::{Call, CallsUnderWay};
use crate::context::account::TransactionType;

/// A connected agent client (AGT-033), with what its session did (AGT-052).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub(crate) struct AgentSession {
    /// Identifies the session when the owner disconnects it.
    pub id: u32,
    /// The name the agent client gave for itself.
    pub client: String,
    /// How many tool calls it made.
    pub calls: u32,
    /// When the owner allowed it, as an RFC 3339 timestamp in this computer's time.
    pub started_at: String,
    /// How many of its calls read the portfolio and were answered.
    pub reads: u32,
    /// How many transactions it recorded that still exist: its own to remove.
    pub recordings: u32,
    /// How many transactions it recorded and marked, whatever became of them since: a count
    /// that only rises, by which the window tells a new recording (AGT-084).
    pub transactions_recorded: u32,
    /// The one it recorded last among them.
    pub last_recording: Option<LastRecording>,
    /// How many accounts it created (AGT-068).
    pub accounts_added: u32,
    /// The name of the one it created last.
    pub last_account: Option<String>,
    /// How many assets it added (AGT-064).
    pub assets_added: u32,
    /// The one it added last.
    pub last_asset: Option<LastAsset>,
}

/// The last asset a session added, as the window names it (AGT-064).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub(crate) struct LastAsset {
    /// The asset's name.
    pub name: String,
    /// The asset's reference.
    pub reference: String,
}

/// The last transaction a session recorded, as the window names it (AGT-052).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub(crate) struct LastRecording {
    /// What kind of transaction.
    pub kind: TransactionType,
    /// The asset's reference.
    pub asset: String,
    /// The transaction's date.
    pub date: String,
}

/// What a session did, shared by the connection that serves it and by what the window is
/// told of it.
#[derive(Debug, Default)]
struct Facts {
    reads: AtomicU32,
    /// How many transactions it recorded, whatever became of them (AGT-084).
    recorded: AtomicU32,
    /// How many of its recordings still exist, and the last of them: read from the
    /// portfolio after each change, so the two always agree.
    recordings: Mutex<(u32, Option<LastRecording>)>,
    /// How many assets it added, and the last of them (AGT-064): counted as they are
    /// added, and kept until the session ends.
    assets: Mutex<(u32, Option<LastAsset>)>,
    /// How many accounts it created, and the name of the last of them (AGT-068): counted as
    /// they are created, and kept until the session ends.
    accounts: Mutex<(u32, Option<String>)>,
}

impl Facts {
    fn accounts(&self) -> MutexGuard<'_, (u32, Option<String>)> {
        self.accounts.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn assets(&self) -> MutexGuard<'_, (u32, Option<LastAsset>)> {
        self.assets.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn recordings(&self) -> MutexGuard<'_, (u32, Option<LastRecording>)> {
        self.recordings
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

/// A session the owner allowed, as the connection serving it holds it.
#[derive(Debug, Clone)]
pub(crate) struct Granted {
    /// The session.
    pub session_id: u32,
    /// The name the agent gave for itself, cleaned (AGT-037).
    pub client: String,
    /// Identifies the session in what it records (AGT-045): unlike `session_id`, it is
    /// never used again by another run of the application.
    pub key: String,
    /// When the owner allowed it, as an RFC 3339 timestamp in this computer's time.
    pub started_at: String,
    /// AGT-100 — the profile it works in: the one in use when the owner allowed it.
    pub profile_id: String,
    /// How many transactions it recorded (AGT-047).
    recorded: Arc<AtomicU32>,
    /// What it did, as the window is told (AGT-052).
    facts: Arc<Facts>,
    /// Notified when the owner disconnects the session (AGT-034).
    pub ended: Arc<Notify>,
}

/// AGT-047 — how many transactions one session may record.
pub(crate) const MAX_RECORDINGS: u32 = 500;

impl Granted {
    /// AGT-047 — whether the session is still under its limit of recordings.
    pub(crate) fn may_record_one_more(&self) -> bool {
        self.may_record(1)
    }

    /// AGT-047 / AGT-065A — `count` more transactions fit within the session's limit.
    pub(crate) fn may_record(&self, count: u32) -> bool {
        self.recorded.load(Ordering::SeqCst) + count <= MAX_RECORDINGS
    }

    /// Counts one transaction the session recorded.
    pub(crate) fn count_recording(&self) {
        self.recorded.fetch_add(1, Ordering::SeqCst);
    }

    /// AGT-047 / AGT-084 — the session recorded and marked one more transaction: one more
    /// place of its limit taken, and one more recording for the window to say.
    pub(crate) fn count_marked_transaction(&self) {
        self.count_recording();
        self.facts.recorded.fetch_add(1, Ordering::SeqCst);
    }

    /// AGT-052 — one call that read the portfolio was answered.
    pub(crate) fn count_read(&self) {
        self.facts.reads.fetch_add(1, Ordering::SeqCst);
    }

    /// AGT-068 — the session created an account: one more, and the last of them.
    pub(crate) fn count_account(&self, name: String) {
        let mut accounts = self.facts.accounts();
        *accounts = (accounts.0 + 1, Some(name));
    }

    /// AGT-064 — the session added an asset: one more, and the last of them.
    pub(crate) fn count_asset(&self, name: String, reference: String) {
        let mut assets = self.facts.assets();
        *assets = (assets.0 + 1, Some(LastAsset { name, reference }));
    }

    /// AGT-052 — what the session recorded and that still exists, as the portfolio has it
    /// now: how many, and the last of them.
    pub(crate) fn recordings_are(&self, count: u32, last: Option<LastRecording>) {
        *self.facts.recordings() = (count, last);
    }
}

struct Open {
    session: AgentSession,
    ended: Arc<Notify>,
    /// Identifies the session in what it recorded (AGT-045).
    key: String,
    facts: Arc<Facts>,
}

impl Open {
    /// The session with what it did so far.
    fn told(&self) -> AgentSession {
        let (recordings, last_recording) = self.facts.recordings().clone();
        let (assets_added, last_asset) = self.facts.assets().clone();
        let (accounts_added, last_account) = self.facts.accounts().clone();
        AgentSession {
            accounts_added,
            last_account,
            reads: self.facts.reads.load(Ordering::SeqCst),
            transactions_recorded: self.facts.recorded.load(Ordering::SeqCst),
            recordings,
            last_recording,
            assets_added,
            last_asset,
            ..self.session.clone()
        }
    }
}

#[derive(Default)]
pub(super) struct State {
    /// Whether the owner's setting lets agents in; nobody is asked for, and no session
    /// opens, while it does not (AGT-035).
    pub(super) admitting: bool,
    pub(super) last_id: u32,
    pub(super) pending: Vec<Pending>,
    open: Vec<Open>,
    pub(super) removals: Vec<WaitingRemoval>,
    pub(super) changes: Vec<WaitingChange>,
    pub(super) replacements: Vec<WaitingReplacement>,
    pub(super) archivings: Vec<WaitingArchiving>,
}

/// The requests waiting and the sessions open. `changed` is called after every change, so
/// the window can be told (AGT-036).
pub(crate) struct AgentConnections {
    state: Mutex<State>,
    /// The tool calls under way, until the last recording they started ends (AGT-049).
    calls: CallsUnderWay,
    changed: Box<dyn Fn() + Send + Sync>,
}

impl State {
    pub(super) fn is_open(&self, session_id: u32) -> bool {
        self.open.iter().any(|open| open.session.id == session_id)
    }
}

impl AgentConnections {
    /// No request, no session, and nobody admitted until `admit`; `changed` is called after
    /// every change.
    pub(crate) fn new(changed: impl Fn() + Send + Sync + 'static) -> Self {
        Self {
            state: Mutex::new(State::default()),
            calls: CallsUnderWay::default(),
            changed: Box::new(changed),
        }
    }

    pub(super) fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Tells the window that something it shows changed (AGT-036).
    pub(crate) fn notify(&self) {
        (self.changed)();
    }

    /// AGT-022 — the owner's setting lets agents ask to connect.
    pub(crate) fn admit(&self) {
        self.state().admitting = true;
    }

    /// AGT-032 — opens the session of the request `id` the owner allowed, in the profile
    /// `profile_id`; none once the owner's setting went off (AGT-035).
    pub(super) fn open(&self, id: u32, client: &str, profile_id: String) -> Option<Granted> {
        let ended = Arc::new(Notify::new());
        let key = uuid::Uuid::new_v4().to_string();
        let started_at = chrono::Local::now().to_rfc3339();
        let facts = Arc::new(Facts::default());
        {
            let mut state = self.state();
            // AGT-035 — the setting went off between the answer and here: no session.
            if !state.admitting {
                return None;
            }
            state.open.push(Open {
                session: AgentSession {
                    id,
                    client: client.to_string(),
                    calls: 0,
                    started_at: started_at.clone(),
                    reads: 0,
                    recordings: 0,
                    transactions_recorded: 0,
                    last_recording: None,
                    accounts_added: 0,
                    last_account: None,
                    assets_added: 0,
                    last_asset: None,
                },
                ended: Arc::clone(&ended),
                key: key.clone(),
                facts: Arc::clone(&facts),
            });
        }
        (self.changed)();
        Some(Granted {
            session_id: id,
            client: client.to_string(),
            key,
            started_at,
            profile_id,
            recorded: Arc::new(AtomicU32::new(0)),
            facts,
            ended,
        })
    }

    /// AGT-033 — counts one tool call of a session, under way until what is returned drops;
    /// none when the session is no longer open.
    pub(super) fn begin_call(&self, session_id: u32) -> Option<Arc<Call>> {
        let call = {
            let mut state = self.state();
            let open = state
                .open
                .iter_mut()
                .find(|open| open.session.id == session_id)?;
            open.session.calls = open.session.calls.saturating_add(1);
            self.calls.begin()
        };
        (self.changed)();
        Some(call)
    }

    /// BAK-027 — waits for the tool calls under way, and for what they began to record.
    pub(super) async fn calls_ended(&self) {
        self.calls.none_left().await;
    }

    /// AGT-034 — ends a session, on the owner's word or because its connection closed;
    /// `false` when no such session is open. The connection serving it is told.
    pub(crate) fn end(&self, session_id: u32) -> bool {
        let ended = {
            let mut state = self.state();
            let position = state
                .open
                .iter()
                .position(|open| open.session.id == session_id);
            let ended = position.map(|position| state.open.remove(position));
            // AGT-082 — its requests are withdrawn: their calls are refused.
            if ended.is_some() {
                state
                    .removals
                    .retain(|pending| pending.request.session != session_id);
                state
                    .changes
                    .retain(|pending| pending.request.session != session_id);
                state
                    .replacements
                    .retain(|pending| pending.request.session != session_id);
                state
                    .archivings
                    .retain(|pending| pending.request.session != session_id);
            }
            ended
        };
        match ended {
            None => false,
            Some(open) => {
                open.ended.notify_one();
                (self.changed)();
                true
            }
        }
    }

    /// AGT-035 — stops admitting agents, refuses every request and ends every session.
    /// Whether agents were admitted until then.
    pub(crate) fn end_all(&self) -> bool {
        let (admitted, pending, open, removals, changes, replacements, archivings) = {
            let mut state = self.state();
            (
                std::mem::take(&mut state.admitting),
                std::mem::take(&mut state.pending),
                std::mem::take(&mut state.open),
                std::mem::take(&mut state.removals),
                std::mem::take(&mut state.changes),
                std::mem::take(&mut state.replacements),
                std::mem::take(&mut state.archivings),
            )
        };
        if pending.is_empty()
            && open.is_empty()
            && removals.is_empty()
            && changes.is_empty()
            && replacements.is_empty()
            && archivings.is_empty()
        {
            return admitted;
        }
        for pending in pending {
            let _ = pending.answer.send(false);
        }
        for open in open {
            open.ended.notify_one();
        }
        // AGT-082 — the calls of the requests a session made are refused as their answers drop.
        drop(removals);
        drop(changes);
        drop(replacements);
        drop(archivings);
        (self.changed)();
        admitted
    }

    /// The sessions open, oldest first, each with what it did so far (AGT-052).
    pub(crate) fn sessions(&self) -> Vec<AgentSession> {
        self.state().open.iter().map(Open::told).collect()
    }

    /// AGT-053 — what identifies an open session in what it recorded; `None` once it ended.
    pub(crate) fn key_of(&self, session_id: u32) -> Option<String> {
        self.state()
            .open
            .iter()
            .find(|open| open.session.id == session_id)
            .map(|open| open.key.clone())
    }

    /// AGT-053 — the owner removed what an open session recorded: what is left of its
    /// recordings, as the portfolio has it now. The window is told.
    pub(crate) fn recordings_are(&self, session_id: u32, count: u32, last: Option<LastRecording>) {
        let found = {
            let state = self.state();
            state
                .open
                .iter()
                .find(|open| open.session.id == session_id)
                .map(|open| *open.facts.recordings() = (count, last))
                .is_some()
        };
        if found {
            (self.changed)();
        }
    }
}

#[cfg(test)]
#[path = "sessions_tests.rs"]
mod tests;
