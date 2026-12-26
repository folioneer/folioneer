//! A start whose portfolio could not be opened (UPD-018): the window stays, to say why.

use std::path::PathBuf;
use std::sync::Arc;

use tauri::{AppHandle, Emitter, Manager};

use crate::core::{StartFailure, BACKEND};
use crate::use_cases::files::backup::RestoreAtStartUseCase;
use crate::use_cases::support::update_checker::StartupFailure;

/// Tells the window that `error` stopped the portfolio of `data_dir` from opening.
pub(crate) fn tell(
    app_handle: &AppHandle,
    error: &anyhow::Error,
    data_dir: PathBuf,
    kept: &StartupFailure,
) {
    tracing::error!(target: BACKEND, %error, "Database initialization failed (UPD-018)");
    let failure = StartFailure::from_error(error);
    // BAK-029 — managed for a portfolio too recent alone: no other is replaced from outside,
    // least of all an open one.
    if let StartFailure::TooRecent { version, .. } = &failure {
        app_handle.manage(Arc::new(RestoreAtStartUseCase::new(
            data_dir,
            env!("CARGO_PKG_VERSION"),
            version.clone(),
        )));
    }
    kept.record(failure.clone());
    let _ = app_handle.emit("db:migration_error", failure);
}
