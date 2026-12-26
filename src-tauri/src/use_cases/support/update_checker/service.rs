//! Update checker service — detects, downloads, and installs application updates.

use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use tauri::{AppHandle, Emitter, Manager, Runtime, Url};
use tauri_plugin_updater::{Update, Updater, UpdaterExt};

use super::error::UpdateError;
use super::version_install::{keep_installers, replaces_itself};
use crate::core::{WayBack, BACKEND};

/// Information about an available application update.
#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct UpdateInfo {
    /// Semantic version string of the available update (e.g. "1.2.3").
    pub version: String,
}

/// The channel a build's updates come from (ADR-020), managed on the app handle by the
/// composition root. No endpoint means the endpoint of `tauri.conf.json` (UPD-028A); the
/// headers travel with the check and with the download.
///
/// Credentials go in the `Authorization` header and nowhere else: it is the header the
/// HTTP client drops when a redirect leaves the host (release downloads do redirect),
/// whereas any other header follows the redirect, and an endpoint URL is logged when a
/// check fails. The type has no `Debug` so a channel cannot be logged by accident.
#[derive(Clone, Default)]
pub struct UpdateChannel {
    /// Endpoints that replace the configured one, tried in order.
    pub endpoints: Vec<Url>,
    /// Request headers as (name, value) — never logged.
    pub headers: Vec<(String, String)>,
}

/// A downloaded installer and the update it was downloaded as, whose signature its bytes are
/// judged on at installation (UPD-013B). No `Debug`: the update carries the channel's headers.
pub struct Downloaded {
    pub(super) update: Update,
    pub(super) bytes: Vec<u8>,
}

/// Shared state for the update lifecycle, managed across Tauri commands.
///
/// Tracks whether a download is in progress (UPD-010) and keeps what was downloaded
/// between the download command and the install command.
#[derive(Default)]
pub struct UpdateState {
    /// True while a download is in progress — prevents concurrent downloads (UPD-010).
    pub is_downloading: AtomicBool,
    /// What the last successful download left, until an installation takes it (UPD-013A).
    downloaded: Mutex<Option<Downloaded>>,
}

impl UpdateState {
    /// Creates a new, empty update state.
    pub fn new() -> Self {
        Self::default()
    }

    /// Keeps a download for a later installation.
    fn keep(&self, downloaded: Downloaded) {
        // A poisoned lock still holds a usable value: losing the download would hide it.
        *self.downloaded.lock().unwrap_or_else(|e| e.into_inner()) = Some(downloaded);
    }

    /// Takes the download, which is then no longer kept.
    fn take(&self) -> Option<Downloaded> {
        self.downloaded
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
    }
}

/// UPD-018A — the failure that stopped the portfolio from opening at startup, kept
/// for the window: the setup fails before the window listens, so the event alone is lost.
#[derive(Debug, Default)]
pub struct StartupFailure {
    failure: std::sync::Mutex<Option<crate::core::StartFailure>>,
}

impl StartupFailure {
    /// Keeps `failure` for the window to read.
    pub fn record(&self, failure: crate::core::StartFailure) {
        // A poisoned lock still holds a usable value: losing the failure would hide it.
        *self.failure.lock().unwrap_or_else(|e| e.into_inner()) = Some(failure);
    }

    /// The failure kept, if the portfolio could not be opened.
    pub fn read(&self) -> Option<crate::core::StartFailure> {
        self.failure
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }
}

/// UPD-008 — the share of the download done once `chunk` more bytes have arrived, as a
/// percentage from 0 to 100; 0 while the total size is not known.
pub(super) fn progress_after(
    downloaded: &std::sync::atomic::AtomicU64,
    chunk: u64,
    total: Option<u64>,
) -> u64 {
    let current = downloaded.fetch_add(chunk, Ordering::Relaxed) + chunk;
    total
        .and_then(|total| (current * 100).checked_div(total))
        .map(|percent| percent.min(100))
        .unwrap_or(0)
}

