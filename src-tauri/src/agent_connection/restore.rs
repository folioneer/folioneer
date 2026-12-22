//! What a restore asks of the agent connection (BAK-027).

use std::sync::Arc;

use async_trait::async_trait;

use super::connections::AgentConnections;
use crate::use_cases::files::backup::{AgentsConnected, AgentsKeptOut};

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
pub struct ServedAgents(Arc<AgentConnections>);

impl ServedAgents {
    /// The agents `connections` serves.
    pub fn new(connections: Arc<AgentConnections>) -> Self {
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
