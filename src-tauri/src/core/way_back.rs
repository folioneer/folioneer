//! What a way back to another version leaves on this computer, beside the portfolio: the versions
//! no longer offered (UPD-043), and the failed update and the restore still to be told (UPD-047).

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::Context;
use serde::{Deserialize, Deserializer, Serialize};

use crate::core::logger::BACKEND;

/// The file beside the portfolio.
const FILE_NAME: &str = "way-back.json";

/// UPD-047 — a restore made before the portfolio was open, told once.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct RestoredAtStart {
    /// When the copy restored was made, as an RFC 3339 timestamp; none for a backup file.
    pub copied_at: Option<String>,
    /// The version that left it as it is, when known.
    pub left_by: Option<String>,
    /// The version that had changed the portfolio, when known.
    pub version_left: Option<String>,
    /// The version that restored it.
    pub version_reached: String,
}

/// UPD-047 — an update that failed, until the version used before has told it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct FailedUpdate {
    /// The version used before, when known.
    pub from: Option<String>,
    /// The version it was going to.
    pub version: String,
    /// The step that failed.
    pub step: UpdateStep,
    /// The kind of the error: a name, never a sentence nor a detail of it.
    pub error: String,
    /// Whether the portfolio was put back (UPD-034).
    pub put_back: bool,
}

/// The step an update failed at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub enum UpdateStep {
    /// The copy made before the migrations (UPD-032).
    Copy,
    /// A migration (UPD-034).
    Migration,
    /// The opening of the portfolio, whatever its form (UPD-048).
    Opening,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    versions_left: Vec<String>,
    #[serde(deserialize_with = "known_failure")]
    failed_update: Option<FailedUpdate>,
    restored: Option<RestoredAtStart>,
}

impl Kept {
    fn leave(&mut self, version: &str) {
        if !self.versions_left.iter().any(|left| left == version) {
            self.versions_left.push(version.to_string());
        }
    }
}

/// A later version writes what this one reads: a failure it cannot read is lost alone.
fn known_failure<'de, D: Deserializer<'de>>(written: D) -> Result<Option<FailedUpdate>, D::Error> {
    let written = serde_json::Value::deserialize(written)?;
    Ok(serde_json::from_value(written).unwrap_or_default())
}

/// What is kept in the data folder of a way back.
#[derive(Debug, Clone)]
pub struct WayBack {
    path: PathBuf,
}

impl WayBack {
    /// What the data folder `folder` keeps.
    pub fn in_folder(folder: &Path) -> Self {
        Self {
            path: folder.join(FILE_NAME),
        }
    }

    /// UPD-043 — whether `version` is no longer offered.
    pub fn was_left(&self, version: &str) -> bool {
        self.read().versions_left.iter().any(|left| left == version)
    }

    /// UPD-043 — `version` is no longer offered.
    pub fn leave(&self, version: &str) -> anyhow::Result<()> {
        self.change(|kept| kept.leave(version))
    }

    /// UPD-047 — the failed update still to be told.
    pub fn failed_update(&self) -> Option<FailedUpdate> {
        self.read().failed_update
    }

    /// UPD-047 — keeps a failed update until it is told, or forgets it.
    pub fn keep_failed_update(&self, failed: Option<FailedUpdate>) -> anyhow::Result<()> {
        self.change(|kept| kept.failed_update = failed)
    }

    /// UPD-043, UPD-047 — an update that could not update the portfolio: told by the version used
    /// before, and no longer offered.
    pub(super) fn update_failed(&self, failed: FailedUpdate) -> anyhow::Result<()> {
        self.change(|kept| {
            kept.leave(&failed.version);
            kept.failed_update = Some(failed);
        })
    }

    /// UPD-047 — `version` opened the portfolio: its own failure is forgotten.
    pub(super) fn opened_by(&self, version: &str) -> anyhow::Result<()> {
        match self.failed_update() {
            Some(failed) if failed.version == version => self.keep_failed_update(None),
            _ => Ok(()),
        }
    }

    /// UPD-047 — the restore still to be told.
    pub fn restored(&self) -> Option<RestoredAtStart> {
        self.read().restored
    }

    /// UPD-047 — keeps a restore until it is told, or forgets it.
    pub fn keep_restored(&self, restored: Option<RestoredAtStart>) -> anyhow::Result<()> {
        self.change(|kept| kept.restored = restored)
    }

    /// Nothing, when there is no file or it cannot be read: a start never depends on it.
    fn read(&self) -> Kept {
        let text = match std::fs::read(&self.path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Kept::default(),
            Err(e) => {
                tracing::warn!(target: BACKEND, err = ?e.kind(), "what a way back left is not readable");
                return Kept::default();
            }
        };
        serde_json::from_slice(&text).unwrap_or_else(|_| {
            tracing::warn!(target: BACKEND, "what a way back left is not readable");
            Kept::default()
        })
    }

    fn change(&self, change: impl FnOnce(&mut Kept)) -> anyhow::Result<()> {
        // One change at a time: each rewrites the whole file.
        static CHANGING: Mutex<()> = Mutex::new(());
        let _changing = CHANGING.lock().unwrap_or_else(|e| e.into_inner());
        let mut kept = self.read();
        change(&mut kept);
        // Written apart, then renamed: the file is never half-written.
        let written = self.path.with_extension("partial");
        std::fs::write(&written, serde_json::to_vec(&kept)?)
            .and_then(|()| std::fs::rename(&written, &self.path))
            .with_context(|| format!("Failed to write {:?}", self.path))
    }
}

#[cfg(test)]
#[path = "way_back_tests.rs"]
mod tests;