/// The channel the composition root manages, with the configured endpoints when it lists
/// none (UPD-028A) or when none is managed.
pub(super) fn managed_channel<R: Runtime>(app_handle: &AppHandle<R>) -> UpdateChannel {
    let mut channel = app_handle
        .try_state::<UpdateChannel>()
        .map(|channel| channel.inner().clone())
        .unwrap_or_default();
    if channel.endpoints.is_empty() {
        channel.endpoints = configured_endpoints(app_handle);
    }
    channel
}

/// The endpoints of `tauri.conf.json`, the public build's.
fn configured_endpoints<R: Runtime>(app_handle: &AppHandle<R>) -> Vec<Url> {
    app_handle
        .config()
        .plugins
        .0
        .get("updater")
        .and_then(|updater| updater.get("endpoints")?.as_array())
        .into_iter()
        .flatten()
        .filter_map(|endpoint| endpoint.as_str()?.parse().ok())
        .collect()
}

/// The release an updater finds.
pub(super) enum Wanted {
    /// One newer than the running version, and not left (UPD-043).
    Update,
    /// That version or a newer one.
    AtLeast(String),
    /// That version alone.
    Exactly(semver::Version),
}

/// The updater of a channel, which finds what is `wanted`: its endpoints replace the configured
/// one, its headers join every request the updater sends.
pub(super) fn channel_updater<R: Runtime>(
    app_handle: &AppHandle<R>,
    channel: &UpdateChannel,
    wanted: Wanted,
) -> tauri_plugin_updater::Result<Updater> {
    let way_back = app_handle
        .try_state::<WayBack>()
        .map(|kept| kept.inner().clone());
    let mut builder = app_handle.updater_builder();
    if !channel.endpoints.is_empty() {
        builder = builder.endpoints(channel.endpoints.clone())?;
    }
    for (name, value) in &channel.headers {
        builder = builder.header(name.as_str(), value.as_str())?;
    }
    builder = builder.version_comparator(move |running, offered| match &wanted {
        Wanted::AtLeast(at_least) => at_least
            .parse()
            .is_ok_and(|at_least| offered.version >= at_least),
        Wanted::Exactly(version) => offered.version == *version,
        Wanted::Update => {
            offered.version > running
                && !way_back
                    .as_ref()
                    .is_some_and(|kept| kept.was_left(&offered.version.to_string()))
        }
    });
    builder.build()
}

/// Whether the update server refuses this build's access (UPD-028). The updater plugin
/// hides the response status, so a failed check on a channel that sends headers is
/// followed by requests of our own: the endpoints in their order until one answers, an
/// unreachable one passed over (UPD-028A); 401, 403 and 404 are a refusal — a host hiding what a
/// credential cannot reach answers 404 to a refused token. A channel without headers is
/// never probed — it cannot be refused.
async fn access_refused(channel: &UpdateChannel) -> bool {
    for endpoint in &channel.endpoints {
        if let Some(refused) = answer_at(endpoint, channel).await {
            return refused;
        }
    }
    false
}

/// [`access_refused`] for the installer's address, after a failed download.
async fn access_refused_at(address: &Url, channel: &UpdateChannel) -> bool {
    answer_at(address, channel).await.unwrap_or(false)
}

/// Whether one address refuses the channel's access; `None` when it gives no answer, or
/// when the channel sends no headers (no request is made).
async fn answer_at(address: &Url, channel: &UpdateChannel) -> Option<bool> {
    if channel.headers.is_empty() {
        return None;
    }
    status_at(address, channel).await.map(|status| {
        matches!(
            status,
            reqwest::StatusCode::UNAUTHORIZED
                | reqwest::StatusCode::FORBIDDEN
                | reqwest::StatusCode::NOT_FOUND
        )
    })
}

