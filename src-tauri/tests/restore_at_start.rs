//! Integration tests for a start on a portfolio a newer version changed (UPD-040): the copy
//! offered in its place (UPD-041) and its replacement before it is open (BAK-029).
//!
//! Real SQLite files in a folder per computer, opened by `Database` as the application does. A
//! newer version is played by the mark it leaves: a migration this one does not know. The
//! portfolios are invented data.

#[path = "common/day.rs"]
mod day;

use day::day;
use folioneer_lib::context::account::EntryDate;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use folioneer_lib::core::{Database, PortfolioStore, SideEffectEventBus, StartFailure, WayBack};
use folioneer_lib::shared::infrastructure::container::AppContainer;
use folioneer_lib::use_cases::files::backup::{
    BackupError, BackupUseCase, KeptCopyOrigin, OfferedCopy, RestoreAtStartUseCase, RestoreSource,
};
use folioneer_lib::use_cases::market_data::scheduled_fetch::{
    ScheduledFetchRepository, SqliteScheduledFetchRepository,
};
use folioneer_lib::use_cases::shared::agents_connected::{AgentsConnected, AgentsKeptOut};
use sqlx::sqlite::SqliteConnectOptions;
use sqlx::{ConnectOptions, Connection, SqliteConnection, SqlitePool};

/// The version the user goes back to, one after it, and the one that changed the portfolio: none
/// is ever the version built, whose start on its own portfolio keeps no copy.
const OLDER: &str = "0.0.2";
const BETWEEN: &str = "0.0.3";
const NEWER: &str = "99.0.0";

struct NoAgent;
struct Nobody;
impl AgentsKeptOut for Nobody {}

#[async_trait::async_trait]
impl AgentsConnected for NoAgent {
    fn names(&self) -> Vec<String> {
        Vec::new()
    }
    async fn end_sessions(&self) {}

    async fn disconnect(&self) -> Box<dyn AgentsKeptOut> {
        Box::new(Nobody)
    }
}

async fn open(folder: &Path) -> SqlitePool {
    Database::new(folder.to_path_buf())
        .await
        .expect("opened")
        .pool
}

/// Records an account holding `deposits` deposits.
async fn record(pool: &SqlitePool, name: &str, deposits: u32) {
    let services = AppContainer::build(pool.clone(), None, None, None);
    services
        .asset_service
        .seed_cash_asset("EUR")
        .await
        .expect("cash");
    let accounts = &services.account_service;
    let account = accounts
        .create(name.into(), "Bank".into(), "EUR".into(), true)
        .await
        .expect("account")
        .id;
    for nth in 1..=deposits {
        accounts
            .record_deposit(
                &account,
                EntryDate::on_the_day(day(&format!("2026-03-{nth:02}"))),
                1_000_000_000,
                None,
            )
            .await
            .expect("deposit");
    }
}

async fn last_opened_by(pool: &SqlitePool, version: &str) {
    sqlx::query("UPDATE portfolio_settings SET value = ? WHERE name = 'last_opened_by'")
        .bind(version)
        .execute(pool)
        .await
        .expect("version");
}

/// The portfolio of `folder`, left by `version`, copied as the next version starts on it.
async fn copy_left_by(folder: &Path, version: &str) {
    let pool = open(folder).await;
    last_opened_by(&pool, version).await;
    pool.close().await;
    open(folder).await.close().await;
}

/// `NEWER` changes the form of the data of `file`.
async fn change_form(file: &Path) {
    let mut conn = connect(file).await;
    sqlx::raw_sql(
        "INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time)
         VALUES (99999999999999, 'newer', 1, x'00', 0);
         UPDATE portfolio_settings SET value = '99.0.0' WHERE name = 'last_opened_by';",
    )
    .execute(&mut conn)
    .await
    .expect("changed");
    conn.close().await.expect("closed");
}

async fn connect(file: &Path) -> SqliteConnection {
    SqliteConnectOptions::new()
        .filename(file)
        .connect()
        .await
        .expect("opened")
}

fn portfolio(folder: &Path) -> PathBuf {
    folder.join("portfolio")
}

async fn transactions(file: &Path) -> i64 {
    let mut conn = connect(file).await;
    let count = sqlx::query_scalar("SELECT COUNT(*) FROM transactions")
        .fetch_one(&mut conn)
        .await
        .expect("counted");
    conn.close().await.expect("closed");
    count
}

/// What this computer's data holds of its fetches.
async fn fetches(file: &Path) -> i64 {
    let mut conn = connect(file).await;
    let count = sqlx::query_scalar("SELECT COUNT(*) FROM scheduled_fetch_runs")
        .fetch_one(&mut conn)
        .await
        .expect("counted");
    conn.close().await.expect("closed");
    count
}

/// Puts the copies kept in `folder` in a form unknown here.
async fn make_copies_unreadable(folder: &Path) {
    for copy in std::fs::read_dir(folder.join("backups")).expect("copies") {
        change_form(&copy.expect("entry").path()).await;
    }
}

fn going_back(folder: &Path) -> RestoreAtStartUseCase {
    RestoreAtStartUseCase::new(folder.to_path_buf(), OLDER, Some(NEWER.to_string()))
}

