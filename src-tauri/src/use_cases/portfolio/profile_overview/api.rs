// Allow unreachable lint as tauri::command and specta::specta macros generate false positives
#![allow(clippy::unreachable)]

use crate::demo::PortfolioSwitch;
use std::sync::Arc;

use tauri::State;

use super::{ProfileOverview, ProfileOverviewError, ProfileOverviewUseCase};

/// PFL-055 — every profile with its own figures, never added across profiles.
#[tauri::command]
#[specta::specta]
pub async fn get_profile_overview(
    uc: State<'_, Arc<ProfileOverviewUseCase>>,
    switch: State<'_, Arc<PortfolioSwitch>>,
) -> Result<ProfileOverview, ProfileOverviewError> {
    crate::in_portfolio!(switch, uc, profile_overview, |uc| { uc.read().await })
}
