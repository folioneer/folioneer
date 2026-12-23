//! The AI agents connected to the application, for a use case that has to disconnect them.

use async_trait::async_trait;

/// BAK-027, AGT-100D — the AI agents connected to the application.
#[async_trait]
pub trait AgentsConnected: Send + Sync {
    /// The name each connected agent gave.
    fn names(&self) -> Vec<String>;

    /// Ends every session and waiting request, then waits for what was being recorded. An
    /// agent may ask again at once.
    async fn end_sessions(&self);

    /// Ends every session and waiting request, then waits for what was being recorded. No
    /// agent connects until what is returned is dropped.
    async fn disconnect(&self) -> Box<dyn AgentsKeptOut>;
}

/// Keeps the AI agents out while it lives.
pub trait AgentsKeptOut: Send {}
