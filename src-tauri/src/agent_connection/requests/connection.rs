//! The connection request (AGT-030 to AGT-032): an agent client that asks to connect, and its
//! wait for the owner's answer.

use serde::Serialize;
use specta::Type;
use tokio::sync::oneshot;

use crate::agent_connection::sessions::{AgentConnections, Granted};

/// An agent client waiting for the owner's answer (AGT-030).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub(crate) struct AgentConnectionRequest {
    /// Identifies the request in the owner's answer.
    pub id: u32,
    /// The name the agent client gave for itself.
    pub client: String,
    /// When it asked, as an RFC 3339 timestamp in this computer's time.
    pub asked_at: String,
}

/// A connection request waiting for the owner's answer.
pub(in crate::agent_connection) struct Pending {
    pub(in crate::agent_connection) request: AgentConnectionRequest,
    pub(in crate::agent_connection) answer: oneshot::Sender<bool>,
}

/// AGT-038 — how many agents may wait for the owner's answer at once.
pub(crate) const MAX_REQUESTS: usize = 4;

/// Withdraws a request whose asker went away before the owner answered.
struct Withdrawal<'a> {
    connections: &'a AgentConnections,
    request_id: u32,
}

impl Drop for Withdrawal<'_> {
    fn drop(&mut self) {
        let withdrawn = {
            let mut state = self.connections.state();
            let before = state.pending.len();
            state
                .pending
                .retain(|pending| pending.request.id != self.request_id);
            state.pending.len() != before
        };
        if withdrawn {
            self.connections.notify();
        }
    }
}

impl AgentConnections {
    /// AGT-030 — asks the owner whether `client` may connect and waits for the answer:
    /// the session when allowed, `None` when refused, when agents are not admitted, or
    /// when too many already wait (AGT-038). A caller that stops waiting withdraws its
    /// request. The session works in the profile `profile_in_use` reads right after the
    /// owner's yes (AGT-100); unreadable, no session opens (AGT-100A).
    pub(crate) async fn ask_in_profile<P>(&self, client: &str, profile_in_use: P) -> Option<Granted>
    where
        P: std::future::Future<Output = Option<String>>,
    {
        let (answer, answered) = oneshot::channel();
        let request_id = {
            let mut state = self.state();
            if !state.admitting || state.pending.len() >= MAX_REQUESTS {
                return None;
            }
            state.last_id = state.last_id.wrapping_add(1);
            let request = AgentConnectionRequest {
                id: state.last_id,
                client: client.to_string(),
                asked_at: chrono::Local::now().to_rfc3339(),
            };
            state.pending.push(Pending { request, answer });
            state.last_id
        };
        self.notify();
        let withdrawal = Withdrawal {
            connections: self,
            request_id,
        };
        let allowed = answered.await.unwrap_or(false);
        drop(withdrawal);
        if !allowed {
            return None;
        }
        let profile_id = profile_in_use.await?;
        self.open(request_id, client, profile_id)
    }

    /// `ask_in_profile`, in the default profile.
    #[cfg(test)]
    pub async fn ask(&self, client: &str) -> Option<Granted> {
        self.ask_in_profile(client, async {
            Some(crate::shared::domain::profile_id::default_profile_id())
        })
        .await
    }

    /// AGT-032 — the owner's answer to a request; `false` when no such request waits.
    pub(crate) fn answer(&self, request_id: u32, allow: bool) -> bool {
        let pending = {
            let mut state = self.state();
            let position = state
                .pending
                .iter()
                .position(|pending| pending.request.id == request_id);
            position.map(|position| state.pending.remove(position))
        };
        match pending {
            None => false,
            Some(pending) => {
                // The asker may be gone: its request is withdrawn either way.
                let _ = pending.answer.send(allow);
                self.notify();
                true
            }
        }
    }

    /// The requests waiting, oldest first.
    pub(crate) fn requests(&self) -> Vec<AgentConnectionRequest> {
        self.state()
            .pending
            .iter()
            .map(|pending| pending.request.clone())
            .collect()
    }
}
