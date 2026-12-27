//! What an agent asks the owner and waits for: to connect, and, in a session, to remove, change
//! or replace transactions the owner typed, or to archive or unarchive an account.

use tokio::sync::oneshot;

use super::sessions::{AgentConnections, State};

/// AGT-110, AGT-111 — the archiving request and its wait for the owner's answer.
mod archiving;
/// AGT-030 — the connection request and its wait for the owner's answer.
mod connection;
/// AGT-080, AGT-087 — the removal and the change request.
mod removal_change;
/// AGT-090 to AGT-093 — the replacement request and its wait for the owner's answer.
mod replacement;
/// AGT-081, AGT-088 — a transaction as the owner is shown it.
mod transaction_shown;
pub(crate) use archiving::{AccountShown, ArchivingAnswer, ArchivingRequest, WaitingArchiving};
pub(crate) use connection::AgentConnectionRequest;
pub(super) use connection::Pending;
#[cfg(test)]
pub(super) use connection::MAX_REQUESTS;
pub(crate) use removal_change::{
    ChangeAnswer, ChangeRequest, RemovalAnswer, RemovalRequest, WaitingChange, WaitingRemoval,
};
pub(crate) use replacement::{
    CashTransferShown, ReplacedShown, ReplacedWith, ReplacementAnswer, ReplacementRequest,
    TransferShown, WaitingReplacement,
};
pub(crate) use transaction_shown::{ShownValue, TransactionShown};

/// A request waiting for the owner's answer, with what performing it needs and the call that
/// waits on it: whoever takes it to perform the owner's answer tells the agent what became
/// of it.
pub(crate) struct Waiting<R, A, H = ()> {
    /// The request.
    pub request: R,
    /// What performing the owner's yes needs beyond what the window is shown.
    pub held: H,
    answer: oneshot::Sender<A>,
}

impl<R, A, H> Waiting<R, A, H> {
    /// Tells the agent that asked what became of its request; it may be gone.
    pub(crate) fn tell(self, answer: A) {
        let _ = self.answer.send(answer);
    }
}

/// Withdraws a request of a session whose call went away before the owner answered.
struct RequestWithdrawal<'a> {
    connections: &'a AgentConnections,
    request_id: u32,
    /// Removes the request from those waiting; `true` when it was there.
    withdraw: fn(&mut State, u32) -> bool,
}

impl Drop for RequestWithdrawal<'_> {
    fn drop(&mut self) {
        let withdrawn = (self.withdraw)(&mut self.connections.state(), self.request_id);
        if withdrawn {
            self.connections.notify();
        }
    }
}
