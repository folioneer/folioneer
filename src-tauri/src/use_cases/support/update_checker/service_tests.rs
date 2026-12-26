use super::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

// UPD-013A — the downloaded installer is kept until an installation takes it, once.
#[tokio::test]
async fn upd_013a_the_downloaded_installer_is_kept_until_it_is_taken_once() {
    assert!(UpdateState::new().take().is_none());

    let state = downloaded().await;

    assert_eq!(
        state.take().map(|kept| kept.bytes).as_deref(),
        Some(INSTALLER)
    );
    assert!(state.take().is_none());
}

// UPD-008 — progress is the share of the bytes received so far, chunk after chunk: 250
// then 500 of 1 000 bytes are 25 % then 75 %; never above 100, and 0 while the size
// is not known or is nothing.
#[test]
fn progress_is_the_share_of_the_bytes_received_so_far() {
    let downloaded = std::sync::atomic::AtomicU64::new(0);
    assert_eq!(progress_after(&downloaded, 250, Some(1_000)), 25);
    assert_eq!(progress_after(&downloaded, 500, Some(1_000)), 75);
    assert_eq!(progress_after(&downloaded, 500, Some(1_000)), 100);
    assert_eq!(progress_after(&downloaded, 1, None), 0);
    assert_eq!(progress_after(&downloaded, 1, Some(0)), 0);
}

/// The installer of 0.30.0, its signature, and the public key it verifies against: made
/// for these tests, they sign nothing else.
const INSTALLER: &[u8] = b"the installer of 0.30.0";
const INSTALLER_SIGNATURE: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVSZ1JaTTJnOURZZ1dMeUdVaW9kdnNhNjE4NWZaWmZReVh4N3JQeU5MQkIwRU5LNG9wT3FMcmpUR0dLUWxKQTdCZk1PdnVtanVnaHdnYXh0SEthblF4TDFLbytRV3EyTUFVPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk3MjQ1ODUzCWZpbGU6aW5zdGFsbGVyCmRMRkxKa2tWWjBMeU5SY2cyZDdNYzkwT2JFd09nYytmYkttNExWaXNSa2V0cm1lZ2d1Y1RLMlU1eXlWNCs5N1VZYWZ3VWE4M1dWTk5TbzV3Q3Y2OENnPT0K";
const TEST_PUBLIC_KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDgxRDhEMDgzMzY5MzQ1NjAKUldSZ1JaTTJnOURZZ2JjRUlKR2ltSEV3NE5vdnZyZ2RNeTZyZ01Pc1ZCa0dEZEhSZFFrVi9RaTYK";

/// An update server whose latest release is `version`, signed with `signature`: it answers
/// its manifest, and [`INSTALLER`] at the installer's address, for as long as the test runs.
async fn offering(version: &str, signature: &str) -> Url {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let address = listener.local_addr().expect("address");
    let manifest = serde_json::json!({
        "version": version,
        "url": format!("http://{address}/installer"),
        "signature": signature,
    })
    .to_string();
    tokio::spawn(async move {
        loop {
            let (mut stream, _) = listener.accept().await.expect("accept");
            let mut buffer = vec![0; 8192];
            let read = stream.read(&mut buffer).await.expect("read");
            let body = if buffer[..read].starts_with(b"GET /installer ") {
                INSTALLER
            } else {
                manifest.as_bytes()
            };
            let head = format!(
                "HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                body.len()
            );
            stream.write_all(head.as_bytes()).await.expect("head");
            stream.write_all(body).await.expect("body");
        }
    });
    format!("http://{address}/latest.json")
        .parse()
        .expect("url")
}

/// The state once 0.30.0 was downloaded.
async fn downloaded() -> Arc<UpdateState> {
    let endpoint = offering("0.30.0", INSTALLER_SIGNATURE).await;
    let app = app_with(Some(channel(endpoint, &[])));
    let state = Arc::new(UpdateState::new());
    download(app.handle().clone(), Arc::clone(&state))
        .await
        .expect("downloaded");
    state
}

/// A server that answers its one request with `status` and hands the request text back.
async fn serve_once(status: &'static str) -> (Url, tokio::task::JoinHandle<String>) {
    serve(status, 1).await
}

