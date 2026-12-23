// Allow unreachable lint as tauri::command and specta::specta macros generate false positives
#![allow(clippy::unreachable)]

use std::sync::Arc;

use tauri::State;

use super::{Profile, ProfileError, ProfileList, ProfileService};
use crate::demo::PortfolioSwitch;

/// PFL-023 — every profile with its account count, the default one first, and the profile
/// in use (PFL-012).
#[tauri::command]
#[specta::specta]
pub async fn list_profiles(
    profiles: State<'_, Arc<ProfileService>>,
    switch: State<'_, Arc<PortfolioSwitch>>,
) -> Result<ProfileList, ProfileError> {
    crate::in_portfolio!(switch, profiles, profiles, |profiles| {
        profiles.list().await
    })
}

/// PFL-020 — creates a profile.
#[tauri::command]
#[specta::specta]
pub async fn create_profile(
    profiles: State<'_, Arc<ProfileService>>,
    name: String,
) -> Result<Profile, ProfileError> {
    profiles.create(&name).await
}

/// PFL-030 — renames a profile, the default one included.
#[tauri::command]
#[specta::specta]
pub async fn rename_profile(
    profiles: State<'_, Arc<ProfileService>>,
    profile_id: String,
    name: String,
) -> Result<Profile, ProfileError> {
    profiles.rename(&profile_id, &name).await
}
