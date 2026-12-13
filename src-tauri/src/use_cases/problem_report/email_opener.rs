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

#[cfg(not(target_os = "linux"))]
fn open_link(link: &str) -> std::io::Result<()> {
    open::that(link)
}

/// Asks each opener of the desktop in turn, until one says that it opened the link: the
/// first one present is not enough, it may know no program for it.
#[cfg(target_os = "linux")]
fn open_link(link: &str) -> std::io::Result<()> {
    let inside_an_app_image = std::env::var_os("APPIMAGE").is_some();
    open::commands(link)
        .into_iter()
        .any(|mut opener| {
            if inside_an_app_image {
                // What the image sets for its own libraries would break another program.
                for variable in APP_IMAGE_VARIABLES {
                    opener.env_remove(variable);
                }
            }
            opened(opener, ANSWER_DELAY)
        })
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
mod tests {
    use super::*;
    use std::process::Command;

    // REP-034 — an opener that fails, or is not there, opened nothing; one still running did.
    #[test]
    fn rep_034_only_an_opener_that_did_not_fail_opened_the_link() {
        assert!(opened(Command::new("true"), ANSWER_DELAY));
        assert!(!opened(Command::new("false"), ANSWER_DELAY));
        assert!(!opened(
            Command::new("folioneer-no-such-opener"),
            ANSWER_DELAY
        ));
        let mut email_program = Command::new("sleep");
        email_program.arg("2");
        assert!(opened(email_program, std::time::Duration::from_millis(100)));
    }
}
