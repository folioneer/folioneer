//! Which installer takes the place of the running version: the one kept, else the one published.

use super::*;
use std::collections::HashMap;
use std::path::Path;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

/// An installer, its signatures as those of 0.30.0 and of 0.31.0, and the public key they verify
/// against: made for these tests, they sign nothing else.
const INSTALLER: &[u8] = b"the installer of 0.30.0";
const SIGNATURE: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVSZ1JaTTJnOURZZ2U5UFdmSHlGMlAyeTVSTStZMU13ZFVidmwxUndxK01uT3hranVaczI1RVp4YjBUL242NnlMQzFMaDRsdWo3U1hvZWpIY1FCYmlOWm5BMUx4Q1lTMGdZPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk3MjQ1Njk3CWZpbGU6aW5zdGFsbGVyCXZlcnNpb246MC4zMC4wCnduVzBCNDB1NzVuOEtXSVJ1ZktrUDJheTFudkhyVnFNN2N2bE4yU1hmZkNZNDJ4NE5QeGdySGxML2xTVHNDZkQrVFB5dHphUTJKRENWTmdSQWdIYkRBPT0K";
const SIGNATURE_0_31_0: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVSZ1JaTTJnOURZZ1ZrdytUSjMvNU5seVo1bXhZL01OcVh1ckxjaXpGOUpRaXV5clNuNHhiNlJpdmJCay80UGc2UXZidmp4VWdYVzhjMW91MlFDRGZ4eXUxM0xNTHd3K2dvPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk3MjQ2MDQ5CWZpbGU6aW5zdGFsbGVyCXZlcnNpb246MC4zMS4wCmJjY0tRZ1pzSFd3RFVyaDdWdGJYeE1iWXZiSlpnUENUUmZaNGMrWTZGNDBwUE8yYlppRFY1VEhmRzRpcjVuZFBrK0RhcDF6b0hMUEgrMEJpYi9xY0F3PT0K";
const PUBLIC_KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDgxRDhEMDgzMzY5MzQ1NjAKUldSZ1JaTTJnOURZZ2JjRUlKR2ltSEV3NE5vdnZyZ2RNeTZyZ01Pc1ZCa0dEZEhSZFFrVi9RaTYK";

const UNREACHABLE: &str = "http://127.0.0.1:9";

fn version(text: &str) -> Version {
    text.parse().expect("version")
}

/// A server that publishes `releases`, 0.31.0 signed as such and the others as 0.30.0, and answers 404 to the rest.
async fn publishing(releases: &[&str]) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let address = format!("http://{}", listener.local_addr().expect("address"));
    let mut files = HashMap::from([("/installer".to_string(), INSTALLER.to_vec())]);
    for release in releases {
        let manifest = serde_json::json!({
            "version": release,
            "url": format!("{address}/installer"),
            "signature": if *release == "0.31.0" { SIGNATURE_0_31_0 } else { SIGNATURE },
        });
        files.insert(
            format!("/releases/download/v{release}/latest.json"),
            manifest.to_string().into_bytes(),
        );
    }
    tokio::spawn(async move {
        loop {
            let (mut stream, _) = listener.accept().await.expect("accept");
            let mut buffer = vec![0; 8192];
            let read = stream.read(&mut buffer).await.expect("read");
            let request = String::from_utf8_lossy(&buffer[..read]).into_owned();
            let path = request.split(' ').nth(1).unwrap_or_default();
            let (status, body) = match files.get(path) {
                Some(body) => ("200 OK", body.as_slice()),
                None => ("404 Not Found", [].as_slice()),
            };
            let head = format!(
                "HTTP/1.1 {status}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                body.len()
            );
            stream.write_all(head.as_bytes()).await.expect("head");
            stream.write_all(body).await.expect("body");
        }
    });
    address
}

/// Version 0.31.0 running, its updates from `server`, its installers kept in `folder`.
fn running(server: &str, folder: &Path) -> tauri::App<tauri::test::MockRuntime> {
    let latest: Url = format!("{server}/releases/latest/download/latest.json")
        .parse()
        .expect("url");
    let mut context = tauri::test::mock_context(tauri::test::noop_assets());
    context.package_info_mut().version = version("0.31.0");
    context.config_mut().plugins.0.insert(
        "updater".into(),
        serde_json::json!({
            "pubkey": PUBLIC_KEY,
            "endpoints": [latest],
            "dangerousInsecureTransportProtocol": true
        }),
    );
    let app = tauri::test::mock_builder()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .build(context)
        .expect("mock application");
    app.handle().manage(UpdateChannel::default());
    app.handle().manage(KeptInstallers::in_folder(folder));
    app
}

