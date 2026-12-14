// Allow unreachable lint as tauri::command and specta::specta macros generate false positives
#![allow(clippy::unreachable)]

use std::sync::Arc;
use tauri::State;

use super::error::ProblemReportError;
use super::orchestrator::{EmailPlace, ProblemReport, ProblemReportUseCase, ReportRequest};

/// REP-010 to REP-022 — all that is added to the user's text, as it will be sent.
#[tauri::command]
#[specta::specta]
pub async fn get_problem_report(
    uc: State<'_, Arc<ProblemReportUseCase>>,
    request: ReportRequest,
) -> Result<ProblemReport, ProblemReportError> {
    Ok(uc.report(&request).await)
}

/// REP-012, REP-033 — the whole message, for the user to copy.
#[tauri::command]
#[specta::specta]
pub async fn get_problem_report_message(
    uc: State<'_, Arc<ProblemReportUseCase>>,
    request: ReportRequest,
) -> Result<String, ProblemReportError> {
    uc.message(&request).await
}

/// REP-030 to REP-036 — opens the message, ready to be sent, in the place the user chose.
#[tauri::command]
#[specta::specta]
pub async fn send_problem_report(
    uc: State<'_, Arc<ProblemReportUseCase>>,
    request: ReportRequest,
    place: EmailPlace,
) -> Result<(), ProblemReportError> {
    uc.send(&request, place).await
}