/// What one address of the channel answers; `None` when it gives no answer. The plugin tells no
/// status, hence a request of our own, to the addresses of the channel alone (ADR-020).
pub(super) async fn status_at(
    address: &Url,
    channel: &UpdateChannel,
) -> Option<reqwest::StatusCode> {
    // The answer of the endpoint itself is the one that counts, and no header of the
    // channel may travel to another host: redirects are not followed.
    let client = match reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(10))
        .build()
    {
        Ok(client) => client,
        Err(error) => {
            tracing::warn!(target: BACKEND, error = %error, "Update channel probe could not start");
            return None;
        }
    };
    let mut request = client.get(address.clone());
    for (name, value) in &channel.headers {
        request = request.header(name, value);
    }
    match request.send().await {
        Ok(response) => Some(response.status()),
        Err(error) => {
            tracing::warn!(target: BACKEND, error = %error.without_url(), "Update channel probe failed");
            None
        }
    }
}

/// `AccessRefused` when the server refuses this build's access, `OperationFailed` otherwise.
fn failure_of(refused: bool) -> UpdateError {
    if refused {
        tracing::warn!(target: BACKEND, "Update server refused this build's access (UPD-028)");
        UpdateError::AccessRefused
    } else {
        UpdateError::OperationFailed
    }
}

/// Checks whether a new application version is available.
///
/// A failed check is returned, never read as "up to date" (UPD-036): `AccessRefused`, also
/// announced on `"update:error"` (UPD-028), or `OperationFailed`, logged for diagnostics
/// (UPD-022) — the startup check's silence is the window's (UPD-021). Emits
/// `"update:available"` on the app handle if an update is found, so that all listeners
/// (banner, manual check) react consistently.
pub async fn check<R: Runtime>(
    app_handle: &AppHandle<R>,
) -> Result<Option<UpdateInfo>, UpdateError> {
    let channel = managed_channel(app_handle);
    let updater = match channel_updater(app_handle, &channel, Wanted::Update) {
        Ok(u) => u,
        Err(e) => {
            tracing::warn!(target: BACKEND, error = %e, "Failed to initialize updater (UPD-022)");
            return Err(UpdateError::OperationFailed);
        }
    };

    match updater.check().await {
        Ok(Some(update)) => {
            let version = update.version.clone();
            tracing::info!(target: BACKEND, version = %version, "Update available");
            let info = UpdateInfo { version };
            let _ = app_handle.emit("update:available", &info);
            Ok(Some(info))
        }
        Ok(None) => {
            tracing::info!(target: BACKEND, "Application is up to date");
            Ok(None)
        }
        Err(e) => {
            tracing::warn!(target: BACKEND, error = %e, "Update check failed (UPD-021, UPD-022)");
            let failure = failure_of(access_refused(&channel).await);
            if matches!(failure, UpdateError::AccessRefused) {
                let _ = app_handle.emit("update:error", &UpdateError::AccessRefused);
            }
            Err(failure)
        }
    }
}

/// Downloads the available update in the background, emitting progress events (UPD-008).
///
/// Does nothing if a download is already in progress (UPD-010).
/// Emits `"update:progress"` (percent 0–100) during download,
/// `"update:complete"` on success, or `"update:error"` on failure (UPD-023).
/// Checksum verification is performed by the Tauri updater plugin (UPD-009).
pub async fn download<R: Runtime>(
    app_handle: AppHandle<R>,
    state: Arc<UpdateState>,
) -> Result<(), UpdateError> {
    // UPD-010 — prevent concurrent downloads
    if state
        .is_downloading
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        tracing::warn!(target: BACKEND, "Download already in progress — ignoring (UPD-010)");
        return Ok(());
    }

    let result = do_download(&app_handle, &state).await;
    state.is_downloading.store(false, Ordering::SeqCst);

    if let Err(ref error) = result {
        // The underlying cause is logged inside do_download; emit the typed error
        // (never the raw cause string) so the renderer can localise it (UPD-023).
        let _ = app_handle.emit("update:error", error);
    }

    result
}

