//! What a restore and a change of profile ask of the agent connection (BAK-027, AGT-100D).

use std::sync::Arc;

use async_trait::async_trait;

use super::sessions::AgentConnections;
use crate::use_cases::shared::agents_connected::{AgentsConnected, AgentsKeptOut};

/// Lets agents ask to connect again once dropped, when they could before.
struct KeptOut {
    connections: Arc<AgentConnections>,
    admitted: bool,
}

impl Drop for KeptOut {
    fn drop(&mut self) {
        if self.admitted {
            self.connections.admit();
        }
    }
}

impl AgentsKeptOut for KeptOut {}

/// The agents the running application serves.
pub(crate) struct ServedAgents(Arc<AgentConnections>);

impl ServedAgents {
    /// The agents `connections` serves.
    pub(crate) fn new(connections: Arc<AgentConnections>) -> Self {
        Self(connections)
    }
}

#[async_trait]
impl AgentsConnected for ServedAgents {
    fn names(&self) -> Vec<String> {
        self.0
            .sessions()
            .into_iter()
            .map(|session| session.client)
            .collect()
    }

    // One by one, without `end_all`: whether agents may connect stays the setting's and a
    // restore's alone.
    async fn end_sessions(&self) {
        for request in self.0.requests() {
            self.0.answer(request.id, false);
        }
        for session in self.0.sessions() {
            self.0.end(session.id);
        }
        self.0.calls_ended().await;
    }

    async fn disconnect(&self) -> Box<dyn AgentsKeptOut> {
        let admitted = self.0.end_all();
        self.0.calls_ended().await;
        Box::new(KeptOut {
            connections: Arc::clone(&self.0),
            admitted,
        })
    }
}

#[cfg(all(test, any(unix, windows)))]
#[path = "restore_tests.rs"]
mod tests;
