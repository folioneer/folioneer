//! Wire-facing error surface for the backup (BAK-013, BAK-022, BAK-023, BAK-034, docs/error-model.md).

use serde::Serialize;
use specta::Type;

/// Flat error enum for the backup commands; serializes as `{ "code": "..." }`. Whatever a
/// restore is refused for, the portfolio in place is untouched.
#[derive(Debug, thiserror::Error, Serialize, Type, Clone, PartialEq)]
#[serde(tag = "code")]
pub enum BackupError {
    /// BAK-013 — the chosen folder does not exist, is not a folder, or is not the one picked.
    #[error("The chosen folder is not available")]
    FolderUnavailable,
    /// BAK-013 — writing failed; nothing of the backup is left behind.
    #[error("The backup could not be written")]
    WriteFailed,
    /// BAK-022 — what is restored cannot be read, is not a whole portfolio, cannot be brought
    /// up to date, or is a file the user did not pick.
    #[error("What is restored cannot be read as a whole portfolio")]
    Unreadable,
    /// BAK-022 — it holds data a newer version wrote that this one does not know.
    #[error("What is restored was written by a newer version")]
    NewerVersion {
        /// That version, when the portfolio kept it.
        version: Option<String>,
    },
    /// BAK-021 — the copy is no longer kept on this computer.
    #[error("The copy is no longer there")]
    CopyGone,
    /// BAK-034 — this computer has no room to copy what is restored apart, or to bring it up to
    /// date there.
    #[error("What is restored could not be copied to this computer")]
    NotCopied,
    /// BAK-023 — the portfolio in place could not be put aside.
    #[error("The portfolio in place could not be put aside")]
    NotPutAside,
    /// BAK-024 — the replacement failed and was undone whole.
    #[error("The portfolio could not be replaced")]
    NotReplaced,
    /// A read failed; the cause is logged server-side.
    #[error("An unexpected database error occurred")]
    DatabaseError,
}

#[cfg(test)]
#[path = "error_tests.rs"]
mod tests;
