//! Update checker service — detects, downloads, and installs application updates.

use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use tauri::{AppHandle, Emitter, Manager, Runtime, Url};
use tauri_plugin_updater::{Updater, UpdaterExt};

use super::error::UpdateError;
use crate::core::BACKEND;

/// Information about an available application update.
#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct UpdateInfo {
    /// Semantic version string of the available update (e.g. "1.2.3").
    pub version: String,
}

/// The channel a build's updates come from (ADR-020), managed on the app handle by the
/// composition root. No endpoint means the endpoint of `tauri.conf.json`; the headers
/// travel with the check and with the download.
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

/// Shared state for the update lifecycle, managed across Tauri commands.
///
/// Tracks whether a download is in progress (R10) and stores downloaded bytes
/// between the download command and the install command.
#[derive(Debug, Default)]
pub struct UpdateState {
    /// True while a download is in progress — prevents concurrent downloads (R10).
    pub is_downloading: AtomicBool,
    /// Downloaded installer bytes stored after a successful download (R9).
    downloaded_bytes: Mutex<Option<Vec<u8>>>,
}

impl UpdateState {
    /// Creates a new, empty update state.
    pub fn new() -> Self {
        Self::default()
    }

    /// Stores downloaded bytes for later installation.
    pub fn set_bytes(&self, bytes: Vec<u8>) {
        if let Ok(mut guard) = self.downloaded_bytes.lock() {
            *guard = Some(bytes);
        }
    }

    /// Takes the downloaded bytes, clearing the stored value.
    pub fn take_bytes(&self) -> Option<Vec<u8>> {
        self.downloaded_bytes.lock().ok()?.take()
    }
}

/// UPD-018A / UPD-035 — the failure that stopped the portfolio from opening at startup, kept
/// for the window: the setup fails before the window listens, so the event alone is lost.
#[derive(Debug, Default)]
pub struct StartupFailure {
    failure: std::sync::Mutex<Option<crate::core::MigrationFailure>>,
}

impl StartupFailure {
    /// Keeps `failure` for the window to read.
    pub fn record(&self, failure: crate::core::MigrationFailure) {
        // A poisoned lock still holds a usable value: losing the failure would hide it.
        *self.failure.lock().unwrap_or_else(|e| e.into_inner()) = Some(failure);
    }

    /// The failure kept, if the portfolio could not be opened.
    pub fn read(&self) -> Option<crate::core::MigrationFailure> {
        self.failure
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }
}

