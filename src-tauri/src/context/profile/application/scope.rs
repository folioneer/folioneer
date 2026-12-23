//! What a piece of work reaches: one given profile, as if it were the profile in use
//! (AGT-100), or every profile, for the few that serve them all (PFL-051C).

use std::future::Future;

use tokio::task::JoinHandle;

/// What the current work is scoped to.
#[derive(Debug, Clone, Default)]
struct Scope {
    /// The profile standing for the one in use, if any.
    profile: Option<String>,
    /// PFL-051C — whether every profile is within reach.
    every_profile: bool,
}

tokio::task_local! {
    static SCOPE: Scope;
}

fn current() -> Option<Scope> {
    SCOPE.try_with(Clone::clone).ok()
}

/// AGT-100 — runs `work` as if `profile_id` were the profile in use (PFL-012), the others out
/// of its reach (PFL-051B).
pub async fn within_profile<F: Future>(profile_id: String, work: F) -> F::Output {
    let scope = Scope {
        profile: Some(profile_id),
        every_profile: false,
    };
    SCOPE.scope(scope, work).await
}

/// PFL-051C — runs `work` with the accounts of every profile within its reach. The profile in
/// use stays what it was. Only what that rule lists calls it.
pub async fn across_profiles<F: Future>(work: F) -> F::Output {
    let scope = Scope {
        every_profile: true,
        ..current().unwrap_or_default()
    };
    SCOPE.scope(scope, work).await
}

/// AGT-100 — spawns `work`, carrying what the current work is scoped to into the new task.
pub fn spawn_within_profile<F>(work: F) -> JoinHandle<F::Output>
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    match current() {
        Some(scope) => tokio::spawn(SCOPE.scope(scope, work)),
        None => tokio::spawn(work),
    }
}

/// The profile the current work is scoped to, if any.
pub(super) fn scoped_profile() -> Option<String> {
    current().and_then(|scope| scope.profile)
}

/// PFL-051C — whether the current work reaches every profile.
pub(crate) fn reaches_every_profile() -> bool {
    current().is_some_and(|scope| scope.every_profile)
}

#[cfg(test)]
#[path = "scope_tests.rs"]
mod tests;
