//! Where the running program is, for whoever must start it again: the daily schedule
//! (SPF-017) and an AI agent client (#865).

use anyhow::Context;
use std::ffi::OsString;
use std::path::PathBuf;

/// The file that starts this program: the running executable, or the AppImage file of an
/// AppImage run.
pub(crate) fn program_path() -> anyhow::Result<PathBuf> {
    Ok(starting_file(
        std::env::var_os("APPIMAGE"),
        std::env::var_os("APPDIR"),
        std::env::current_exe().context("failed to resolve the current executable path")?,
    ))
}

/// An AppImage runs from a temporary mount that disappears when it exits, so its own file —
/// which the AppImage runtime names in `APPIMAGE` — is the one to start, not the executable
/// inside the mount. `APPIMAGE` is trusted only when the running executable really sits
/// inside the mount the runtime names in `APPDIR`: otherwise anyone able to set the variable
/// could choose what the daily schedule or an AI agent client starts.
fn starting_file(
    appimage: Option<OsString>,
    appdir: Option<OsString>,
    current_exe: PathBuf,
) -> PathBuf {
    let running_from_the_mount = appdir
        .filter(|mount| !mount.is_empty())
        .is_some_and(|mount| current_exe.starts_with(mount));
    appimage
        .filter(|path| running_from_the_mount && !path.is_empty())
        .map(PathBuf::from)
        .unwrap_or(current_exe)
}

#[cfg(test)]
#[path = "program_path_tests.rs"]
mod tests;
