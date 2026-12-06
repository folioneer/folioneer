// Allow unreachable lint as tauri::command and specta::specta macros generate false positives
#![allow(clippy::unreachable)]

use std::sync::Arc;
use tauri::Manager;

use super::orchestrator::{FirstSteps, FirstStepsUseCase};

/// FST-010 — which of the first steps are done. Infallible (FST-022): a part that cannot be
/// read counts as not met. Always the user's portfolio, also while the demo is open (FST-021).
#[tauri::command]
#[specta::specta]
pub async fn get_first_steps(app: tauri::AppHandle) -> FirstSteps {
    // Taken from the handle, owned, so the read can await and stay infallible.
    let uc = Arc::clone(app.state::<Arc<FirstStepsUseCase>>().inner());
    uc.read().await
}
