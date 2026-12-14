//! What a way back to another version leaves on this computer, beside the portfolio: the versions
//! no longer offered (UPD-043), and the restore still to be told (UPD-047).

use std::path::{Path, PathBuf};

use anyhow::Context;
use serde::{Deserialize, Serialize};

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

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    versions_left: Vec<String>,
    restored: Option<RestoredAtStart>,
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
        if self.was_left(version) {
            return Ok(());
        }
        self.change(|kept| kept.versions_left.push(version.to_string()))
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
