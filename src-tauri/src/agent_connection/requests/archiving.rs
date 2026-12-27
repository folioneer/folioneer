//! The archiving request (AGT-110, AGT-111): an agent that asks the owner to archive or to
//! unarchive an account, and the request's wait for the owner's answer.

use jiff::civil::Date;
use serde::Serialize;
use specta::Type;
use tokio::sync::oneshot;

use super::{RequestWithdrawal, Waiting};
use crate::agent_connection::sessions::{AgentConnections, Granted, State};

/// An agent asking the owner to archive or to unarchive an account (AGT-110).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub(crate) struct ArchivingRequest {
    /// Identifies the request in the owner's answer; every request a session makes shares
    /// one order (AGT-111).
    pub id: u32,
    /// The session that asks.
    pub session: u32,
    /// The name of the agent that asks.
    pub client: String,
    /// When it asked, as an RFC 3339 timestamp in this computer's time.
    pub asked_at: String,
    /// Whether it asks to archive the account, or to unarchive it.
    pub archive: bool,
    /// The account, as it stood when the agent asked.
    pub account: AccountShown,
}

/// AGT-111 — an account as the owner is shown it before archiving or unarchiving it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub(crate) struct AccountShown {
    /// Its name.
    pub name: String,
    /// Its bank, when it has one.
    pub bank: Option<String>,
    /// The date of its latest transaction, when it has one.
    #[specta(type = Option<String>)]
    pub latest_transaction: Option<Date>,
}

/// What became of an archiving request, as the agent that asked is told (AGT-110).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ArchivingAnswer {
    /// The owner said yes: the account is in the state asked for.
    Done,
    /// The owner refused, or the session ended before an answer.
    Refused,
    /// The owner said yes and it could not be done: the code and reason of why.
    NotDone {
        /// The code.
        code: String,
        /// The reason.
        message: String,
    },
}

/// An archiving request waiting for the owner's answer, with the id of its account (AGT-110).
pub(crate) type WaitingArchiving = Waiting<ArchivingRequest, ArchivingAnswer, String>;

impl State {
    fn withdraw_archiving(&mut self, request_id: u32) -> bool {
        let before = self.archivings.len();
        self.archivings
            .retain(|pending| pending.request.id != request_id);
        self.archivings.len() != before
    }
}

impl AgentConnections {
    /// AGT-110 — the session `granted` asks the owner to archive the account `account_id`, or
    /// to unarchive it when `archive` is false, and waits for the answer: `Refused` when the
    /// session is no longer open, or ends before an answer. A caller that stops waiting
    /// withdraws its request.
    pub(crate) async fn ask_archiving(
        &self,
        granted: &Granted,
        account_id: String,
        shown: AccountShown,
        archive: bool,
    ) -> ArchivingAnswer {
        let (answer, answered) = oneshot::channel();
        let request_id = {
            let mut state = self.state();
            if !state.is_open(granted.session_id) {
                return ArchivingAnswer::Refused;
            }
            state.last_id = state.last_id.wrapping_add(1);
            let request = ArchivingRequest {
                id: state.last_id,
                session: granted.session_id,
                client: granted.client.clone(),
                asked_at: chrono::Local::now().to_rfc3339(),
                archive,
                account: shown,
            };
            state.archivings.push(WaitingArchiving {
                request,
                held: account_id,
                answer,
            });
            state.last_id
        };
        self.notify();
        let _withdrawal = RequestWithdrawal {
            connections: self,
            request_id,
            withdraw: State::withdraw_archiving,
        };
        answered.await.unwrap_or(ArchivingAnswer::Refused)
    }

    /// AGT-111 — takes the archiving request the owner answered from those waiting; `None`
    /// when no such request waits. The window is told it is gone.
    pub(crate) fn take_archiving(&self, request_id: u32) -> Option<WaitingArchiving> {
        let taken = {
            let mut state = self.state();
            let position = state
                .archivings
                .iter()
                .position(|pending| pending.request.id == request_id);
            position.map(|position| state.archivings.remove(position))
        }?;
        self.notify();
        Some(taken)
    }

    /// The archiving requests waiting, oldest first (AGT-111).
    pub(crate) fn archivings(&self) -> Vec<ArchivingRequest> {
        self.state()
            .archivings
            .iter()
            .map(|pending| pending.request.clone())
            .collect()
    }
}
