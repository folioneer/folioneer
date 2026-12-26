//! A restore made before the portfolio is open: a newer version changed it, and this one can
//! neither open nor change it (UPD-040, UPD-041, BAK-029).

use std::path::PathBuf;

use serde::Serialize;
use specta::Type;

use super::error::BackupError;
use super::orchestrator::{
    found, kept_copy, listed, not_replaced, refused, BackupSummary, KeptCopy, RestoreSource,
};
use crate::core::logger::BACKEND;
use crate::core::{Candidate, CandidateRefused, RestoredAtStart, UnopenedPortfolio, WayBack};

/// UPD-041 — the copy offered in place of a portfolio too recent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct OfferedCopy {
    /// The copy, restored by its identifier.
    pub copy: KeptCopy,
    /// What it holds.
    pub holds: BackupSummary,
}

/// BAK-029 — restores a copy or a backup file in place of a portfolio too recent.
pub struct RestoreAtStartUseCase {
    portfolio: UnopenedPortfolio,
    way_back: WayBack,
    /// The version that changed the portfolio, when known.
    version_left: Option<String>,
    version_reached: &'static str,
    /// One restore at a time.
    restoring: tokio::sync::Mutex<()>,
}

impl RestoreAtStartUseCase {
    /// The use case over the portfolio of `folder`, which `version_left` changed, as `version`
    /// runs.
    pub fn new(folder: PathBuf, version: &'static str, version_left: Option<String>) -> Self {
        Self {
            way_back: WayBack::in_folder(&folder),
            portfolio: UnopenedPortfolio::new(folder, version),
            version_left,
            version_reached: version,
            restoring: tokio::sync::Mutex::new(()),
        }
    }

    /// UPD-041 — the copy offered, when this version can read one.
    pub async fn offered_copy(&self) -> Result<Option<OfferedCopy>, BackupError> {
        let offered = self.portfolio.copy_offered().await.map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "restore at start: the copies could not be read");
            match e {
                // BAK-034 — nothing is wrong with the copies.
                CandidateRefused::NotCopied(_) => BackupError::NotCopied,
                _ => BackupError::DatabaseError,
            }
        })?;
        Ok(offered.map(|(file, summary)| OfferedCopy {
            copy: kept_copy(&file),
            holds: summary.into(),
        }))
    }

    /// BAK-029 — what `source` holds. Nothing changes.
    pub async fn holds(&self, source: &RestoreSource) -> Result<BackupSummary, BackupError> {
        Ok(self.candidate(source).await?.1.summary.into())
    }

    /// BAK-029, BAK-033 — replaces the portfolio in place with `source`, once put aside; kept to
    /// be told by the application started on it (UPD-047).
    pub async fn restore(&self, source: &RestoreSource) -> Result<(), BackupError> {
        let _one_at_a_time = self.restoring.lock().await;
        let (copy, candidate) = self.candidate(source).await?;
        self.portfolio
            .replace(&candidate)
            .await
            .map_err(not_replaced)?;
        tracing::info!(target: BACKEND, "portfolio restored before it was open (BAK-029)");
        let restored = RestoredAtStart {
            copied_at: copy.map(|copy| copy.made_at),
            left_by: candidate.summary.app_version.clone(),
            version_left: self.version_left.clone(),
            version_reached: self.version_reached.to_string(),
        };
        // The portfolio is restored either way: only the line that says so is lost.
        if let Err(e) = self.way_back.keep_restored(Some(restored)) {
            tracing::error!(target: BACKEND, err = ?e, "restore at start: not kept to be told (UPD-047)");
        }
        Ok(())
    }

    /// `source` read whole, with the copy it is when it is one.
    async fn candidate(
        &self,
        source: &RestoreSource,
    ) -> Result<(Option<KeptCopy>, Candidate), BackupError> {
        let (copy, path) = match source {
            RestoreSource::File { path } => (None, PathBuf::from(path)),
            RestoreSource::KeptCopy { id } => {
                let (copy, path) = found(listed(self.portfolio.kept_copies())?, id)?;
                (Some(copy), path)
            }
        };
        let candidate = self.portfolio.candidate(&path).await.map_err(refused)?;
        Ok((copy, candidate))
    }
}
