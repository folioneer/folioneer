//! The support theme: what keeps the application working — a problem told to the maintainer, and
//! its new versions.

/// Problem report (REP): what a user tells the maintainer, handed to their email program.
pub mod problem_report;
/// Application auto-update: detection, download, and installation (UPD spec).
#[cfg(feature = "app")]
pub mod update_checker;
