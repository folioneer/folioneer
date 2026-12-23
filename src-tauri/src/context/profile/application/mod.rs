mod scope;
mod service;

pub(crate) use scope::reaches_every_profile;
pub use scope::{across_profiles, spawn_within_profile, within_profile};
pub use service::ProfileService;
