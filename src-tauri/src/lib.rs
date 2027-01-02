//! Folioneer Backend
//!
//! This crate provides the backend logic for managing financial portfolios,
//! including assets, accounts, and exchange rates.

#![deny(missing_docs)]
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)
)] // BE-23
#![cfg_attr(not(test), deny(clippy::print_stdout, clippy::print_stderr))] // BE-29
#![cfg_attr(not(test), warn(clippy::too_many_lines, unreachable_pub))] // BE-40, BE-5
#![cfg_attr(not(test), deny(clippy::indexing_slicing))]
#![cfg_attr(not(test), deny(clippy::unreachable))]
#![cfg_attr(not(test), deny(clippy::todo))]
#![cfg_attr(not(test), deny(clippy::unimplemented))]

use crate::context::account::AccountService;
use crate::context::asset::AssetService;
use crate::core::{SideEffectEventBus, BACKEND};
use anyhow::Context;
use std::{fs, sync::Arc};
use tracing_subscriber::{filter::LevelFilter, fmt, prelude::*, EnvFilter};

/// The agent connection: an interface beside the window, reached through a bridge (AGT).
mod agent_connection;
/// The Tauri shell: window, commands, updater (feature `app`).
#[cfg(feature = "app")]
mod app;
/// The folders of this run of the window.
#[cfg(feature = "app")]
mod app_folders;
/// DDD Bounded Contexts
pub mod context;
/// Shared core utilities
pub mod core;
/// The demo: an invented portfolio opened read-only in place of the user's, behind the
/// switch every read command goes through (DEM, ADR-026).
mod demo;
/// The one file a build differs by: external data sources and update channel (ADR-020)
mod extensions;
/// A start whose portfolio could not be opened.
#[cfg(feature = "app")]
mod refused_start;
/// Cross-cutting infrastructure shared across bounded contexts (gold layout)
pub mod shared;
/// Application use cases
pub mod use_cases;
#[cfg(feature = "app")]
pub use app::run;

/// Global application state.
pub struct AppState {
    /// Database connection pool.
    pub db: Arc<core::Database>,
    /// System-wide event bus.
    pub event_bus: Arc<SideEffectEventBus>,
    /// Unified asset management service.
    pub asset_service: Arc<AssetService>,
    /// Account management service (owns account, holding, and transaction operations).
    pub account_service: Arc<AccountService>,
}

/// Headless entry for the OS-triggered scheduled run (SPF-016, SPF-020):
/// no Tauri builder, no window — runs the sweep and returns the exit code.
pub fn run_scheduled_fetch_headless() -> i32 {
    use use_cases::market_data::scheduled_fetch::headless::{self, HeadlessProviders};

    exit_code_on_new_runtime(headless::run(|| {
        extensions::providers().map(|providers| {
            let data_dir = shared::infrastructure::app_directories::resolve_local_data_dir();
            HeadlessProviders {
                price:
                    use_cases::market_data::shared::chosen_price_provider::ChosenPriceProvider::of(
                        providers.price,
                        data_dir.as_deref(),
                    )
                    .into_active(),
                rate_history: providers.rate_history,
            }
        })
    }))
}

/// What the program does when it starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Start {
    /// AGT-012 — the bridge an agent talks to: `--mcp`, first.
    AgentBridge,
    /// SPF-020 — the daily download the computer starts, without a window.
    ScheduledFetch,
    /// The application: no argument, or one it does not know.
    Window,
}

impl Start {
    /// The start the program's arguments ask for.
    pub fn of(args: &[String]) -> Self {
        if args.first().is_some_and(|first| first == "--mcp") {
            Self::AgentBridge
        } else if args.iter().any(|argument| argument == "--scheduled-fetch") {
            Self::ScheduledFetch
        } else {
            Self::Window
        }
    }
}

/// Headless entry of the bridge (ADR-023, AGT-010): serves one agent client on the standard
/// input and output until it leaves, passing its tool calls to the running application. It
/// opens no database and writes no log: it holds nothing of the portfolio.
pub fn run_agent_bridge() -> i32 {
    exit_code_on_new_runtime(async {
        let connector: agent_connection::bridge::Connector = Box::new(|| {
            Box::pin(async {
                let data_dir = shared::infrastructure::app_directories::resolve_local_data_dir()?;
                agent_connection::channel::reach(&data_dir).await
            })
        });
        match agent_connection::bridge::serve(tokio::io::stdin(), tokio::io::stdout(), connector)
            .await
        {
            Ok(()) => 0,
            Err(_) => 1,
        }
    })
}

/// Runs a headless entry to completion on a runtime of its own and returns its exit
/// code; 1 when no runtime can be started.
#[expect(clippy::print_stderr, reason = "no runtime, so no log")]
fn exit_code_on_new_runtime(entry: impl std::future::Future<Output = i32>) -> i32 {
    match tokio::runtime::Runtime::new() {
        Ok(runtime) => runtime.block_on(entry),
        Err(error) => {
            eprintln!("headless run: no async runtime: {error}");
            1
        }
    }
}

