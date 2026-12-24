//! Headless entry of the command line (CLI-030, CLI-031): no window, no event, the same
//! data folder as the application — refused while the window owns it.

use std::path::Path;

use crate::core::{Database, BACKEND};
use crate::shared::infrastructure::app_directories;
use crate::shared::infrastructure::container::AppContainer;
use crate::shared::infrastructure::window_lock::WindowLock;

use super::args::{parse, Command, Invocation, Listed, Writing};
use super::help::help;
use super::orchestrator::CommandRunner;
use super::output::{refused, render, Printed, RECORDED, WRONG_USAGE};
use crate::use_cases::transaction::shared::Refusal;

/// Reads the arguments after the program name, runs the command against the data folder,
/// and returns what to print with the exit code. `program` is the name the user typed it
/// under, for the help it prints (CLI-016).
pub async fn run(program: &str, args: &[String]) -> Printed {
    let (command, json) = match parse(args) {
        Ok(Invocation::Run { command, json }) => (command, json),
        Ok(Invocation::Help(topic)) => {
            return Printed {
                stdout: Some(help(program, topic)),
                stderr: None,
                exit_code: RECORDED,
            }
        }
        // CLI-024 — the mistake and where to read how, never the whole help.
        Err(error) => {
            return Printed {
                stdout: None,
                stderr: Some(format!(
                    "error: {}\nTry '{}'.",
                    error.message,
                    error.topic.invocation(program)
                )),
                exit_code: WRONG_USAGE,
            }
        }
    };
    let Some(data_dir) = app_directories::resolve_local_data_dir() else {
        return refused(&unavailable("no data folder for this user"), json);
    };
    run_in(&data_dir, command, json).await
}

/// Runs a parsed command against the portfolio in `data_dir`.
pub(crate) async fn run_in(data_dir: &Path, command: Command, json: bool) -> Printed {
    // CLI-032 — a command works on an existing portfolio; it never creates one.
    if !Database::exists_in(data_dir) {
        return refused(
            &Refusal {
                code: "NoPortfolio".to_string(),
                message: "no portfolio for this user on this computer".to_string(),
            },
            json,
        );
    }
    let writing = match command {
        Command::List(listed) => return list_in(data_dir, listed, json).await,
        Command::Write(writing) => writing,
    };
    // CLI-030 — held until the command has written, so a window cannot start meanwhile and
    // two commands never write at once.
    let _lock = match WindowLock::acquire(data_dir) {
        Ok(Some(lock)) => lock,
        Ok(None) => {
            return refused(
                &Refusal {
                    code: "WindowOpen".to_string(),
                    message: "close Folioneer first — it is open and owns the portfolio"
                        .to_string(),
                },
                json,
            )
        }
        Err(error) => {
            tracing::error!(target: BACKEND, err = %error, "command line: window lock unavailable");
            return refused(&unavailable("the data folder cannot be locked"), json);
        }
    };
    let database = match Database::new(data_dir.to_path_buf()).await {
        Ok(database) => database,
        Err(error) => {
            tracing::error!(target: BACKEND, err = %format!("{error:#}"), "command line: database initialization failed");
            return refused(&unavailable("the portfolio could not be opened"), json);
        }
    };
    // No event bus: nothing listens (CLI-031).
    let container = AppContainer::for_headless(database.pool);
    let runner = CommandRunner::new(container.account_service, container.asset_service);
    let today = crate::shared::domain::iso_date::today();
    let outcome = match writing {
        Writing::Record(recording) => runner.run(recording, today).await,
        Writing::Cash(cash, way) => runner.run_cash(cash, way, today).await,
        Writing::Dividend(dividend) => runner.run_dividend(dividend, today).await,
        Writing::AddAsset(named) => runner.add_asset(named).await,
        Writing::Price(price) => runner.record_price(price, today).await,
    };
    render(&outcome, json)
}

/// CLI-018 / CLI-019 — a list only reads: it takes no lock and opens the portfolio for
/// reading, so it answers while the window is open and never changes the portfolio file.
async fn list_in(data_dir: &Path, listed: Listed, json: bool) -> Printed {
    let database = match Database::open_read_only(data_dir).await {
        Ok(database) => database,
        Err(error) => {
            tracing::error!(target: BACKEND, err = %format!("{error:#}"), "command line: read-only open failed");
            return refused(&unavailable("the portfolio could not be opened"), json);
        }
    };
    let container = AppContainer::for_headless(database.pool.clone());
    let runner = CommandRunner::new(container.account_service, container.asset_service);
    let printed = render(&runner.list(listed).await, json);
    database.pool.close().await;
    printed
}

fn unavailable(reason: &str) -> Refusal {
    Refusal {
        code: "DatabaseError".to_string(),
        message: reason.to_string(),
    }
}

#[cfg(test)]
#[path = "headless_tests.rs"]
mod tests;