fn put_aside(folder: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(folder.join("put-aside"))
        .map(|entries| entries.map(|entry| entry.expect("entry").path()).collect())
        .unwrap_or_default()
}

/// A portfolio of two deposits copied as `OLDER` left it, then changed by `NEWER`, which
/// recorded three more.
async fn changed_by_a_newer_version() -> tempfile::TempDir {
    let folder = tempfile::tempdir().expect("data folder");
    let pool = open(folder.path()).await;
    record(&pool, "PEA", 2).await;
    sqlx::query(
        "INSERT INTO scheduled_fetch_runs
         (id, executed_at, trigger_date, outcome, updated_count, skipped_count)
         VALUES ('run', '2026-03-02T08:00:00', '2026-03-02', 'Succeeded', 1, 0)",
    )
    .execute(&pool)
    .await
    .expect("fetched");
    pool.close().await;
    copy_left_by(folder.path(), OLDER).await;
    let pool = open(folder.path()).await;
    record(&pool, "CTO", 3).await;
    pool.close().await;
    change_form(&portfolio(folder.path())).await;
    folder
}

// BAK-034 — no room to read the copy offered: the copies are not said to be unreadable.
#[tokio::test]
async fn bak_034_no_room_to_read_the_copy_offered_is_told_so() {
    let folder = changed_by_a_newer_version().await;
    let start = going_back(folder.path());
    // A file where the folder goes: no copy can be read apart.
    std::fs::write(folder.path().join("restoring"), "").expect("file");
    assert_eq!(start.offered_copy().await, Err(BackupError::NotCopied));
}

// UPD-S19, UPD-040, UPD-041, BAK-023, BAK-029, UPD-047 — the portfolio is refused unchanged; the
// copy offered brings back what the older version left, what the newer recorded is put aside,
// and the restore is kept to be told.
#[tokio::test]
async fn upd_s19_the_copy_offered_takes_the_place_of_a_portfolio_too_recent() {
    let folder = changed_by_a_newer_version().await;
    let file = portfolio(folder.path());

    let error = Database::new(folder.path().to_path_buf())
        .await
        .err()
        .expect("refused");
    assert!(matches!(
        StartFailure::from_error(&error),
        StartFailure::TooRecent { version: Some(version), .. } if version == NEWER
    ));
    assert_eq!(transactions(&file).await, 5);

    let start = going_back(folder.path());
    let offered = start.offered_copy().await.expect("read").expect("one");
    assert_eq!(offered.copy.origin, KeptCopyOrigin::BeforeUpdate);
    assert_eq!(offered.copy.app_version.as_deref(), Some(OLDER));
    assert_eq!((offered.holds.accounts, offered.holds.transactions), (1, 2));

    let source = RestoreSource::KeptCopy {
        id: offered.copy.id.clone(),
    };
    start.restore(&source).await.expect("restored");

    let aside = put_aside(folder.path());
    assert_eq!(aside.len(), 1);
    assert_eq!(transactions(&aside[0]).await, 5);
    open(folder.path()).await.close().await;
    assert_eq!(transactions(&file).await, 2);
    assert_eq!(fetches(&file).await, 1);

    let told = WayBack::in_folder(folder.path()).restored().expect("kept");
    assert_eq!(told.copied_at, Some(offered.copy.made_at));
    assert_eq!(told.left_by.as_deref(), Some(OLDER));
    assert_eq!(told.version_left.as_deref(), Some(NEWER));
    assert_eq!(told.version_reached, OLDER);
}

// UPD-S9, UPD-041 — the copy the running version left is offered before a later one; one a newer
// version left in a form unknown here is never offered.
#[tokio::test]
async fn upd_s9_the_copy_of_the_running_version_comes_first() {
    let folder = tempfile::tempdir().expect("data folder");
    open(folder.path()).await.close().await;
    copy_left_by(folder.path(), OLDER).await;
    let pool = open(folder.path()).await;
    record(&pool, "PEA", 1).await;
    pool.close().await;
    copy_left_by(folder.path(), BETWEEN).await;
    change_form(&portfolio(folder.path())).await;

    let offered = |version: &'static str| {
        let start = RestoreAtStartUseCase::new(folder.path().to_path_buf(), version, None);
        async move { start.offered_copy().await.expect("read") }
    };
    let app_version = |copy: Option<OfferedCopy>| copy.and_then(|offered| offered.copy.app_version);
    assert_eq!(app_version(offered(OLDER).await).as_deref(), Some(OLDER));
    assert_eq!(
        app_version(offered("0.0.1").await).as_deref(),
        Some(BETWEEN)
    );

    // The copy offered is restored, and the other one stays.
    let start = going_back(folder.path());
    let copy = start.offered_copy().await.expect("read").expect("one").copy;
    let source = RestoreSource::KeptCopy { id: copy.id };
    start.restore(&source).await.expect("restored");
    assert_eq!(transactions(&portfolio(folder.path())).await, 0);
    assert_eq!(
        app_version(offered(BETWEEN).await).as_deref(),
        Some(BETWEEN)
    );

    make_copies_unreadable(folder.path()).await;
    assert_eq!(offered(OLDER).await, None);
}