/// A server that answers `count` requests with `status` — a refused check costs two,
/// the updater's own and the probe that classifies it — and hands the first request
/// text back.
async fn serve(status: &'static str, count: usize) -> (Url, tokio::task::JoinHandle<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let address = listener.local_addr().expect("address");
    let served = tokio::spawn(async move {
        let mut first = String::new();
        for answered in 0..count {
            let (mut stream, _) = listener.accept().await.expect("accept");
            let mut buffer = vec![0; 8192];
            let read = stream.read(&mut buffer).await.expect("read");
            let response =
                format!("HTTP/1.1 {status}\r\ncontent-length: 0\r\nconnection: close\r\n\r\n");
            stream.write_all(response.as_bytes()).await.expect("write");
            if answered == 0 {
                first = String::from_utf8_lossy(&buffer[..read]).to_lowercase();
            }
        }
        first
    });
    let endpoint = format!("http://{address}/latest.json")
        .parse()
        .expect("url");
    (endpoint, served)
}

fn channel(endpoint: Url, headers: &[(&str, &str)]) -> UpdateChannel {
    UpdateChannel {
        endpoints: vec![endpoint],
        headers: headers
            .iter()
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect(),
    }
}

/// A mock application carrying the updater plugin and, optionally, a channel.
fn app_with(channel: Option<UpdateChannel>) -> tauri::App<tauri::test::MockRuntime> {
    let configured = "https://configured.invalid/latest.json"
        .parse()
        .expect("url");
    app_configured(&configured, channel)
}

/// [`app_with`], `configured` the endpoint of its configuration.
fn app_configured(
    configured: &Url,
    channel: Option<UpdateChannel>,
) -> tauri::App<tauri::test::MockRuntime> {
    let mut context = tauri::test::mock_context(tauri::test::noop_assets());
    context.config_mut().plugins.0.insert(
        "updater".into(),
        serde_json::json!({
            "pubkey": TEST_PUBLIC_KEY,
            "endpoints": [configured],
            "dangerousInsecureTransportProtocol": true
        }),
    );
    let app = tauri::test::mock_builder()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .build(context)
        .expect("mock application");
    if let Some(channel) = channel {
        app.handle().manage(channel);
    }
    app
}

// UPD-018A (#732) — a startup failure stays readable for the rest of the launch.
#[test]
fn upd_018a_a_startup_failure_stays_readable() {
    let kept = StartupFailure::default();
    assert!(kept.read().is_none());

    let failure = crate::core::StartFailure::PutBack {
        running: "0.31.0".to_string(),
        version: Some("0.30.0".to_string()),
        error: "MigrationFailed".to_string(),
        detail: "migration failed".to_string(),
        backups_dir: "/data/backups".to_string(),
    };
    kept.record(failure.clone());

    assert_eq!(kept.read(), Some(failure));
}

// UPD-013A (#698) — installing with nothing downloaded restarts nothing and says so.
#[tokio::test]
async fn upd_013a_installing_with_nothing_downloaded_is_refused() {
    let app = app_with(None);
    let state = Arc::new(UpdateState::new());

    let refused = install(app.handle().clone(), Arc::clone(&state)).await;

    assert!(
        matches!(refused, Err(UpdateError::NoDownloadedUpdate)),
        "{refused:?}"
    );
}

// UPD-013A (#698) — an installation whose update the server no longer offers, or whose
// check fails, restarts nothing and uses the download up: trying again downloads anew.
#[tokio::test]
async fn upd_013a_an_update_no_longer_offered_or_a_failed_check_uses_the_download_up() {
    for answer in ["204 No Content", "500 Internal Server Error"] {
        let (endpoint, _served) = serve_once(answer).await;
        let app = app_with(Some(channel(endpoint, &[])));
        let state = downloaded().await;

        let refused = install(app.handle().clone(), Arc::clone(&state)).await;

        assert!(
            matches!(refused, Err(UpdateError::OperationFailed)),
            "{answer}: {refused:?}"
        );
        assert!(state.take().is_none(), "{answer}");
    }
}

