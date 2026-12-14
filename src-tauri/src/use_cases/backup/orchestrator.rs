//! Saves, compares and restores the portfolio (BAK-010 to BAK-032).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use specta::Type;

use super::error::BackupError;
use crate::core::event_bus::Event;
use crate::core::logger::BACKEND;
use crate::core::{
    Candidate, CandidateRefused, CopyOrigin, KeptFile, PortfolioStore, PortfolioSummary,
    ReplaceRefused, SideEffectEventBus,
};
use crate::shared::infrastructure::chosen_folder::write_file;

/// BAK-012 — the extension of a backup file.
const EXTENSION: &str = "folioneer";

/// BAK-027 — the AI agents connected to the application.
#[async_trait]
pub trait AgentsConnected: Send + Sync {
    /// The name each connected agent gave.
    fn names(&self) -> Vec<String>;

    /// Ends every session and waiting request, then waits for what was being recorded. No
    /// agent connects until what is returned is dropped.
    async fn disconnect(&self) -> Box<dyn AgentsKeptOut>;
}

/// Keeps the AI agents out while it lives.
pub trait AgentsKeptOut: Send {}

/// BAK-013 — the file a save wrote.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct BackupReport {
    /// The file written.
    pub written_to: String,
}

/// BAK — what tells two portfolios apart before one replaces the other.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct BackupSummary {
    /// The version of the application that last opened it, absent when not known.
    pub app_version: Option<String>,
    /// How many accounts it holds, over every profile.
    pub accounts: u32,
    /// How many transactions they hold.
    pub transactions: u32,
    /// The date of the latest one, absent when there is none.
    pub latest_transaction: Option<String>,
}

impl From<PortfolioSummary> for BackupSummary {
    fn from(summary: PortfolioSummary) -> Self {
        Self {
            app_version: summary.app_version,
            accounts: summary.accounts,
            transactions: summary.transactions,
            latest_transaction: summary.latest_transaction,
        }
    }
}

/// BAK-020, BAK-027 — what the user reads before confirming a restore.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct RestoreComparison {
    /// The portfolio in place.
    pub in_place: BackupSummary,
    /// What would replace it.
    pub restored: BackupSummary,
    /// BAK-023 — whether the portfolio in place is put aside: one with no account and no asset
    /// is not.
    pub puts_aside: bool,
    /// The AI agents the restore disconnects, by name.
    pub connected_agents: Vec<String>,
}

/// BAK-021 — what a restore reads.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Type)]
#[serde(tag = "kind")]
pub enum RestoreSource {
    /// A backup file.
    File {
        /// Where it is.
        path: String,
    },
    /// A copy kept on this computer (BAK-030).
    KeptCopy {
        /// Its identifier in the list.
        id: String,
    },
}

/// BAK-023 — what a restore did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct RestoreReport {
    /// Whether the portfolio in place was put aside: one with no account and no asset is not.
    pub put_aside: bool,
}

/// Where a kept copy comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
pub enum KeptCopyOrigin {
    /// Made before an update (UPD-032).
    BeforeUpdate,
    /// Put aside by a restore (BAK-023).
    PutAside,
}

/// BAK-030 — a copy of the portfolio kept on this computer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct KeptCopy {
    /// Names it when it is restored.
    pub id: String,
    /// Where it comes from.
    pub origin: KeptCopyOrigin,
    /// The version that last opened the portfolio copied, absent when not known.
    pub app_version: Option<String>,
    /// When it was made, as an RFC 3339 timestamp.
    pub made_at: String,
}

/// BAK — saves the user's portfolio and restores another in its place.
pub struct BackupUseCase {
    store: Arc<PortfolioStore>,
    agents: Arc<dyn AgentsConnected>,
    event_bus: Arc<SideEffectEventBus>,
    /// One restore at a time.
    restoring: tokio::sync::Mutex<()>,
}

impl BackupUseCase {
    /// The use case over the user's portfolio, never the demo's (DEM-022).
    pub fn new(
        store: Arc<PortfolioStore>,
        agents: Arc<dyn AgentsConnected>,
        event_bus: Arc<SideEffectEventBus>,
    ) -> Self {
        Self {
            store,
            agents,
            event_bus,
            restoring: tokio::sync::Mutex::new(()),
        }
    }