// UPD-S17, BAK-029, BAK-033 — a backup file restored when no copy can be read: until then nothing
// changed, and this computer's data starts anew.
#[tokio::test]
async fn upd_s17_a_backup_file_takes_the_place_of_a_portfolio_too_recent() {
    let saved = tempfile::tempdir().expect("data folder");
    let pool = open(saved.path()).await;
    record(&pool, "PEA", 4).await;
    let chosen = tempfile::tempdir().expect("chosen folder");
    let report = BackupUseCase::new(
        Arc::new(PortfolioStore::new(
            pool.clone(),
            saved.path().into(),
            OLDER,
        )),
        Arc::new(NoAgent),
        Arc::new(SideEffectEventBus::new()),
    )
    .save(chosen.path())
    .await
    .expect("saved");

    let folder = changed_by_a_newer_version().await;
    make_copies_unreadable(folder.path()).await;
    let start = going_back(folder.path());
    assert_eq!(start.offered_copy().await, Ok(None));
    let source = RestoreSource::File {
        path: report.written_to,
    };
    let held = start.holds(&source).await.expect("read");
    assert_eq!(held.transactions, 4);
    assert_eq!(transactions(&portfolio(folder.path())).await, 5);

    start.restore(&source).await.expect("restored");

    let pool = open(folder.path()).await;
    let schedule = SqliteScheduledFetchRepository::new(pool.clone());
    let settings = schedule.get_configuration().await.expect("read");
    assert!(!settings.enabled);
    schedule
        .save_configuration(true, "19:00")
        .await
        .expect("saved");
    let settings = schedule.get_configuration().await.expect("read");
    assert!(settings.enabled);
    pool.close().await;
    assert_eq!(fetches(&portfolio(folder.path())).await, 0);
    assert_eq!(transactions(&portfolio(folder.path())).await, 4);
    let told = WayBack::in_folder(folder.path()).restored().expect("kept");
    assert_eq!(told.copied_at, None);
}

// BAK-023, BAK-025, BAK-029 — a portfolio that holds nothing is put aside too, and the restored
// one counts as last opened by the running version.
#[tokio::test]
async fn bak_029_an_empty_portfolio_is_put_aside_too() {
    let folder = tempfile::tempdir().expect("data folder");
    copy_left_by(folder.path(), "0.27.0").await;
    change_form(&portfolio(folder.path())).await;
    let start = going_back(folder.path());
    let copy = start.offered_copy().await.expect("read").expect("one").copy;

    let source = RestoreSource::KeptCopy { id: copy.id };
    start.restore(&source).await.expect("restored");

    assert_eq!(put_aside(folder.path()).len(), 1);
    let mut conn = connect(&portfolio(folder.path())).await;
    let last: String =
        sqlx::query_scalar("SELECT value FROM portfolio_settings WHERE name = 'last_opened_by'")
            .fetch_one(&mut conn)
            .await
            .expect("version");
    assert_eq!(last, OLDER);
}

// BAK-022, BAK-029 — what cannot be read, or is as recent, changes nothing.
#[tokio::test]
async fn bak_029_a_source_refused_changes_nothing() {
    let folder = changed_by_a_newer_version().await;
    let start = going_back(folder.path());
    let note = folder.path().join("note.txt");
    std::fs::write(&note, "not a portfolio").expect("written");
    let as_recent = changed_by_a_newer_version().await;

    let from = |path: PathBuf| RestoreSource::File {
        path: path.to_string_lossy().into_owned(),
    };
    assert_eq!(
        start.restore(&from(note)).await,
        Err(BackupError::Unreadable)
    );
    assert_eq!(
        start.restore(&from(portfolio(as_recent.path()))).await,
        Err(BackupError::NewerVersion {
            version: Some(NEWER.to_string())
        })
    );
    let gone = RestoreSource::KeptCopy {
        id: "update/gone.db".to_string(),
    };
    assert_eq!(start.restore(&gone).await, Err(BackupError::CopyGone));

    assert_eq!(transactions(&portfolio(folder.path())).await, 5);
    assert!(put_aside(folder.path()).is_empty());
    assert_eq!(WayBack::in_folder(folder.path()).restored(), None);
}

// BAK-024, BAK-029 — the portfolio another program holds is not replaced, and nothing stays put
// aside for it.
#[tokio::test]
async fn bak_024_a_portfolio_in_use_is_not_replaced() {
    let folder = changed_by_a_newer_version().await;
    let start = going_back(folder.path());
    let offered = start.offered_copy().await.expect("read").expect("one");
    let mut other = connect(&portfolio(folder.path())).await;
    sqlx::query("SELECT COUNT(*) FROM transactions")
        .execute(&mut other)
        .await
        .expect("open elsewhere");

    let refused = start
        .restore(&RestoreSource::KeptCopy {
            id: offered.copy.id,
        })
        .await;

    assert_eq!(refused, Err(BackupError::NotReplaced));
    assert_eq!(transactions(&portfolio(folder.path())).await, 5);
    assert!(put_aside(folder.path()).is_empty());
}