// UPD-S1, UPD-013B, UPD-020 (#894) — 0.31.0 is published between the download of 0.30.0 and the
// restart: 0.30.0 is what is installed, its bytes judged on its own signature.
#[tokio::test]
async fn upd_s1_the_downloaded_version_is_installed_when_a_newer_one_is_offered() {
    let state = downloaded().await;
    let endpoint = offering("0.31.0", "the signature of another installer").await;
    let app = app_with(Some(channel(endpoint, &[])));

    let installed = confirmed(app.handle(), &state).await.expect("confirmed");

    assert_eq!(installed.update.version, "0.30.0");
    assert!(installed.update.verify(&installed.bytes).is_ok());
    let next = check(app.handle()).await.expect("check");
    assert_eq!(next.map(|update| update.version).as_deref(), Some("0.31.0"));
}

// UPD-S16, UPD-043 — a version left is not offered again, at startup or by hand; a later one is.
#[tokio::test]
async fn upd_s16_a_version_left_is_not_offered_again() {
    let folder = tempfile::tempdir().expect("data folder");
    let way_back = crate::core::WayBack::in_folder(folder.path());
    way_back.leave("0.31.0").expect("left");

    for (published, offered) in [("0.31.0", None), ("0.32.0", Some("0.32.0"))] {
        let endpoint = offering(published, INSTALLER_SIGNATURE).await;
        let app = app_with(Some(channel(endpoint, &[])));
        app.handle().manage(way_back.clone());

        let update = check(app.handle()).await.expect("check");

        assert_eq!(update.map(|update| update.version).as_deref(), offered);
    }
}

// UPD-S2, UPD-013A (#894) — no network at the restart: nothing is installed, and the
// download is used up.
#[tokio::test]
async fn upd_s2_an_update_server_out_of_reach_installs_nothing() {
    let state = downloaded().await;
    let unreachable = "http://127.0.0.1:9/latest.json".parse().expect("url");
    let app = app_with(Some(channel(unreachable, &[])));

    let refused = install(app.handle().clone(), Arc::clone(&state)).await;

    assert!(
        matches!(refused, Err(UpdateError::OperationFailed)),
        "{refused:?}"
    );
    assert!(state.take().is_none());
}

// UPD-S3, UPD-013A (#894) — 0.30.0 is withdrawn once downloaded and 0.29.0 is offered
// again: the withdrawn version is not installed.
#[tokio::test]
async fn upd_s3_a_withdrawn_version_is_not_installed() {
    let state = downloaded().await;
    let endpoint = offering("0.29.0", INSTALLER_SIGNATURE).await;
    let app = app_with(Some(channel(endpoint, &[])));

    let refused = confirmed(app.handle(), &state).await;

    assert!(
        matches!(refused, Err(UpdateError::OperationFailed)),
        "{:?}",
        refused.err()
    );
    assert!(state.take().is_none());

    download(app.handle().clone(), Arc::clone(&state))
        .await
        .expect("downloaded");
    let next = state.take().expect("the next download");
    assert_eq!(next.update.version, "0.29.0");
}

// UPD-013A (#894) — the installation itself fails, here on bytes that are not those
// signed: nothing restarts, the failure is said, the download is used up.
#[tokio::test]
async fn upd_013a_an_installation_that_fails_is_rejected() {
    let state = downloaded().await;
    let Downloaded { update, .. } = state.take().expect("downloaded");
    state.keep(Downloaded {
        update,
        bytes: b"other bytes".to_vec(),
    });
    let endpoint = offering("0.30.0", INSTALLER_SIGNATURE).await;
    let app = app_with(Some(channel(endpoint, &[])));

    let refused = install(app.handle().clone(), Arc::clone(&state)).await;

    assert!(
        matches!(refused, Err(UpdateError::OperationFailed)),
        "{refused:?}"
    );
    assert!(state.take().is_none());
}

// UPD-028A (#894) — a channel that sends credentials and lists no endpoint is asked at
// the public build's, so its refusal is recognised.
#[tokio::test]
async fn upd_028a_a_channel_without_endpoints_is_asked_at_the_configured_one() {
    let (endpoint, _served) = serve("401 Unauthorized", 2).await;
    let app = app_configured(
        &endpoint,
        Some(UpdateChannel {
            endpoints: Vec::new(),
            headers: vec![("authorization".into(), "Bearer revoked".into())],
        }),
    );

    let outcome = check(app.handle()).await;

    assert!(
        matches!(outcome, Err(UpdateError::AccessRefused)),
        "{outcome:?}"
    );
}

