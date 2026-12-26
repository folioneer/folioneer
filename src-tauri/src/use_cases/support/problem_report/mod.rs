//! Problem report (REP): what a user wrote, with the build, the system and the latest lines of
//! the log, opened as an email where they read theirs. Nothing is sent from here.

/// Tauri command handlers.
#[cfg(feature = "app")]
pub mod api;
/// Opens the browser or the email program of this computer (REP-034).
#[cfg(feature = "app")]
pub mod email_opener;
/// Flat wire-facing error enum (`ProblemReportError`).
pub mod error;
/// What of a log line can be read in a report.
mod masking;
/// The report, its message and its email.
pub mod orchestrator;

#[cfg(feature = "app")]
pub use api::*;
pub use error::ProblemReportError;
pub use orchestrator::{
    system_name, EmailOpener, EmailPlace, ProblemReport, ProblemReportUseCase, ReportRequest,
};

/// The report of this build on this computer, its log in `log_dir`.
#[cfg(feature = "app")]
pub fn of_this_computer(log_dir: &std::path::Path) -> ProblemReportUseCase {
    ProblemReportUseCase::new(
        crate::core::log_lines::LogLines::new(log_dir),
        env!("CARGO_PKG_VERSION"),
        crate::extensions::distribution_channel(),
        orchestrator::system_name(),
        std::sync::Arc::new(email_opener::SystemEmailOpener),
    )
}
