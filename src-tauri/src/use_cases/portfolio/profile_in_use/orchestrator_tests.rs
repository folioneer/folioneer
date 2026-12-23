use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

use async_trait::async_trait;

use super::ProfileInUseUseCase;
use crate::context::profile::{MockProfileRepository, Profile, ProfileService};
use crate::use_cases::shared::agents_connected::{AgentsConnected, AgentsKeptOut};

#[derive(Default)]
struct CountedEnds(AtomicU32);

struct Nothing;
impl AgentsKeptOut for Nothing {}

#[async_trait]
impl AgentsConnected for CountedEnds {
    fn names(&self) -> Vec<String> {
        Vec::new()
    }
    async fn end_sessions(&self) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }
    async fn disconnect(&self) -> Box<dyn AgentsKeptOut> {
        Box::new(Nothing)
    }
}

// AGT-100D — the profile in use unreadable after the choice, the sessions end: none may stay
// in a profile that is no longer the one in use.
#[tokio::test]
async fn agt_100d_the_sessions_end_when_the_profile_in_use_cannot_be_told() {
    let mut profiles = MockProfileRepository::new();
    profiles.expect_get().returning(|id| {
        Ok(Some(Profile {
            id: id.to_string(),
            name: Some("Parents".to_string()),
        }))
    });
    // Read before the choice, by the choice itself, then after it.
    let reads = AtomicU32::new(0);
    profiles.expect_in_use().times(3).returning(move || {
        match reads.fetch_add(1, Ordering::Relaxed) {
            0 | 1 => Ok("default-profile".to_string()),
            _ => Err(anyhow::anyhow!("unreadable")),
        }
    });
    profiles.expect_set_in_use().returning(|_| Ok(()));
    let agents = Arc::new(CountedEnds::default());
    let in_use = ProfileInUseUseCase::new(
        Arc::new(ProfileService::new(Box::new(profiles))),
        Arc::clone(&agents) as Arc<dyn AgentsConnected>,
    );

    in_use.choose("p-1").await.expect("chosen");

    assert_eq!(agents.0.load(Ordering::Relaxed), 1);
}