// TODO-037 — a build that manages no channel updates from the configured endpoint.
#[test]
fn a_build_without_a_managed_channel_reads_the_configured_one() {
    let app = app_with(None);

    let channel = managed_channel(app.handle());

    let configured: Url = "https://configured.invalid/latest.json"
        .parse()
        .expect("url");
    assert_eq!(channel.endpoints, [configured]);
    assert!(channel.headers.is_empty());
}

// TODO-037 — the channel the composition root manages is the one every request uses.
#[tokio::test]
async fn the_managed_channel_is_the_one_the_check_uses() {
    let (endpoint, served) = serve_once("204 No Content").await;
    let app = app_with(Some(channel(
        endpoint,
        &[("authorization", "Bearer channel-token")],
    )));

    let update = check(app.handle()).await.expect("check");

    assert!(update.is_none());
    assert!(served
        .await
        .expect("served")
        .contains("authorization: bearer channel-token"));
}

// UPD-028 — a refused check answers the refusal instead of "no update".
#[tokio::test]
async fn a_refused_check_returns_the_refusal() {
    let (endpoint, _served) = serve("401 Unauthorized", 2).await;
    let app = app_with(Some(channel(
        endpoint,
        &[("authorization", "Bearer expired")],
    )));

    let outcome = check(app.handle()).await;

    assert!(matches!(outcome, Err(UpdateError::AccessRefused)));
}

// UPD-029 (#894) — a refusal is not remembered: the next check asks the server again (two
// requests a check: the updater's, then the probe) and is refused again.
#[tokio::test]
async fn upd_029_the_check_after_a_refusal_asks_the_server_again() {
    let (endpoint, served) = serve("401 Unauthorized", 4).await;
    let app = app_with(Some(channel(
        endpoint,
        &[("authorization", "Bearer expired")],
    )));

    for _ in 0..2 {
        let outcome = check(app.handle()).await;
        assert!(
            matches!(outcome, Err(UpdateError::AccessRefused)),
            "{outcome:?}"
        );
    }

    served.await.expect("the four requests arrived");
}

// UPD-036 — a check that fails is reported as a failure, never as "up to date";
// the startup check's silence is the window's (UPD-021). A channel that sends nothing
// is not probed, so the failure is no refusal.
#[tokio::test]
async fn upd_036_a_failed_check_is_reported_as_a_failure() {
    let (endpoint, _served) = serve_once("500 Internal Server Error").await;
    let app = app_with(Some(UpdateChannel {
        endpoints: vec![endpoint],
        headers: Vec::new(),
    }));

    let outcome = check(app.handle()).await;

    assert!(
        matches!(outcome, Err(UpdateError::OperationFailed)),
        "{outcome:?}"
    );
}

// UPD-028A — the endpoints are asked in their order until one answers: one that
// cannot be reached is passed over, and the first answer decides.
#[tokio::test]
async fn upd_028a_an_unreachable_endpoint_is_passed_over() {
    let unreachable: Url = {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let address = listener.local_addr().expect("address");
        format!("http://{address}/latest.json")
            .parse()
            .expect("url")
    };
    let (refusing, _served) = serve("403 Forbidden", 2).await;
    let app = app_with(Some(UpdateChannel {
        endpoints: vec![unreachable, refusing],
        headers: vec![("authorization".into(), "Bearer revoked".into())],
    }));

    let outcome = check(app.handle()).await;

    assert!(
        matches!(outcome, Err(UpdateError::AccessRefused)),
        "{outcome:?}"
    );
}

