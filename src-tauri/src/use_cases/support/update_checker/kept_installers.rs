//! The installers kept on this computer, so that a version can be installed again without a
//! network (UPD-044, UPD-049).

use std::path::{Path, PathBuf};

use anyhow::Context;
use tauri_plugin_updater::Update;

use crate::core::BACKEND;

/// The folder beside the portfolio.
const FOLDER_NAME: &str = "installers";

/// An installer as it was downloaded, and the release it was published in, which holds its
/// signature.
pub(super) struct KeptInstaller {
    pub release: serde_json::Value,
    pub bytes: Vec<u8>,
}

/// The installers of the data folder.
#[derive(Debug, Clone)]
pub(super) struct KeptInstallers {
    folder: PathBuf,
}

impl KeptInstallers {
    /// The ones the data folder `folder` keeps.
    pub(super) fn in_folder(folder: &Path) -> Self {
        Self {
            folder: folder.join(FOLDER_NAME),
        }
    }

    /// Whether the installer of `version` is here.
    pub(super) async fn holds(&self, version: &semver::Version) -> bool {
        let here = |file| async { tokio::fs::try_exists(file).await.unwrap_or(false) };
        here(self.release_file(version)).await && here(self.installer_file(version)).await
    }

    /// The installer of `version`; none when it is not here, or cannot be read.
    pub(super) async fn read(&self, version: &semver::Version) -> Option<KeptInstaller> {
        let release = tokio::fs::read(self.release_file(version)).await.ok()?;
        Some(KeptInstaller {
            release: serde_json::from_slice(&release).ok()?,
            bytes: tokio::fs::read(self.installer_file(version)).await.ok()?,
        })
    }

    /// Keeps the installer `bytes` of `update`.
    pub(super) async fn keep(&self, update: &Update, bytes: &[u8]) -> anyhow::Result<()> {
        let version: semver::Version = update.version.parse().context("Not a version")?;
        tokio::fs::create_dir_all(&self.folder)
            .await
            .context("Failed to create the folder of the installers")?;
        let release =
            serde_json::to_vec(&update.raw_json).context("Failed to write the release")?;
        self.place(&release, &self.release_file(&version)).await?;
        self.place(bytes, &self.installer_file(&version)).await
    }

    /// Written apart, then renamed: a half-written file is never taken for one.
    async fn place(&self, bytes: &[u8], file: &Path) -> anyhow::Result<()> {
        let written = file.with_extension("partial");
        tokio::fs::write(&written, bytes)
            .await
            .context("Failed to write an installer")?;
        tokio::fs::rename(&written, file)
            .await
            .context("Failed to keep an installer")
    }

    /// Deletes every installer but those of `versions`. One that cannot be deleted stays.
    pub(super) async fn keep_only(&self, versions: &[&semver::Version]) {
        let kept: Vec<PathBuf> = versions
            .iter()
            .flat_map(|version| [self.release_file(version), self.installer_file(version)])
            .collect();
        let Ok(mut entries) = tokio::fs::read_dir(&self.folder).await else {
            return;
        };
        while let Ok(Some(entry)) = entries.next_entry().await {
            if !kept.contains(&entry.path()) {
                if let Err(e) = tokio::fs::remove_file(entry.path()).await {
                    tracing::warn!(target: BACKEND, err = ?e.kind(), "Installer not deleted (UPD-044)");
                }
            }
        }
    }

    fn release_file(&self, version: &semver::Version) -> PathBuf {
        self.folder.join(format!("{version}.json"))
    }

    fn installer_file(&self, version: &semver::Version) -> PathBuf {
        self.folder.join(format!("{version}.installer"))
    }
}
