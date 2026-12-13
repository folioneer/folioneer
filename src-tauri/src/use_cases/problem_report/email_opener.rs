//! Opens an email ready to be sent, in the browser or the email program (REP-034, REP-036).

use async_trait::async_trait;

use super::orchestrator::EmailOpener;

/// What the operating system opens for a link: the browser, or the email program for a
/// `mailto:` one.
pub struct SystemEmailOpener;

#[async_trait]
impl EmailOpener for SystemEmailOpener {
    async fn open(&self, link: &str) -> std::io::Result<()> {
        let link = link.to_string();
        tokio::task::spawn_blocking(move || open_link(&link))
            .await
            .map_err(std::io::Error::other)?
    }
}

/// On Windows, the shell itself opens the link and answers whether it could.
#[cfg(not(target_os = "linux"))]
fn open_link(link: &str) -> std::io::Result<()> {
    open::that_detached(link)
}

#[cfg(target_os = "linux")]
fn open_link(link: &str) -> std::io::Result<()> {
    let mut openers = open::commands(link);
    if std::env::var_os("APPIMAGE").is_some() {
        // What the image sets for its own libraries would break another program.
        for opener in &mut openers {
            for variable in APP_IMAGE_VARIABLES {
                opener.env_remove(variable);
            }
        }
    }
    open_with(openers)
}

/// Asks each opener of the desktop in turn, until one says that it opened the link: the
/// first one present is not enough, it may know no program for it.
#[cfg(target_os = "linux")]
fn open_with(openers: Vec<std::process::Command>) -> std::io::Result<()> {
    openers
        .into_iter()
        .any(|opener| opened(opener, ANSWER_DELAY))
        .then_some(())
        .ok_or_else(|| std::io::ErrorKind::NotFound.into())
}

/// How long an opener may take to say that it failed: past it, the program is running.
#[cfg(target_os = "linux")]
const ANSWER_DELAY: std::time::Duration = std::time::Duration::from_secs(4);

#[cfg(target_os = "linux")]
const APP_IMAGE_VARIABLES: [&str; 8] = [
    "LD_LIBRARY_PATH",
    "LD_PRELOAD",
    "GTK_PATH",
    "GTK_EXE_PREFIX",
    "GTK_DATA_PREFIX",
    "GIO_EXTRA_MODULES",
    "GDK_PIXBUF_MODULE_FILE",
    "GSETTINGS_SCHEMA_DIR",
];

#[cfg(target_os = "linux")]
fn opened(mut opener: std::process::Command, answer_delay: std::time::Duration) -> bool {
    use std::process::Stdio;
    let Ok(mut running) = opener
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    let asked = std::time::Instant::now();
    while asked.elapsed() < answer_delay {
        match running.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(50)),
            Err(_) => return false,
        }
    }
    // Waited for elsewhere, so that it leaves no process behind once closed.
    std::thread::spawn(move || running.wait());
    true
}

#[cfg(all(test, target_os = "linux"))]
#[path = "email_opener_tests.rs"]
mod tests;
