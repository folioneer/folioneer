//! Wire-facing error surface for the problem report (REP-012, REP-034, docs/error-model.md).

use serde::Serialize;
use specta::Type;

/// Flat error enum for the report's commands; serializes as `{ "code": "..." }`.
#[derive(Debug, thiserror::Error, Serialize, Type, Clone, PartialEq, Eq)]
#[serde(tag = "code")]
pub enum ProblemReportError {
    /// REP-012 — nothing was written.
    #[error("The report has no text")]
    EmptyText,
    /// REP-012 — the text is over its limit.
    #[error("The report's text is too long")]
    TextTooLong,
    /// REP-032, REP-034 — the computer could not open the email, or it would not fit in a link;
    /// or the guide was not opened.
    #[error("It was not opened")]
    NotOpened,
}
