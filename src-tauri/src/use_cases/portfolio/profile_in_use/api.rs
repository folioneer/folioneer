// Allow unreachable lint as tauri::command and specta::specta macros generate false positives
#![allow(clippy::unreachable)]

use std::sync::Arc;

use tauri::State;

use super::ProfileInUseUseCase;
use crate::context::profile::ProfileError;

/// PFL-032 — makes an existing profile the profile in use; another one disconnects the AI
/// agents (AGT-100D).
#[tauri::command]
#[specta::specta]
pub async fn set_profile_in_use(
    uc: State<'_, Arc<ProfileInUseUseCase>>,
    profile_id: String,
) -> Result<(), ProfileError> {
    uc.choose(&profile_id).await
}

/// PFL-040 — removes a profile holding no account; the one in use disconnects the AI agents
/// (AGT-100B).
#[tauri::command]
#[specta::specta]
pub async fn remove_profile(
    uc: State<'_, Arc<ProfileInUseUseCase>>,
    profile_id: String,
) -> Result<(), ProfileError> {
    uc.remove(&profile_id).await
}
