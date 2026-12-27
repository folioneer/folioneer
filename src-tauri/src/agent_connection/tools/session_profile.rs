use serde_json::Value;

use super::{AgentTools, Refusal};
use crate::agent_connection::sessions::Granted;
use crate::context::account::profile_worked_in;
use crate::context::profile::within_profile;
use crate::core::BACKEND;

impl AgentTools {
    /// AGT-100 — the profile in use as the owner allows a session: the one it works in; none
    /// when it cannot be read (AGT-100A).
    pub(crate) async fn profile_in_use(&self) -> Option<String> {
        match profile_worked_in(&self.account_service).await {
            Ok(profile_id) => Some(profile_id),
            Err(error) => {
                tracing::error!(target: BACKEND, err = ?error, "the profile in use of an allowed session could not be read");
                None
            }
        }
    }

    /// AGT-040 / AGT-044 — runs `tool` for the session `granted` and returns its result, or
    /// why it is refused. A refusal names only what the agent sent (AGT-042).
    pub(crate) async fn call(
        &self,
        granted: &Granted,
        tool: &str,
        arguments: &Value,
    ) -> Result<Value, Refusal> {
        self.answers_now()?;
        // AGT-100 — every tool runs in the profile the session was allowed in.
        within_profile(
            granted.profile_id.clone(),
            self.call_in_profile(granted, tool, arguments),
        )
        .await
    }
}
