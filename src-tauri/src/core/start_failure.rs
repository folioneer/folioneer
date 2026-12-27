//! What stopped the portfolio from opening, as the window and a problem report tell it.

use std::path::PathBuf;

use serde::Serialize;

use super::way_back::UpdateStep;

/// UPD-034 — a migration failed and the copy made before it was put back.
#[derive(Debug, thiserror::Error)]
#[error("Failed to run database migrations")]
pub(super) struct MigrationRestored {
    /// The folder that holds the copies.
    pub backups_dir: PathBuf,
    /// The version that last opened the portfolio, when known.
    pub version: Option<String>,
    #[source]
    pub(super) source: sqlx::migrate::MigrateError,
}

/// UPD-047 — the kind of a migration's error: a name, never its sentence.
pub(super) fn kind_of(error: &sqlx::migrate::MigrateError) -> &'static str {
    use sqlx::migrate::MigrateError;
    match error {
        MigrateError::Execute(_) | MigrateError::ExecuteMigration(..) => "MigrationFailed",
        MigrateError::VersionMissing(_) => "MigrationMissing",
        MigrateError::VersionMismatch(_) => "MigrationChanged",
        MigrateError::Dirty(_) => "MigrationUnfinished",
        _ => "Migration",
    }
}

/// UPD-040 — a newer version wrote the portfolio's data in a form this one does not know; it was
/// neither opened nor changed.
#[derive(Debug, thiserror::Error)]
#[error("A newer version changed the form of the portfolio's data")]
pub(super) struct PortfolioTooRecent {
    /// The version that last opened it, when known.
    pub version: Option<String>,
}

/// The step an opening stopped at, known only where it fails.
#[derive(Debug)]
pub(super) struct StoppedAt {
    step: UpdateStep,
    /// The version that last opened the portfolio, when known.
    version: Option<String>,
    /// The kind of the error, when the one that follows is another's.
    error: Option<String>,
}

impl StoppedAt {
    pub(super) fn step(step: UpdateStep, version: Option<String>) -> Self {
        Self {
            step,
            version,
            error: None,
        }
    }

    pub(super) fn with_error(self, error: String) -> Self {
        Self {
            error: Some(error),
            ..self
        }
    }

    /// `error`, which stopped it there.
    pub(super) fn after(self, error: anyhow::Error) -> anyhow::Error {
        error.context(self)
    }
}

impl std::fmt::Display for StoppedAt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self.step {
            UpdateStep::Copy => "Failed to copy the portfolio",
            UpdateStep::Migration => "Failed to run database migrations",
            UpdateStep::Opening => "Failed to open the portfolio",
        })
    }
}

/// REP-018 — the kind of the first error of `error` that has one: a name or a code, never a
/// sentence.
fn name_of(error: &anyhow::Error) -> String {
    for cause in error.chain() {
        if let Some(error) = cause.downcast_ref::<sqlx::migrate::MigrateError>() {
            return kind_of(error).to_string();
        }
        if let Some(sqlx::Error::Database(error)) = cause.downcast_ref::<sqlx::Error>() {
            return match error.code() {
                Some(code) => format!("DatabaseError {code}"),
                None => "DatabaseError".to_string(),
            };
        }
        if let Some(error) = cause.downcast_ref::<std::io::Error>() {
            return format!("{:?}", error.kind());
        }
    }
    "Other".to_string()
}

/// UPD-018 — what the window is told when the portfolio could not be opened.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(tag = "kind")]
pub enum StartFailure {
    /// UPD-040 — a newer version changed the form of its data.
    TooRecent {
        /// The version running.
        running: String,
        /// The version that last opened the portfolio, when known.
        version: Option<String>,
    },
    /// UPD-034 — a migration failed, and the portfolio was put back.
    PutBack {
        /// The version running, which could not update the portfolio.
        running: String,
        /// The version that last opened the portfolio, when known.
        version: Option<String>,
        /// The kind of the error: a name, never its sentence (REP-018).
        error: String,
        /// The error, as the log has it.
        detail: String,
        /// The folder that holds the copies.
        backups_dir: String,
    },
    /// UPD-048, and a copy UPD-038 could not make: any other reason.
    NotOpened {
        /// The version running.
        running: String,
        /// The version that last opened the portfolio, when known.
        version: Option<String>,
        /// The step that failed.
        step: UpdateStep,
        /// The kind of the error: a name, never its sentence (REP-018).
        error: String,
        /// The error, as the log has it.
        detail: String,
    },
}

impl StartFailure {
    /// What `error`, met while opening the portfolio, is to the window.
    pub fn from_error(error: &anyhow::Error) -> Self {
        if let Some(too_recent) = error.downcast_ref::<PortfolioTooRecent>() {
            return Self::TooRecent {
                running: env!("CARGO_PKG_VERSION").to_string(),
                version: too_recent.version.clone(),
            };
        }
        let running = env!("CARGO_PKG_VERSION").to_string();
        let detail = format!("{error:#}");
        if let Some(restored) = error.downcast_ref::<MigrationRestored>() {
            return Self::PutBack {
                running,
                version: restored.version.clone(),
                error: kind_of(&restored.source).to_string(),
                detail,
                backups_dir: restored.backups_dir.to_string_lossy().into_owned(),
            };
        }
        let stopped = error.downcast_ref::<StoppedAt>();
        Self::NotOpened {
            running,
            version: stopped.and_then(|stopped| stopped.version.clone()),
            step: stopped.map_or(UpdateStep::Opening, |stopped| stopped.step),
            error: stopped
                .and_then(|stopped| stopped.error.clone())
                .unwrap_or_else(|| name_of(error)),
            detail,
        }
    }
}

#[cfg(test)]
#[path = "start_failure_tests.rs"]
mod tests;