// UPD-023 / UPD-028 — a download whose check is refused reports the refusal and frees
// the next attempt (UPD-024).
#[tokio::test]
async fn upd_028_a_refused_download_is_a_refusal_and_frees_the_next_attempt() {
    let (endpoint, _served) = serve("401 Unauthorized", 2).await;
    let app = app_with(Some(channel(
        endpoint,
        &[("authorization", "Bearer expired")],
    )));
    let state = Arc::new(UpdateState::new());

    let refused = download(app.handle().clone(), Arc::clone(&state)).await;

    assert!(
        matches!(refused, Err(UpdateError::AccessRefused)),
        "{refused:?}"
    );
    assert!(!state.is_downloading.load(Ordering::SeqCst));
    assert!(state.take().is_none());
}

// UPD-010 — a download already under way is not started twice.
#[tokio::test]
async fn upd_010_a_second_download_is_ignored() {
    let app = app_with(None);
    let state = Arc::new(UpdateState::new());
    state.is_downloading.store(true, Ordering::SeqCst);

    let ignored = download(app.handle().clone(), Arc::clone(&state)).await;

    assert!(ignored.is_ok());
    assert!(state.is_downloading.load(Ordering::SeqCst));
}

// UPD-028 (#873) — a refused access during the install's re-check is recognised as a
// refusal, as for a check or a download.
#[tokio::test]
async fn upd_028_a_refusal_at_install_is_a_refusal() {
    let (endpoint, _served) = serve("401 Unauthorized", 2).await;
    let app = app_with(Some(channel(
        endpoint,
        &[("authorization", "Bearer expired")],
    )));
    let state = downloaded().await;

    let refused = install(app.handle().clone(), Arc::clone(&state)).await;

    assert!(
        matches!(refused, Err(UpdateError::AccessRefused)),
        "{refused:?}"
    );
    assert!(state.take().is_none());
}

// TODO-037 — the endpoint and the headers of the channel are the ones the updater's own
// check request goes to and carries.
#[tokio::test]
async fn a_replaced_endpoint_and_header_reach_the_update_request() {
    let (endpoint, served) = serve_once("204 No Content").await;
    let app = app_with(None);

    let updater = channel_updater(
        app.handle(),
        &channel(endpoint, &[("authorization", "Bearer channel-token")]),
        Wanted::Update,
    )
    .expect("updater");
    let update = updater.check().await.expect("check");

    assert!(update.is_none());
    let request = served.await.expect("served");
    assert!(request.starts_with("get /latest.json "));
    assert!(request.contains("authorization: bearer channel-token"));
}

// UPD-028 — a server answering 401, 403 or 404 to a channel that sends headers refuses
// this build's access; a host hiding what a credential cannot reach answers 404.
#[tokio::test]
async fn a_401_403_or_404_answer_to_a_channel_with_headers_is_a_refusal() {
    for status in ["401 Unauthorized", "403 Forbidden", "404 Not Found"] {
        let (endpoint, served) = serve_once(status).await;

        let refused =
            access_refused(&channel(endpoint, &[("authorization", "Bearer expired")])).await;

        assert!(refused, "{status}");
        assert!(served
            .await
            .expect("served")
            .contains("authorization: bearer expired"));
    }
}

// UPD-028 — a download can be refused where the check was not: the installer's own
// address is asked, not the endpoint.
#[tokio::test]
async fn a_refused_installer_address_is_a_refusal_even_when_the_endpoint_answers() {
    let (endpoint, _endpoint_served) = serve_once("200 OK").await;
    let (installer, installer_served) = serve_once("403 Forbidden").await;
    let channel = channel(endpoint, &[("authorization", "Bearer expired")]);

    assert!(access_refused_at(&installer, &channel).await);
    assert!(installer_served
        .await
        .expect("served")
        .contains("authorization: bearer expired"));
}

// UPD-028 — any other answer is not a refusal: a server failing stays a silent failure.
#[tokio::test]
async fn a_server_error_is_not_a_refusal() {
    let (endpoint, _served) = serve_once("500 Internal Server Error").await;

    assert!(!access_refused(&channel(endpoint, &[("authorization", "Bearer valid")])).await);
}

// UPD-021 — a channel without headers is never probed: nothing is sent, and the
// anonymous failure stays silent.
#[tokio::test]
async fn a_channel_without_headers_is_never_probed() {
    let (endpoint, served) = serve_once("401 Unauthorized").await;

    assert!(!access_refused(&channel(endpoint, &[])).await);
    assert!(!served.is_finished());
    served.abort();
}
