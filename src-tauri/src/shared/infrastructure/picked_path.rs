//! What the user picked in the system's picker, kept on this side of the window: a command given
//! a path takes the last one picked and no other (EXP-010, BAK-012, BAK-020).

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use tauri::{Runtime, WebviewWindow};
use tauri_plugin_dialog::{DialogExt, FileDialogBuilder, FilePath};

use crate::core::logger::BACKEND;

/// The extension of a backup file (BAK-012).
const BACKUP_EXTENSION: &str = "folioneer";

/// The last path picked for one use.
#[derive(Default)]
pub struct PickedPath(Mutex<Option<PathBuf>>);

impl PickedPath {
    /// Keeps `path` as the last one picked, and returns it as the window gives it back.
    pub(crate) fn keep(&self, path: PathBuf) -> String {
        let shown = path.to_string_lossy().into_owned();
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(path);
        shown
    }

    /// `path` once it is known to be the last one picked; none otherwise.
    pub fn picked(&self, path: &str) -> Option<PathBuf> {
        let last = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let picked = last.as_deref().filter(|last| *last == Path::new(path));
        if picked.is_none() {
            tracing::warn!(target: BACKEND, "a path the user did not pick is refused");
        }
        picked.map(Path::to_path_buf)
    }
}

/// What the window's pickers gave last.
#[derive(Default)]
pub struct PickedPaths {
    /// The folder an export or a backup is written into (EXP-010, BAK-012).
    pub folder: PickedPath,
    /// The backup file to restore (BAK-020).
    pub backup: PickedPath,
}

impl PickedPaths {
    /// Opens the system's picker over `window` for a folder; none when the user closes it.
    pub async fn pick_folder<R: Runtime>(&self, window: &WebviewWindow<R>) -> Option<String> {
        let path = chosen(window, |dialog, answer| dialog.pick_folder(answer)).await?;
        Some(self.folder.keep(path))
    }

    /// Opens the system's picker over `window` for a backup file, its kind named `kind`; none
    /// when the user closes it.
    pub async fn pick_backup<R: Runtime>(
        &self,
        window: &WebviewWindow<R>,
        kind: &str,
    ) -> Option<String> {
        let path = chosen(window, |dialog, answer| {
            dialog
                .add_filter(kind, &[BACKUP_EXTENSION])
                .pick_file(answer);
        })
        .await?;
        Some(self.backup.keep(path))
    }
}

/// What takes the picker's answer.
type Answer = Box<dyn FnOnce(Option<FilePath>) + Send>;

/// The path the picker `open` shows over `window` gives.
async fn chosen<R: Runtime>(
    window: &WebviewWindow<R>,
    open: impl FnOnce(FileDialogBuilder<R>, Answer),
) -> Option<PathBuf> {
    let dialog = window.dialog().file().set_parent(window);
    answered(|answer| open(dialog, answer)).await
}

/// What the picker `open` shows answers, once it does: none when it was closed, or gave
/// something with no path on this computer.
async fn answered(open: impl FnOnce(Answer)) -> Option<PathBuf> {
    let (sender, receiver) = tokio::sync::oneshot::channel();
    open(Box::new(move |path| {
        let _ = sender.send(path);
    }));
    receiver
        .await
        .ok()
        .flatten()?
        .into_path()
        .inspect_err(|e| tracing::warn!(target: BACKEND, err = %e, "what was picked has no path"))
        .ok()
}

#[cfg(test)]
#[path = "picked_path_tests.rs"]
mod tests;