/// Initialize tracing: append to `app.log` and to the lines a problem report reads
/// (REP-010), and write to stderr.
pub(crate) fn initialize_tracing(log_dir: &std::path::Path) -> anyhow::Result<()> {
    let log_file = log_dir.join("app.log");

    let file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_file)
        .with_context(|| "Failed to open log file")?;

    let (report_lines, not_kept) = match core::log_lines::LogLinesLayer::open(log_dir) {
        Ok(layer) => (Some(layer), None),
        Err(error) => (None, Some(error)),
    };

    log_subscriber(
        file,
        report_lines,
        std::io::stderr,
        std::env::var(EnvFilter::DEFAULT_ENV).ok().as_deref(),
        cfg!(debug_assertions),
    )
    .try_init()
    .with_context(|| "Failed to install the tracing subscriber")?;

    if let Some(error) = not_kept {
        tracing::warn!(target: BACKEND, err = ?error.kind(), "the lines of a problem report are not kept");
    }
    tracing::trace!(target: BACKEND, path = %log_file.display(), "Logging initialized");
    Ok(())
}

/// Where each log line goes. `rust_log` sets what `app.log` and the terminal show; without it,
/// `app.log` holds the information lines, and the terminal shows them in a debug build only:
/// an installed program writes nothing there but its warnings and errors.
fn log_subscriber<W>(
    file: fs::File,
    report_lines: Option<core::log_lines::LogLinesLayer>,
    terminal: W,
    rust_log: Option<&str>,
    debug_build: bool,
) -> impl tracing::Subscriber + Send + Sync
where
    W: for<'w> fmt::MakeWriter<'w> + Send + Sync + 'static,
{
    let level_or = |default: &str| {
        rust_log
            .and_then(|chosen| EnvFilter::try_new(chosen).ok())
            .unwrap_or_else(|| EnvFilter::new(default))
    };
    let terminal_default = if debug_build { "info" } else { "warn" };

    tracing_subscriber::registry()
        .with(
            fmt::layer()
                .with_ansi(false)
                .with_writer(file)
                .with_filter(level_or("info")),
        )
        .with(
            fmt::layer()
                .with_writer(terminal)
                .with_filter(level_or(terminal_default)),
        )
        // REP-010 — `RUST_LOG` never sets what a report holds.
        .with(report_lines.with_filter(LevelFilter::INFO))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn start_of(line: &str) -> Start {
        let args: Vec<String> = line.split_whitespace().map(str::to_string).collect();
        Start::of(&args)
    }

    // AGT-012 — `--mcp` first starts the bridge, and not when it comes after another argument.
    #[test]
    fn agt_012_only_mcp_as_the_first_argument_starts_the_bridge() {
        assert_eq!(start_of("--mcp"), Start::AgentBridge);
        assert_eq!(start_of("--mcp anything"), Start::AgentBridge);
        assert_eq!(start_of(""), Start::Window);
        assert_eq!(start_of("holding --mcp"), Start::Window);
        assert_eq!(start_of("--scheduled-fetch --mcp"), Start::ScheduledFetch);
    }

    // AGT-S50 — a command of the former command line opens the window, which records nothing.
    #[test]
    fn agt_s50_a_former_command_opens_the_window() {
        let old = "holding deposit --account PEA --amount 500";
        assert_eq!(start_of(old), Start::Window);
    }

    // The headless entry returns the exit code its run produces (TODO-047, SPF-020).
    #[test]
    fn a_headless_run_returns_its_exit_code() {
        assert_eq!(exit_code_on_new_runtime(async { 0 }), 0);
        assert_eq!(exit_code_on_new_runtime(async { 3 }), 3);
    }

    // The core sets up its own logging (TODO-047): the log file is created in the given folder,
    // and a folder that does not exist is an error, not a panic.
    #[test]
    fn tracing_writes_to_app_log_and_refuses_a_missing_folder() {
        let missing = std::env::temp_dir()
            .join("folioneer-no-such-folder")
            .join("deeper");
        assert!(initialize_tracing(&missing).is_err());

        let dir = tempfile::tempdir().expect("temp dir");
        initialize_tracing(dir.path()).expect("tracing installed");
        assert!(dir.path().join("app.log").exists());
    }

    /// What `app.log`, the lines of a report and the terminal hold after one line of each level.
    fn written(rust_log: Option<&str>, debug_build: bool) -> [String; 3] {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = |name: &str| dir.path().join(name);
        let create = |name: &str| fs::File::create(path(name)).expect("log file");
        let report_lines = core::log_lines::LogLinesLayer::open(dir.path()).expect("report lines");
        let subscriber = log_subscriber(
            create("app.log"),
            Some(report_lines),
            create("terminal"),
            rust_log,
            debug_build,
        );
        tracing::subscriber::with_default(subscriber, || {
            tracing::info!(target: BACKEND, "an information");
            tracing::warn!(target: BACKEND, "a warning");
            tracing::error!(target: BACKEND, "an error");
        });
        ["app.log", "lines.jsonl", "terminal"]
            .map(|name| fs::read_to_string(path(name)).expect("readable log"))
    }

    #[test]
    fn an_installed_program_shows_only_warnings_and_errors_in_the_terminal() {
        let [app_log, report_lines, terminal] = written(None, false);

        assert!(!terminal.contains("an information"), "{terminal}");
        assert!(terminal.contains("a warning"), "{terminal}");
        assert!(terminal.contains("an error"), "{terminal}");
        assert!(app_log.contains("an information"), "{app_log}");
        assert!(report_lines.contains("an information"), "{report_lines}");
    }

    #[test]
    fn a_debug_build_or_a_chosen_level_shows_information_in_the_terminal() {
        for (rust_log, debug_build) in [(None, true), (Some("info"), false)] {
            let [_, _, terminal] = written(rust_log, debug_build);
            assert!(terminal.contains("an information"), "{terminal}");
        }
    }
}