fn put_back(version: Option<&str>) -> Option<StartFailure> {
    Some(StartFailure::PutBack {
        running: "0.31.0".to_string(),
        version: version.map(str::to_string),
        error: "MigrationFailed".to_string(),
        detail: "migration failed".to_string(),
        backups_dir: "/data/backups".to_string(),
    })
}

/// 0.30.0 downloaded from a server, then kept in `folder`.
async fn keep_0_30_0(folder: &Path) {
    let server = publishing(&["0.30.0"]).await;
    let app = running(&server, folder);
    let Downloaded { update, bytes } = published(app.handle(), &version("0.30.0"), |_, _| {})
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(bytes, INSTALLER);
    KeptInstallers::in_folder(folder)
        .keep(&update, &bytes)
        .await
        .expect("kept");
}

// UPD-S14, UPD-049 — without a network, the installer kept is the one installed.
#[tokio::test]
async fn upd_s14_the_installer_kept_needs_no_network() {
    let folder = tempfile::tempdir().expect("folder");
    keep_0_30_0(folder.path()).await;
    let app = running(UNREACHABLE, folder.path());

    let found = kept(app.handle(), &version("0.30.0")).await.expect("kept");

    assert_eq!(found.update.version, "0.30.0");
    assert_eq!(found.bytes, INSTALLER);
    assert!(kept(app.handle(), &version("0.29.0")).await.is_none());
    // Its bytes are no application: only reached, without a network, by the one kept.
    #[cfg(target_os = "linux")]
    assert_eq!(
        install(app.handle(), put_back(Some("0.30.0")), true).await,
        Err(VersionInstallError::InstallationFailed)
    );
}

// UPD-049 — an installer that is not what was published, or whose release names another version,
// is not taken.
#[tokio::test]
async fn upd_049_an_installer_kept_that_is_not_intact_is_not_taken() {
    let folder = tempfile::tempdir().expect("folder");
    keep_0_30_0(folder.path()).await;
    let app = running(UNREACHABLE, folder.path());
    let installers = folder.path().join("installers");
    let renamed = |name: &str| installers.join(name);

    let release = std::fs::read_to_string(renamed("0.30.0.json")).expect("release");
    std::fs::write(renamed("0.29.0.json"), release.replace("0.30.0", "0.29.0")).expect("written");
    std::fs::copy(renamed("0.30.0.installer"), renamed("0.29.0.installer")).expect("copied");
    assert!(kept(app.handle(), &version("0.29.0")).await.is_none());

    std::fs::write(renamed("0.30.0.installer"), "other bytes").expect("written");
    assert!(kept(app.handle(), &version("0.30.0")).await.is_none());
}

// UPD-S15, UPD-046 — no installer kept and no network: refused, and possible once it is back.
#[tokio::test]
async fn upd_s15_the_return_is_possible_once_the_network_is_back() {
    let folder = tempfile::tempdir().expect("folder");
    let app = running(UNREACHABLE, folder.path());
    assert_eq!(
        install(app.handle(), put_back(Some("0.30.0")), true).await,
        Err(VersionInstallError::DownloadFailed)
    );

    let server = publishing(&["0.30.0"]).await;
    let app = running(&server, folder.path());
    let found = published(app.handle(), &version("0.30.0"), |_, _| {}).await;
    assert_eq!(
        found.ok().map(|found| found.bytes).as_deref(),
        Some(INSTALLER)
    );
}

// UPD-046 — what cannot be tried again: a version withdrawn, or not known, or an application
// that cannot replace itself.
#[tokio::test]
async fn upd_046_what_cannot_be_installed_is_said() {
    let folder = tempfile::tempdir().expect("folder");
    let server = publishing(&["0.30.0"]).await;
    let app = running(&server, folder.path());

    for (failure, replaces_itself, refused) in [
        (
            put_back(Some("0.29.0")),
            true,
            VersionInstallError::NotPublished,
        ),
        (put_back(None), true, VersionInstallError::VersionUnknown),
        (
            put_back(Some("../0.30.0")),
            true,
            VersionInstallError::VersionUnknown,
        ),
        (None, true, VersionInstallError::VersionUnknown),
        (
            put_back(Some("0.30.0")),
            false,
            VersionInstallError::CannotReplaceItself,
        ),
    ] {
        assert_eq!(
            install(app.handle(), failure, replaces_itself).await,
            Err(refused)
        );
    }
}

