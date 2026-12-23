use std::sync::Arc;

use crate::context::profile::{ProfileError, ProfileService};
use crate::use_cases::shared::agents_connected::AgentsConnected;

/// Chooses and removes a profile, and disconnects the AI agents once another one is in use:
/// a session works in one profile (AGT-100).
pub struct ProfileInUseUseCase {
    profiles: Arc<ProfileService>,
    agents: Arc<dyn AgentsConnected>,
}

impl ProfileInUseUseCase {
    /// The use case over the profiles and the AI agents connected.
    pub fn new(profiles: Arc<ProfileService>, agents: Arc<dyn AgentsConnected>) -> Self {
        Self { profiles, agents }
    }

    /// PFL-032 — makes an existing profile the profile in use.
    pub async fn choose(&self, profile_id: &str) -> Result<(), ProfileError> {
        let before = self.profiles.in_use().await?;
        self.profiles.choose(profile_id).await?;
        self.disconnect_if_changed(&before).await;
        Ok(())
    }

    /// PFL-040 — removes a profile holding no account.
    pub async fn remove(&self, profile_id: &str) -> Result<(), ProfileError> {
        let before = self.profiles.in_use().await?;
        self.profiles.remove(profile_id).await?;
        self.disconnect_if_changed(&before).await;
        Ok(())
    }

    /// AGT-100B / AGT-100D — ends every session and waiting request when `before` is no
    /// longer the profile in use, or when that cannot be told, and returns once what was being
    /// recorded has ended, in its own profile.
    async fn disconnect_if_changed(&self, before: &str) {
        if !matches!(self.profiles.in_use().await, Ok(now) if now == before) {
            self.agents.end_sessions().await;
        }
    }
}

#[cfg(test)]
#[path = "orchestrator_tests.rs"]
mod tests;
