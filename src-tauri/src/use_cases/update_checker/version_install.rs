//! Installs a given version in place of the running one: the automatic return after a failed
//! migration (UPD-045), and the version the user asks for from a refused start (UPD-042).

use std::sync::{atomic::AtomicU64, Arc};

use semver::Version;
use tauri::{AppHandle, Emitter, Manager, Runtime, Url};
use tauri_plugin_updater::{Error, Update};

use super::error::{UpdateError, VersionInstallError};
use super::kept_installers::KeptInstallers;
use super::service::{
    channel_updater, managed_channel, progress_after, status_at, Downloaded, UpdateChannel, Wanted,
};
use crate::core::{StartFailure, BACKEND};
use crate::shared::infrastructure::link_opener::open_link;

/// Where every version can be downloaded.
const DOWNLOAD_PAGE: &str = "https://www.folioneer.com/";

/// Where a release's own files are, in the address of the latest one's.
const LATEST: &str = "/releases/latest/download/";

/// How long an update waits for the installer of the version in use (UPD-044).
const IN_USE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(300);

/// The installations of this launch, one at a time.
#[derive(Default)]
pub struct VersionInstalls {
    /// UPD-045 — how the automatic return ended: it is tried once a launch.
    returned: tokio::sync::Mutex<Option<VersionInstallError>>,
}

/// UPD-046 — whether this build can be replaced by another version: not one installed from a
/// package of the system, nor one that was never bundled.
pub fn replaces_itself() -> bool {
    use tauri::utils::{config::BundleType, platform::bundle_type};
    matches!(bundle_type(), Some(BundleType::AppImage | BundleType::Nsis))
}

/// UPD-042, UPD-045 — installs the version that last opened the portfolio `failure` is about,
/// then restarts: only a refusal is answered. An `automatic` one tried again in the same launch
/// answers as the first did.
pub async fn install_last_version<R: Runtime>(
    app_handle: &AppHandle<R>,
    installs: &VersionInstalls,
    failure: Option<StartFailure>,
    automatic: bool,
) -> VersionInstallError {
    let mut returned = installs.returned.lock().await;
    if let Some(refused) = returned.as_ref().filter(|_| automatic) {
        return refused.clone();
    }
    let refused = match install(app_handle, failure, replaces_itself()).await {
        Ok(()) => app_handle.restart(),
        Err(refused) => refused,
    };
    if automatic {
        *returned = Some(refused.clone());
    }
    refused
}

pub(super) async fn install<R: Runtime>(
    app_handle: &AppHandle<R>,
    failure: Option<StartFailure>,
    replaces_itself: bool,
) -> Result<(), VersionInstallError> {
    if !replaces_itself {
        return Err(VersionInstallError::CannotReplaceItself);
    }
    let version = match failure {
        Some(StartFailure::PutBack { version, .. } | StartFailure::TooRecent { version, .. }) => {
            version
        }
        Some(StartFailure::NotOpened { .. }) | None => None,
    };
    let version = version
        .and_then(|version| version.parse::<Version>().ok())
        .ok_or(VersionInstallError::VersionUnknown)?;
    tracing::info!(target: BACKEND, %version, "Installing the version that last opened the portfolio (UPD-042, UPD-045)");
    let Downloaded { update, bytes } = match kept(app_handle, &version).await {
        Some(kept) => kept,
        None => {
            let downloaded = Arc::new(AtomicU64::new(0));
            let ah = app_handle.clone();
            published(app_handle, &version, move |chunk, total| {
                let _ = ah.emit(
                    "version:progress",
                    progress_after(&downloaded, chunk as u64, total),
                );
            })
            .await?
        }
    };
    update.install(bytes).map_err(|e| {
        tracing::error!(target: BACKEND, error = %e, "Installation failed (UPD-046)");
        VersionInstallError::InstallationFailed
    })
}

/// UPD-049 — the installer of `version` kept on this computer, when it is intact.
pub(super) async fn kept<R: Runtime>(
    app_handle: &AppHandle<R>,
    version: &Version,
) -> Option<Downloaded> {
    let installer = app_handle
        .try_state::<KeptInstallers>()?
        .inner()
        .read(version)
        .await?;
    let update = channel_updater(
        app_handle,
        &managed_channel(app_handle),
        Wanted::Exactly(version.clone()),
    )
    .and_then(|updater| updater.restore_update(installer.release));
    match update {
        Ok(Some(update)) if update.verify(&installer.bytes).is_ok() => Some(Downloaded {
            update,
            bytes: installer.bytes,
        }),
        _ => {
            tracing::warn!(target: BACKEND, %version, "The installer kept is not intact (UPD-049)");
            None
        }
    }
}