// UPD-042, UPD-046 — the version a portfolio too recent names is downloaded; here its bytes are
// no application, and the failure is said.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn upd_046_an_installation_that_fails_is_said() {
    let folder = tempfile::tempdir().expect("folder");
    let server = publishing(&["0.30.0"]).await;
    let app = running(&server, folder.path());
    let too_recent = StartFailure::TooRecent {
        running: "0.29.0".to_string(),
        version: Some("0.30.0".to_string()),
    };

    assert_eq!(
        install(app.handle(), Some(too_recent), true).await,
        Err(VersionInstallError::InstallationFailed)
    );
}

// UPD-045 — the automatic return is tried once a launch; the user can try again.
#[tokio::test]
async fn upd_045_the_return_is_tried_once_a_launch() {
    let folder = tempfile::tempdir().expect("folder");
    let app = running(UNREACHABLE, folder.path());
    let installs = VersionInstalls::default();
    *installs.returned.lock().await = Some(VersionInstallError::DownloadFailed);

    let tried = |automatic| install_last_version(app.handle(), &installs, None, automatic);

    assert_eq!(tried(true).await, VersionInstallError::DownloadFailed);
    // Never bundled, the tests' application cannot replace itself.
    assert_eq!(tried(false).await, VersionInstallError::CannotReplaceItself);
    assert_eq!(tried(true).await, VersionInstallError::DownloadFailed);

    // The launch's first one is what is kept, not the user's.
    *installs.returned.lock().await = None;
    tried(false).await;
    assert_eq!(*installs.returned.lock().await, None);
    tried(true).await;
    assert_eq!(
        *installs.returned.lock().await,
        Some(VersionInstallError::CannotReplaceItself)
    );
}

// UPD-046 — the download page, in French or else in English.
#[test]
fn upd_046_the_download_page_has_one_address_per_language() {
    assert_eq!(download_page(true), "https://www.folioneer.com/");
    assert_eq!(download_page(false), "https://www.folioneer.com/en/");
}

// UPD-044 — the installer of the version in use is kept beside the one downloaded, the older
// ones deleted; one that cannot be had stops nothing.
#[tokio::test]
async fn upd_044_the_installer_of_the_version_in_use_is_kept() {
    let folder = tempfile::tempdir().expect("folder");
    let server = publishing(&["0.30.0"]).await;
    let app = running(&server, folder.path());
    let installers = folder.path().join("installers");
    std::fs::create_dir(&installers).expect("folder");
    for old in ["0.28.0.json", "0.28.0.installer"] {
        std::fs::write(installers.join(old), "{}").expect("written");
    }
    let holds = |text: &str| {
        let (installers, version) = (KeptInstallers::in_folder(folder.path()), version(text));
        async move { installers.holds(&version).await }
    };
    assert!(holds("0.28.0").await);

    // 0.31.0, the running version here, is not published.
    let downloaded = published(app.handle(), &version("0.30.0"), |_, _| {}).await;
    let downloaded = downloaded.unwrap_or_else(|e| panic!("{e}"));
    keep_installers(app.handle(), &downloaded).await;
    assert!(holds("0.30.0").await && !holds("0.31.0").await && !holds("0.28.0").await);

    // Published, it is downloaded beside the other.
    let server = publishing(&["0.31.0"]).await;
    let app = running(&server, folder.path());
    keep_installers(app.handle(), &downloaded).await;
    assert!(holds("0.30.0").await && holds("0.31.0").await);
}

// UPD-049 — a version is asked for where the latest one is published.
#[test]
fn upd_049_a_version_has_its_own_address() {
    let at = |latest: &str| {
        published_at(&latest.parse().expect("url"), &version("0.30.0")).map(String::from)
    };
    assert_eq!(
        at("https://example.org/app/releases/latest/download/latest.json").as_deref(),
        Some("https://example.org/app/releases/download/v0.30.0/latest.json")
    );
    assert_eq!(at("https://example.org/latest.json"), None);
}
