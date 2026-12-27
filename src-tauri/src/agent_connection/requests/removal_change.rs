//! The removal and the change request (AGT-080 to AGT-082, AGT-087, AGT-088): what an agent asks
//! the owner about a transaction the owner typed, and the request's wait for the answer.

use serde::Serialize;
use specta::Type;
use tokio::sync::oneshot;

use super::{RequestWithdrawal, ShownValue, TransactionShown, Waiting};
use crate::agent_connection::sessions::{AgentConnections, Granted, State};
use crate::context::account::Transaction;
use crate::use_cases::transaction::correction::CorrectionFields;

/// An agent asking the owner to remove a transaction the owner typed (AGT-080).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub(crate) struct RemovalRequest {
    /// Identifies the request in the owner's answer.
    pub id: u32,
    /// The session that asks.
    pub session: u32,
    /// The name of the agent that asks.
    pub client: String,
    /// When it asked, as an RFC 3339 timestamp in this computer's time.
    pub asked_at: String,
    /// The transaction, as it stood when the agent asked.
    pub transaction: TransactionShown,
}

/// What became of a removal request, as the agent that asked is told (AGT-080).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RemovalAnswer {
    /// The owner removed the transaction.
    Removed,
    /// The owner refused, or the session ended before an answer.
    Refused,
    /// The owner removed it and the deletion refused: its code and reason.
    NotRemoved {
        /// The deletion's code.
        code: String,
        /// The deletion's reason.
        message: String,
    },
}

/// An agent asking the owner to change a transaction the owner typed (AGT-087).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub(crate) struct ChangeRequest {
    /// Identifies the request in the owner's answer; removal and change requests share one
    /// order (AGT-088).
    pub id: u32,
    /// The session that asks.
    pub session: u32,
    /// The name of the agent that asks.
    pub client: String,
    /// When it asked, as an RFC 3339 timestamp in this computer's time.
    pub asked_at: String,
    /// The transaction, as it stood when the agent asked.
    pub transaction: TransactionShown,
    /// The transaction as the change would make it.
    pub becomes: TransactionShown,
    /// The values the change moves, in the order they are shown (AGT-088).
    pub moved: Vec<ShownValue>,
}

/// What became of a change request, as the agent that asked is told (AGT-087).
#[derive(Debug, Clone)]
pub(crate) enum ChangeAnswer {
    /// The owner changed the transaction: as it now stands.
    Changed(Box<Transaction>),
    /// The owner refused, or the session ended before an answer.
    Refused,
    /// The owner said yes and the correction refused: its code and reason.
    NotChanged {
        /// The correction's code.
        code: String,
        /// The correction's reason.
        message: String,
    },
}

/// A removal request waiting for the owner's answer (AGT-080).
pub(crate) type WaitingRemoval = Waiting<RemovalRequest, RemovalAnswer>;

/// A change request waiting for the owner's answer, with what its correction is given
/// (AGT-087).
pub(crate) type WaitingChange = Waiting<ChangeRequest, ChangeAnswer, CorrectionFields>;

impl State {
    fn withdraw_removal(&mut self, request_id: u32) -> bool {
        let before = self.removals.len();
        self.removals
            .retain(|pending| pending.request.id != request_id);
        self.removals.len() != before
    }

    fn withdraw_change(&mut self, request_id: u32) -> bool {
        let before = self.changes.len();
        self.changes
            .retain(|pending| pending.request.id != request_id);
        self.changes.len() != before
    }
}

impl AgentConnections {
    /// AGT-080 — the session `granted` asks the owner to remove the transaction `shown`
    /// and waits for the answer: `Refused` when the session is no longer open, or ends
    /// before an answer. A caller that stops waiting withdraws its request.
    ///
    /// No limit is kept here: a session's connection serves its calls one after the other
    /// (`server.rs`), so at most one request waits per session, and sessions are limited
    /// (AGT-038).
    pub(crate) async fn ask_removal(
        &self,
        granted: &Granted,
        shown: TransactionShown,
    ) -> RemovalAnswer {
        let (answer, answered) = oneshot::channel();
        let request_id = {
            let mut state = self.state();
            if !state.is_open(granted.session_id) {
                return RemovalAnswer::Refused;
            }
            state.last_id = state.last_id.wrapping_add(1);
            let request = RemovalRequest {
                id: state.last_id,
                session: granted.session_id,
                client: granted.client.clone(),
                asked_at: chrono::Local::now().to_rfc3339(),
                transaction: shown,
            };
            state.removals.push(WaitingRemoval {
                request,
                held: (),
                answer,
            });
            state.last_id
        };
        self.notify();
        let _withdrawal = RequestWithdrawal {
            connections: self,
            request_id,
            withdraw: State::withdraw_removal,
        };
        answered.await.unwrap_or(RemovalAnswer::Refused)
    }

    /// AGT-087 — the session `granted` asks the owner to change the transaction `shown` into
    /// `becomes`, and waits for the answer: `Refused` when the session is no longer open, or
    /// ends before an answer. `fields` is what the correction is given on a yes. A caller
    /// that stops waiting withdraws its request.
    pub(crate) async fn ask_change(
        &self,
        granted: &Granted,
        shown: TransactionShown,
        becomes: TransactionShown,
        fields: CorrectionFields,
    ) -> ChangeAnswer {
        let (answer, answered) = oneshot::channel();
        let request_id = {
            let mut state = self.state();
            if !state.is_open(granted.session_id) {
                return ChangeAnswer::Refused;
            }
            state.last_id = state.last_id.wrapping_add(1);
            let request = ChangeRequest {
                id: state.last_id,
                session: granted.session_id,
                client: granted.client.clone(),
                asked_at: chrono::Local::now().to_rfc3339(),
                moved: shown.moved_to(&becomes),
                transaction: shown,
                becomes,
            };
            state.changes.push(WaitingChange {
                request,
                held: fields,
                answer,
            });
            state.last_id
        };
        self.notify();
        let _withdrawal = RequestWithdrawal {
            connections: self,
            request_id,
            withdraw: State::withdraw_change,
        };
        answered.await.unwrap_or(ChangeAnswer::Refused)
    }

    /// AGT-088 — takes the change request the owner answered from those waiting; `None`
    /// when no such request waits. The window is told it is gone.
    pub(crate) fn take_change(&self, request_id: u32) -> Option<WaitingChange> {
        let taken = {
            let mut state = self.state();
            let position = state
                .changes
                .iter()
                .position(|pending| pending.request.id == request_id);
            position.map(|position| state.changes.remove(position))
        }?;
        self.notify();
        Some(taken)
    }

    /// The change requests waiting, oldest first (AGT-088).
    pub(crate) fn changes(&self) -> Vec<ChangeRequest> {
        self.state()
            .changes
            .iter()
            .map(|pending| pending.request.clone())
            .collect()
    }

    /// AGT-081 — takes the removal request the owner answered from those waiting; `None`
    /// when no such request waits. The window is told it is gone.
    pub(crate) fn take_removal(&self, request_id: u32) -> Option<WaitingRemoval> {
        let taken = {
            let mut state = self.state();
            let position = state
                .removals
                .iter()
                .position(|pending| pending.request.id == request_id);
            position.map(|position| state.removals.remove(position))
        }?;
        self.notify();
        Some(taken)
    }

    /// The removal requests waiting, oldest first (AGT-081).
    pub(crate) fn removals(&self) -> Vec<RemovalRequest> {
        self.state()
            .removals
            .iter()
            .map(|pending| pending.request.clone())
            .collect()
    }
}