    /// BAK-010 to BAK-013 — saves the portfolio to one file in `folder`.
    pub async fn save(&self, folder: &Path) -> Result<BackupReport, BackupError> {
        if !tokio::fs::metadata(folder)
            .await
            .is_ok_and(|metadata| metadata.is_dir())
        {
            return Err(BackupError::FolderUnavailable);
        }
        let backup = self.store.backup().await.map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "backup: the portfolio could not be read whole");
            BackupError::WriteFailed
        })?;
        let today = chrono::Local::now().format("%Y-%m-%d");
        let stem = format!("folioneer-backup-v{}-{today}", self.store.version());
        let written_to = write_file(folder, &stem, EXTENSION, &backup)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "backup: write failed");
                BackupError::WriteFailed
            })?;
        // FST-014 — the backup is there either way: the step alone stays not done.
        if let Err(e) = self.store.keep_backed_up().await {
            tracing::error!(target: BACKEND, err = ?e, "backup: that it was saved could not be kept");
        }
        Ok(BackupReport {
            written_to: written_to.to_string_lossy().into_owned(),
        })
    }

    /// BAK-030 — the copies kept on this computer: the portfolios put aside, then the updates'
    /// copies, each latest first.
    pub fn kept_copies(&self) -> Result<Vec<KeptCopy>, BackupError> {
        Ok(self.files()?.into_iter().map(|(copy, _)| copy).collect())
    }

    fn files(&self) -> Result<Vec<(KeptCopy, PathBuf)>, BackupError> {
        listed(self.store.kept_copies())
    }

    /// BAK-020, BAK-027 — what the portfolio in place and `source` hold, and which agents a
    /// restore disconnects. Nothing changes.
    pub async fn compare(&self, source: &RestoreSource) -> Result<RestoreComparison, BackupError> {
        let candidate = self.candidate(source).await?;
        let in_place = self.store.summary().await.map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "backup: the portfolio in place could not be read");
            BackupError::DatabaseError
        })?;
        Ok(RestoreComparison {
            puts_aside: !in_place.empty,
            in_place: in_place.into(),
            restored: candidate.summary.into(),
            connected_agents: self.agents.names(),
        })
    }

    /// BAK-023 to BAK-027 — replaces the portfolio in place with `source`, once it is put
    /// aside.
    pub async fn restore(&self, source: &RestoreSource) -> Result<RestoreReport, BackupError> {
        let _one_at_a_time = self.restoring.lock().await;
        // Read whole first: what is refused disconnects nobody.
        let candidate = self.candidate(source).await?;
        let _kept_out = self.agents.disconnect().await;
        let put_aside = self.store.replace(&candidate).await.map_err(not_replaced)?;
        tracing::info!(target: BACKEND, put_aside, "portfolio restored (BAK-024)");
        self.event_bus.publish(Event::PortfolioRestored);
        Ok(RestoreReport { put_aside })
    }

    async fn candidate(&self, source: &RestoreSource) -> Result<Candidate, BackupError> {
        let path = match source {
            RestoreSource::File { path } => PathBuf::from(path),
            RestoreSource::KeptCopy { id } => found(self.files()?, id)?.1,
        };
        self.store.candidate(&path).await.map_err(refused)
    }
}

/// BAK-030 — the copies as a surface reads them, each with its file.
pub(super) fn listed(
    files: anyhow::Result<Vec<KeptFile>>,
) -> Result<Vec<(KeptCopy, PathBuf)>, BackupError> {
    let files = files.map_err(|e| {
        tracing::error!(target: BACKEND, err = ?e, "backup: the copies could not be listed");
        BackupError::DatabaseError
    })?;
    Ok(files
        .into_iter()
        .map(|file| (kept_copy(&file), file.path))
        .collect())
}

pub(super) fn kept_copy(file: &KeptFile) -> KeptCopy {
    let (origin, folder) = match file.origin {
        CopyOrigin::BeforeUpdate => (KeptCopyOrigin::BeforeUpdate, "update"),
        CopyOrigin::PutAside => (KeptCopyOrigin::PutAside, "put-aside"),
    };
    let name = file.path.file_name().unwrap_or_default().to_string_lossy();
    KeptCopy {
        id: format!("{folder}/{name}"),
        origin,
        app_version: file.app_version.clone(),
        made_at: file.made_at.to_rfc3339(),
    }
}

/// BAK-021 — the copy `id` names among those listed.
pub(super) fn found(
    files: Vec<(KeptCopy, PathBuf)>,
    id: &str,
) -> Result<(KeptCopy, PathBuf), BackupError> {
    files
        .into_iter()
        .find(|(copy, _)| copy.id == id)
        .ok_or(BackupError::CopyGone)
}

/// BAK-022 — what a surface is told of a restore refused.
pub(super) fn refused(e: CandidateRefused) -> BackupError {
    tracing::warn!(target: BACKEND, err = ?e, "restore: refused");
    match e {
        CandidateRefused::Unreadable(_) => BackupError::Unreadable,
        CandidateRefused::NotCopied(_) => BackupError::NotPutAside,
        CandidateRefused::Newer { version } => BackupError::NewerVersion { version },
    }
}

/// BAK-023, BAK-024 — what a surface is told of a replacement that did not take place.
pub(super) fn not_replaced(e: ReplaceRefused) -> BackupError {
    tracing::error!(target: BACKEND, err = ?e, "restore: nothing was replaced");
    match e {
        ReplaceRefused::NotPutAside(_) => BackupError::NotPutAside,
        ReplaceRefused::Failed(_) => BackupError::NotReplaced,
    }
}