/// R8 — the share of the download done once `chunk` more bytes have arrived, as a
/// percentage from 0 to 100; 0 while the total size is not known.
fn progress_after(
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

/// The channel the composition root manages, or the configured one when none is.
fn managed_channel<R: Runtime>(app_handle: &AppHandle<R>) -> UpdateChannel {
    app_handle
        .try_state::<UpdateChannel>()
        .map(|channel| channel.inner().clone())
        .unwrap_or_default()
}

/// The updater of a channel: its endpoints replace the configured one, its headers
/// join every request the updater sends.
fn channel_updater<R: Runtime>(
    app_handle: &AppHandle<R>,
    channel: &UpdateChannel,
) -> tauri_plugin_updater::Result<Updater> {
    let mut builder = app_handle.updater_builder();
    if !channel.endpoints.is_empty() {
        builder = builder.endpoints(channel.endpoints.clone())?;
    }
    for (name, value) in &channel.headers {
        builder = builder.header(name.as_str(), value.as_str())?;
    }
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
    // The answer of the endpoint itself is the one that counts, and no header of the
    // channel may travel to another host: redirects are not followed.
    let client = match reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(10))
        .build()
    {
        Ok(client) => client,
        Err(error) => {
            tracing::warn!(target: BACKEND, error = %error, "Update access probe could not start");
            return None;
        }
    };
    let mut request = client.get(address.clone());
    for (name, value) in &channel.headers {
        request = request.header(name, value);
    }
    match request.send().await {
        Ok(response) => Some(matches!(
            response.status(),
            reqwest::StatusCode::UNAUTHORIZED
                | reqwest::StatusCode::FORBIDDEN
                | reqwest::StatusCode::NOT_FOUND
        )),
        Err(error) => {
            tracing::warn!(target: BACKEND, error = %error.without_url(), "Update access probe failed");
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
    let updater = match channel_updater(app_handle, &channel) {
        Ok(u) => u,
        Err(e) => {
            tracing::warn!(target: BACKEND, error = %e, "Failed to initialize updater (R22)");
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
            tracing::warn!(target: BACKEND, error = %e, "Update check failed (R21, R22)");
            let failure = failure_of(access_refused(&channel).await);
            if matches!(failure, UpdateError::AccessRefused) {
                let _ = app_handle.emit("update:error", &UpdateError::AccessRefused);
            }
            Err(failure)
        }
    }
}

/// Downloads the available update in the background, emitting progress events (R8).
///
/// Does nothing if a download is already in progress (R10).
/// Emits `"update:progress"` (percent 0–100) during download,
/// `"update:complete"` on success, or `"update:error"` on failure (R23).
/// Checksum verification is performed by the Tauri updater plugin (R9).
pub async fn download<R: Runtime>(
    app_handle: AppHandle<R>,
    state: Arc<UpdateState>,
) -> Result<(), UpdateError> {
    // R10 — prevent concurrent downloads
    if state
        .is_downloading
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        tracing::warn!(target: BACKEND, "Download already in progress — ignoring (R10)");
        return Ok(());
    }

    let result = do_download(&app_handle, &state).await;
    state.is_downloading.store(false, Ordering::SeqCst);

    if let Err(ref error) = result {
        // The underlying cause is logged inside do_download; emit the typed error
        // (never the raw cause string) so the renderer can localise it (R23).
        let _ = app_handle.emit("update:error", error);
    }

    result
}

async fn do_download<R: Runtime>(
    app_handle: &AppHandle<R>,
    state: &UpdateState,
) -> Result<(), UpdateError> {
    let channel = managed_channel(app_handle);
    let updater = channel_updater(app_handle, &channel).map_err(|e| {
        tracing::error!(target: BACKEND, error = %e, "Failed to initialize updater (R23)");
        UpdateError::OperationFailed
    })?;

    let update = match updater.check().await {
        Ok(update) => update,
        Err(e) => {
            tracing::error!(target: BACKEND, error = %e, "Failed to check for update during download (R23)");
            return Err(failure_of(access_refused(&channel).await));
        }
    }
        .ok_or_else(|| {
            tracing::error!(target: BACKEND, "No update available to download (R23)");
            UpdateError::OperationFailed
        })?;

    let downloaded = Arc::new(std::sync::atomic::AtomicU64::new(0));
    let ah = app_handle.clone();

    // R8 — emit progress events; checksum is verified by the plugin (R9)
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
            tracing::error!(target: BACKEND, error = %e, "Download or checksum verification failed (R9, R23)");
            return Err(failure_of(
                access_refused_at(&installer_address, &channel).await,
            ));
        }
    };

    // Store bytes BEFORE emitting complete — prevents install racing (R11)
    state.set_bytes(bytes);
    let _ = app_handle.emit("update:complete", ());
    tracing::info!(target: BACKEND, "Update downloaded and checksum verified (R9)");
    Ok(())
}

/// Installs the previously downloaded update and restarts the application (R13).
///
/// Re-checks for the update to obtain a fresh handle for the install call.
/// Requires that `download` has been called successfully beforehand.
pub async fn install<R: Runtime>(
    app_handle: AppHandle<R>,
    state: Arc<UpdateState>,
) -> Result<(), UpdateError> {
    // UPD-013A — the attempt uses the download up; trying again downloads anew (UPD-024).
    let bytes = state.take_bytes().ok_or(UpdateError::NoDownloadedUpdate)?;

    let channel = managed_channel(&app_handle);
    let updater = channel_updater(&app_handle, &channel).map_err(|e| {
        tracing::error!(target: BACKEND, error = %e, "Failed to initialize updater for install");
        UpdateError::OperationFailed
    })?;

    // UPD-013C / UPD-028 — a refused access at the re-check is a refusal, as for a check or a download.
    let found = match updater.check().await {
        Ok(found) => found,
        Err(e) => {
            tracing::error!(target: BACKEND, error = %e, "Failed to get update for installation");
            return Err(failure_of(access_refused(&channel).await));
        }
    };
    let update = found.ok_or_else(|| {
        tracing::error!(target: BACKEND, "No update found for installation");
        UpdateError::OperationFailed
    })?;

    update.install(bytes).map_err(|e| {
        tracing::error!(target: BACKEND, error = %e, "Installation failed");
        UpdateError::OperationFailed
    })?;
    tracing::info!(target: BACKEND, "Update installed — restarting application (R13)");
    app_handle.restart();
}

#[cfg(test)]
#[path = "service_tests.rs"]
mod tests;
