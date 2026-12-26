//! What the data folder holds beside the portfolio: the copies kept (BAK-030), the portfolios put
//! aside among them (BAK-023, BAK-031), and where a candidate is prepared.

use std::path::{Path, PathBuf};

use anyhow::Context;
use chrono::{DateTime, Utc};
use sqlx::sqlite::SqliteConnection;

use super::db::MIGRATOR;
use super::portfolio_candidate::{Candidate, CandidateRefused, WorkingFolder};
use super::portfolio_copy::{copies_in, write_copy, COPIES_DIRNAME, DATABASE_FILENAME};
use crate::core::logger::BACKEND;

/// BAK-023 — the folder beside the portfolio that holds the ones put aside by a restore, apart
/// from the updates' copies (BAK-032).
const PUT_ASIDE_DIRNAME: &str = "put-aside";

/// BAK-031 — how many portfolios put aside are kept.
const PUT_ASIDE_KEPT: usize = 3;

/// Where a backup is prepared and a candidate is read, beside the portfolio.
const WORKING_DIRNAME: &str = "restoring";

/// Where a kept copy comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CopyOrigin {
    /// Made before an update (UPD-032).
    BeforeUpdate,
    /// Put aside by a restore (BAK-023).
    PutAside,
}

/// BAK-030 — a copy of the portfolio kept on this computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptFile {
    /// Where it comes from.
    pub origin: CopyOrigin,
    /// The version that last opened the portfolio copied, when known.
    pub app_version: Option<String>,
    /// When the copy was made.
    pub made_at: DateTime<Utc>,
    /// Its file.
    pub path: PathBuf,
}

/// The data folder.
pub(super) struct PortfolioFolder(PathBuf);

impl PortfolioFolder {
    pub(super) fn new(folder: PathBuf) -> Self {
        Self(folder)
    }

    /// The portfolio in place.
    pub(super) fn portfolio(&self) -> PathBuf {
        self.0.join(DATABASE_FILENAME)
    }

    /// Deletes what a backup or a restore the computer stopped in left half-done.
    pub(super) fn sweep_leftovers(&self) {
        let working = self.0.join(WORKING_DIRNAME);
        match std::fs::remove_dir_all(&working) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                tracing::warn!(target: BACKEND, folder = %working.display(), err = %e, "What a stopped backup or restore left not deleted");
            }
            _ => {}
        }
    }

    pub(super) fn working_folder(&self) -> anyhow::Result<WorkingFolder> {
        WorkingFolder::new(&self.0.join(WORKING_DIRNAME))
    }

    /// BAK-021, BAK-022, BAK-025 — reads what is at `path` as a portfolio that could take the
    /// place of the one here.
    pub(super) async fn candidate(&self, path: &Path) -> Result<Candidate, CandidateRefused> {
        let folder = self.working_folder().map_err(CandidateRefused::NotCopied)?;
        Candidate::read(path, folder, &MIGRATOR).await
    }

    /// BAK-030 — the copies kept: the portfolios put aside, then the updates' copies, each
    /// latest first.
    pub(super) fn kept_copies(&self) -> anyhow::Result<Vec<KeptFile>> {
        let mut kept = Vec::new();
        for (dirname, origin) in [
            (PUT_ASIDE_DIRNAME, CopyOrigin::PutAside),
            (COPIES_DIRNAME, CopyOrigin::BeforeUpdate),
        ] {
            kept.extend(
                copies_in(&self.0.join(dirname))?
                    .into_iter()
                    .map(|copy| KeptFile {
                        origin,
                        app_version: copy.version,
                        made_at: copy.made_at.and_utc(),
                        path: copy.path,
                    }),
            );
        }
        Ok(kept)
    }

    /// BAK-023 — copies the portfolio open on `conn`, last opened by `last`, beside it.
    pub(super) async fn put_aside(
        &self,
        conn: &mut SqliteConnection,
        last: Option<&str>,
    ) -> anyhow::Result<PathBuf> {
        write_copy(conn, &self.0.join(PUT_ASIDE_DIRNAME), last)
            .await
            .context("Failed to put the portfolio aside")
    }

    /// BAK-031 — deletes all but the latest portfolios put aside; one that cannot be is left.
    /// `current`, the one just put aside, is the latest even when the clock went back.
    pub(super) fn keep_three_put_aside(&self, current: &Path) {
        let mut copies = match copies_in(&self.0.join(PUT_ASIDE_DIRNAME)) {
            Ok(copies) => copies,
            Err(e) => {
                tracing::warn!(target: BACKEND, err = %e, "older portfolios put aside not deleted (BAK-031)");
                return;
            }
        };
        copies.sort_by_key(|copy| copy.path != current);
        for copy in copies.iter().skip(PUT_ASIDE_KEPT) {
            if let Err(e) = std::fs::remove_file(&copy.path) {
                tracing::warn!(target: BACKEND, copy = %copy.path.display(), err = %e, "older portfolio put aside not deleted (BAK-031)");
            }
        }
    }
}
