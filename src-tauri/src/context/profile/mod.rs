//! PFL — the profiles: sets of accounts followed apart from one another, and the one in use.

/// The commands of the profiles.
#[cfg(feature = "app")]
mod api;
/// The profile service and the profile a piece of work is scoped to.
mod application;
/// The profile and its repository trait.
mod domain;
/// The context's error enum (`ProfileError`).
mod error;
/// The profiles' storage.
mod infrastructure;

#[cfg(feature = "app")]
pub use api::*;
pub(crate) use application::reaches_every_profile;
pub use application::{across_profiles, spawn_within_profile, within_profile, ProfileService};
#[cfg(test)]
pub use domain::MockProfileRepository;
pub use domain::{Profile, ProfileList, ProfileRepository, ProfileSummary, DEFAULT_PROFILE_ID};
pub use error::ProfileError;
pub use infrastructure::SqliteProfileRepository;
