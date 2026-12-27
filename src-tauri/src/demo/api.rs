// Allow unreachable lint as tauri::command and specta::specta macros generate false positives
#![allow(clippy::unreachable)]

use std::sync::Arc;
use tauri::{Manager, State};

use super::error::DemoError;
use super::orchestrator::{DemoPortfolio, DemoState};

/// DEM-018 — whether a demo is available, for the portfolio's country and for the welcome on a
/// computer in `language` (DEM-011A), whether it is open, and its date.
#[tauri::command]
#[specta::specta]
pub(crate) async fn get_demo_state(app: tauri::AppHandle, language: String) -> DemoState {
    // Taken from the handle, owned, so the read can await and stay infallible.
    let demo = Arc::clone(app.state::<Arc<DemoPortfolio>>().inner());
    demo.state(&language).await
}

/// DEM-010 to DEM-016 — opens the demo, read-only, in place of the user's portfolio;
/// `welcome_language` is this computer's language when the welcome asks (DEM-011A).
#[tauri::command]
#[specta::specta]
pub(crate) async fn open_demo(
    uc: State<'_, Arc<DemoPortfolio>>,
    welcome_language: Option<String>,
) -> Result<(), DemoError> {
    uc.open(welcome_language.as_deref()).await
}

/// DEM-013 — leaves the demo for the user's portfolio.
#[tauri::command]
#[specta::specta]
pub(crate) async fn leave_demo(uc: State<'_, Arc<DemoPortfolio>>) -> Result<(), DemoError> {
    uc.leave()
}