async fn do_download<R: Runtime>(
    app_handle: &AppHandle<R>,
    state: &UpdateState,
) -> Result<(), UpdateError> {
    let channel = managed_channel(app_handle);
    let updater = channel_updater(app_handle, &channel, Wanted::Update).map_err(|e| {
        tracing::error!(target: BACKEND, error = %e, "Failed to initialize updater (UPD-023)");
        UpdateError::OperationFailed
    })?;

    let update = match updater.check().await {
        Ok(update) => update,
        Err(e) => {
            tracing::error!(target: BACKEND, error = %e, "Failed to check for update during download (UPD-023)");
            return Err(failure_of(access_refused(&channel).await));
        }
    }
        .ok_or_else(|| {
            tracing::error!(target: BACKEND, "No update available to download (UPD-023)");
            UpdateError::OperationFailed
        })?;

    let downloaded = Arc::new(std::sync::atomic::AtomicU64::new(0));
    let ah = app_handle.clone();

    // UPD-008 — emit progress events; checksum is verified by the plugin (UPD-009)
    let installer_address = update.download_url.clone();
    let bytes = match update
        .download(
            move |chunk, total| {
                let _ = ah.emit(
                    "update:progress",
                    progress_after(&downloaded, chunk as u64, total),
                );
            },
            || {},
        )
        .await
    {
        Ok(bytes) => bytes,
        Err(e) => {
            tracing::error!(target: BACKEND, error = %e, "Download or checksum verification failed (UPD-009, UPD-023)");
            return Err(failure_of(
                access_refused_at(&installer_address, &channel).await,
            ));
        }
    };

    // Kept BEFORE emitting complete — prevents install racing (UPD-011)
    let downloaded = Downloaded { update, bytes };
    if replaces_itself() {
        keep_installers(app_handle, &downloaded).await;
    }
    state.keep(downloaded);
    let _ = app_handle.emit("update:complete", ());
    tracing::info!(target: BACKEND, "Update downloaded and checksum verified (UPD-009)");
    Ok(())
}

/// Installs the previously downloaded update and restarts the application (UPD-013).
///
/// Requires that `download` has been called successfully beforehand. Whatever comes next,
/// the attempt uses the download up: trying again downloads anew (UPD-013A, UPD-024).
pub async fn install<R: Runtime>(
    app_handle: AppHandle<R>,
    state: Arc<UpdateState>,
) -> Result<(), UpdateError> {
    let Downloaded { update, bytes } = confirmed(&app_handle, &state).await?;

    update.install(bytes).map_err(|e| {
        tracing::error!(target: BACKEND, error = %e, "Installation failed");
        UpdateError::OperationFailed
    })?;
    tracing::info!(target: BACKEND, version = %update.version, "Update installed — restarting application (UPD-013)");
    app_handle.restart();
}

/// The download to install, once the update server was asked again (UPD-013C): the one that
/// was downloaded, also when a newer version is offered by now (UPD-013B). Rejected when
/// nothing was downloaded, or when the server offers neither that version nor a newer one.
async fn confirmed<R: Runtime>(
    app_handle: &AppHandle<R>,
    state: &UpdateState,
) -> Result<Downloaded, UpdateError> {
    let downloaded = state.take().ok_or(UpdateError::NoDownloadedUpdate)?;

    let channel = managed_channel(app_handle);
    let at_least = Wanted::AtLeast(downloaded.update.version.clone());
    let updater = channel_updater(app_handle, &channel, at_least).map_err(|e| {
        tracing::error!(target: BACKEND, error = %e, "Failed to initialize updater for install");
        UpdateError::OperationFailed
    })?;

    // UPD-028 — a refused access at the re-check is a refusal, as for a check or a download.
    match updater.check().await {
        Ok(Some(_)) => Ok(downloaded),
        Ok(None) => {
            tracing::error!(target: BACKEND, version = %downloaded.update.version, "Downloaded version no longer offered (UPD-013A)");
            Err(UpdateError::OperationFailed)
        }
        Err(e) => {
            tracing::error!(target: BACKEND, error = %e, "Failed to ask for the update again before installing");
            Err(failure_of(access_refused(&channel).await))
        }
    }
}

#[cfg(test)]
#[path = "service_tests.rs"]
mod tests;