/// UPD-049 — `version` as it was published, downloaded and verified (UPD-009).
pub(super) async fn published<R: Runtime>(
    app_handle: &AppHandle<R>,
    version: &Version,
    on_chunk: impl FnMut(usize, Option<u64>),
) -> Result<Downloaded, VersionInstallError> {
    let update = release_of(app_handle, version).await?;
    let bytes = update.download(on_chunk, || {}).await.map_err(|e| {
        tracing::error!(target: BACKEND, error = %e, "Download of a given version failed (UPD-046)");
        VersionInstallError::DownloadFailed
    })?;
    Ok(Downloaded { update, bytes })
}

async fn release_of<R: Runtime>(
    app_handle: &AppHandle<R>,
    version: &Version,
) -> Result<Update, VersionInstallError> {
    let mut channel = managed_channel(app_handle);
    channel.endpoints = channel
        .endpoints
        .iter()
        .filter_map(|latest| published_at(latest, version))
        .collect();
    if channel.endpoints.is_empty() {
        tracing::error!(target: BACKEND, "The update channel publishes no given version (UPD-046)");
        return Err(VersionInstallError::NotPublished);
    }
    let updater = channel_updater(app_handle, &channel, Wanted::Exactly(version.clone()));
    let updater = updater.map_err(|e| {
        tracing::error!(target: BACKEND, error = %e, "Updater not ready for a given version");
        VersionInstallError::DownloadFailed
    })?;
    match updater.check().await {
        Ok(Some(update)) => Ok(update),
        Ok(None) => Err(VersionInstallError::NotPublished),
        // The plugin says the same of a release withdrawn and of a server in trouble.
        Err(Error::ReleaseNotFound) if withdrawn(&channel).await => {
            Err(VersionInstallError::NotPublished)
        }
        Err(e) => {
            tracing::error!(target: BACKEND, error = %e, "A given version could not be asked for (UPD-046)");
            Err(VersionInstallError::DownloadFailed)
        }
    }
}

/// Where `version` was published, from the address of the latest one.
fn published_at(latest: &Url, version: &Version) -> Option<Url> {
    latest
        .as_str()
        .contains(LATEST)
        .then(|| {
            latest
                .as_str()
                .replace(LATEST, &format!("/releases/download/v{version}/"))
        })
        .and_then(|address| address.parse().ok())
}

/// Whether every address of `channel` answers that there is nothing there.
async fn withdrawn(channel: &UpdateChannel) -> bool {
    for address in &channel.endpoints {
        if status_at(address, channel).await != Some(reqwest::StatusCode::NOT_FOUND) {
            return false;
        }
    }
    true
}

/// UPD-044 — keeps the installer of the running version beside `next`, the one just downloaded,
/// and deletes the older ones. What cannot be kept is logged: the update goes on.
pub(super) async fn keep_installers<R: Runtime>(app_handle: &AppHandle<R>, next: &Downloaded) {
    let Some(installers) = app_handle.try_state::<KeptInstallers>() else {
        return;
    };
    let running = app_handle.package_info().version.clone();
    if !installers.holds(&running).await {
        let in_use = published(app_handle, &running, |_, _| {});
        match tokio::time::timeout(IN_USE_TIMEOUT, in_use)
            .await
            .unwrap_or(Err(VersionInstallError::DownloadFailed))
        {
            Ok(Downloaded { update, bytes }) => {
                if let Err(e) = installers.keep(&update, &bytes).await {
                    tracing::warn!(target: BACKEND, err = %format!("{e:#}"), "Installer in use not kept (UPD-044)");
                }
            }
            Err(e) => {
                tracing::warn!(target: BACKEND, error = %e, "Installer in use not kept (UPD-044)");
            }
        }
    }
    // Once installed, `next` is the version in use.
    if let Err(e) = installers.keep(&next.update, &next.bytes).await {
        tracing::warn!(target: BACKEND, err = %format!("{e:#}"), "Installer downloaded not kept (UPD-044)");
    }
    let next = next.update.version.parse::<Version>().ok();
    let versions: Vec<&Version> = [Some(&running), next.as_ref()]
        .into_iter()
        .flatten()
        .collect();
    installers.keep_only(&versions).await;
}

fn download_page(in_french: bool) -> String {
    format!("{DOWNLOAD_PAGE}{}", if in_french { "" } else { "en/" })
}

/// UPD-046 — opens the download page in the browser.
pub async fn open_download_page(in_french: bool) -> Result<(), UpdateError> {
    let opened = tokio::task::spawn_blocking(move || open_link(&download_page(in_french))).await;
    match opened.map_err(std::io::Error::other).flatten() {
        Ok(()) => Ok(()),
        Err(error) => {
            tracing::error!(target: BACKEND, %error, "Download page not opened (UPD-046)");
            Err(UpdateError::OperationFailed)
        }
    }
}

#[cfg(test)]
#[path = "version_install_tests.rs"]
mod tests;
