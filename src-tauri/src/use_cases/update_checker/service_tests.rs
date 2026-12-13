use super::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

// R9 — the downloaded installer is kept until it is taken, once.
#[test]
fn the_downloaded_installer_is_kept_until_it_is_taken_once() {
    let state = UpdateState::new();
    assert_eq!(state.take_bytes(), None);
    state.set_bytes(vec![7, 8, 9]);
    assert_eq!(state.take_bytes(), Some(vec![7, 8, 9]));
    assert_eq!(state.take_bytes(), None);
}

// R8 — progress is the share of the bytes received so far, chunk after chunk: 250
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
    let mut context = tauri::test::mock_context(tauri::test::noop_assets());
    context.config_mut().plugins.0.insert(
        "updater".into(),
        serde_json::json!({
            "pubkey": "unused",
            "endpoints": ["https://configured.invalid/latest.json"]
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

    kept.record(crate::core::MigrationFailure {
        detail: "migration failed".to_string(),
        backups_dir: Some("/data/backups".to_string()),
    });

    let read = kept.read();
    assert_eq!(
        read.as_ref().map(|f| f.detail.as_str()),
        Some("migration failed")
    );
    assert_eq!(
        read.and_then(|f| f.backups_dir).as_deref(),
        Some("/data/backups")
    );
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
        let state = Arc::new(UpdateState::new());
        state.set_bytes(vec![1, 2, 3]);

        let refused = install(app.handle().clone(), Arc::clone(&state)).await;

        assert!(
            matches!(refused, Err(UpdateError::OperationFailed)),
            "{answer}: {refused:?}"
        );
        assert_eq!(state.take_bytes(), None, "{answer}");
    }
}

// TODO-037 — a build that manages no channel updates from the configured endpoint.
#[test]
fn a_build_without_a_managed_channel_reads_the_configured_one() {
    let app = app_with(None);

    let channel = managed_channel(app.handle());

    assert!(channel.endpoints.is_empty());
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
    assert!(state.take_bytes().is_none());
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
    let state = Arc::new(UpdateState::new());
    state.set_bytes(vec![1, 2, 3]);

    let refused = install(app.handle().clone(), Arc::clone(&state)).await;

    assert!(
        matches!(refused, Err(UpdateError::AccessRefused)),
        "{refused:?}"
    );
    assert!(state.take_bytes().is_none());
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
