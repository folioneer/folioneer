use std::path::Path;

use super::*;
use crate::core::StartFailure;

// TODO-040 — `just dev --reset-db` sets the variable; a debug build obeys it.
#[test]
fn a_debug_build_obeys_the_reset_variable() {
    assert!(reset_requested(true, Some("true")));
    assert!(reset_requested(true, Some("TRUE")));
    assert!(reset_requested(true, Some("1")));
    assert!(!reset_requested(true, Some("false")));
    assert!(!reset_requested(true, None));
}

// TODO-040 — a release binary ignores the variable, whatever it holds.
#[test]
fn a_release_build_ignores_the_reset_variable() {
    assert!(!reset_requested(false, Some("true")));
    assert!(!reset_requested(false, Some("1")));
}

// SPF-023 — the OS-scheduled headless run and the interactive app share
// this database as two processes; WAL is the config that makes their
// interleaved reads/writes safe. Locks the pragma in so a connect-options
// change can't silently drop it.
#[tokio::test]
async fn database_opens_in_wal_journal_mode() {
    let dir = tempfile::tempdir().expect("temp dir");
    let db = Database::new(dir.path().to_path_buf())
        .await
        .expect("database");
    let row: (String,) = sqlx::query_as("PRAGMA journal_mode")
        .fetch_one(&db.pool)
        .await
        .expect("pragma query");
    assert_eq!(row.0.to_lowercase(), "wal");
}

/// A migrator over `migrations` (file name, SQL), written into a fresh folder.
async fn migrator_of(migrations: &[(&str, &str)]) -> (tempfile::TempDir, Migrator) {
    let dir = tempfile::tempdir().expect("migrations dir");
    for (name, sql) in migrations {
        fs::write(dir.path().join(name), sql).expect("write migration");
    }
    let migrator = Migrator::new(dir.path()).await.expect("migrator");
    (dir, migrator)
}

const FIRST: (&str, &str) = (
    "1_first.sql",
    "CREATE TABLE kept (name TEXT); INSERT INTO kept VALUES ('history');
     CREATE TABLE portfolio_settings (name TEXT PRIMARY KEY, value TEXT NOT NULL);",
);
const SECOND: (&str, &str) = ("2_second.sql", "CREATE TABLE added (name TEXT);");
const BROKEN: (&str, &str) = ("3_broken.sql", "INSERT INTO missing VALUES (1);");

/// A launch of `version`, which brings `migrations`: what it answers, the portfolio closed.
async fn launch(folder: &Path, version: &str, migrations: &[(&str, &str)]) -> anyhow::Result<()> {
    let (_migrations, migrator) = migrator_of(migrations).await;
    let opened = Database::open_with(folder.to_path_buf(), &migrator, version).await?;
    opened.pool.close().await;
    Ok(())
}

/// The portfolio of `folder`, changed as the user or a fault would.
async fn write(folder: &Path, sql: &'static str) {
    let mut conn = SqliteConnectOptions::new()
        .filename(folder.join(DATABASE_FILENAME))
        .connect()
        .await
        .expect("open");
    sqlx::raw_sql(sql).execute(&mut conn).await.expect("write");
    conn.close().await.expect("close");
}

/// What the portfolio file `path` holds: its `kept` rows, and whether `added` is there.
async fn read(path: &Path) -> (Vec<String>, bool) {
    let mut conn = SqliteConnectOptions::new()
        .filename(path)
        .read_only(true)
        .connect()
        .await
        .expect("open");
    let kept = sqlx::query_scalar("SELECT name FROM kept ORDER BY rowid")
        .fetch_all(&mut conn)
        .await
        .expect("kept");
    let added: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sqlite_master WHERE name = 'added'")
        .fetch_one(&mut conn)
        .await
        .expect("tables");
    (kept, added == 1)
}

fn portfolio(folder: &Path) -> PathBuf {
    folder.join(DATABASE_FILENAME)
}

/// The copies beside the portfolio, by the version their name says.
fn copies(folder: &Path) -> Vec<(String, PathBuf)> {
    let Ok(entries) = fs::read_dir(folder.join(COPIES_DIRNAME)) else {
        return Vec::new();
    };
    let mut copies: Vec<(String, PathBuf)> = entries
        .map(|entry| entry.expect("entry").path())
        .map(|path| {
            let name = path.file_name().expect("name").to_string_lossy();
            let version = name
                .strip_prefix("portfolio-")
                .and_then(|rest| rest.rsplit_once('-'))
                .map_or_else(|| name.to_string(), |(version, _)| version.to_string());
            (version, path)
        })
        .collect();
    copies.sort();
    copies
}

fn versions(folder: &Path) -> Vec<String> {
    copies(folder)
        .into_iter()
        .map(|(version, _)| version)
        .collect()
}

/// A file where the copies' folder goes: no copy can be made.
fn leave_no_room(folder: &Path) {
    let _ = fs::remove_dir_all(folder.join(COPIES_DIRNAME));
    fs::write(folder.join(COPIES_DIRNAME), "").expect("a file where the folder goes");
}

// UPD-032, UPD-037 — a new portfolio, and a launch of the version that last opened it, copy nothing.
#[tokio::test]
async fn upd_032_a_new_portfolio_and_the_same_version_copy_nothing() {
    let dir = tempfile::tempdir().expect("temp dir");
    launch(dir.path(), "0.30.0", &[FIRST]).await.expect("new");
    launch(dir.path(), "0.30.0", &[FIRST]).await.expect("again");
    assert!(versions(dir.path()).is_empty());
}

// UPD-032 — the copy holds the portfolio as it was before the migration.
#[tokio::test]
async fn upd_032_a_migration_is_preceded_by_a_copy() {
    let dir = tempfile::tempdir().expect("temp dir");
    launch(dir.path(), "0.29.0", &[FIRST])
        .await
        .expect("0.29.0");
    launch(dir.path(), "0.30.0", &[FIRST, SECOND])
        .await
        .expect("0.30.0");

    assert!(
        read(&portfolio(dir.path())).await.1,
        "the portfolio is migrated"
    );
    let copies = copies(dir.path());
    assert_eq!(copies.len(), 1);
    assert_eq!(
        read(&copies[0].1).await,
        (vec!["history".to_string()], false)
    );
}

#[tokio::test]
async fn upd_s5_the_copies_of_the_two_versions_before_are_kept() {
    let dir = tempfile::tempdir().expect("temp dir");
    for version in ["0.28.0", "0.29.0", "0.30.0", "0.31.0"] {
        launch(dir.path(), version, &[FIRST]).await.expect(version);
    }
    assert_eq!(versions(dir.path()), ["0.29.0", "0.30.0"]);
}

// UPD-S6, UPD-034 — each failed launch puts the portfolio back and names the folder.
#[tokio::test]
async fn upd_s6_a_faulty_version_started_again_pushes_out_no_other_copy() {
    let dir = tempfile::tempdir().expect("temp dir");
    launch(dir.path(), "0.28.0", &[FIRST])
        .await
        .expect("0.28.0");
    launch(dir.path(), "0.29.0", &[FIRST])
        .await
        .expect("0.29.0");

    for _ in 0..5 {
        let error = launch(dir.path(), "0.30.0", &[FIRST, SECOND, BROKEN])
            .await
            .expect_err("the broken migration fails");
        let StartFailure::PutBack { backups_dir, .. } = StartFailure::from_error(&error) else {
            panic!("{error:#}");
        };
        assert_eq!(Path::new(&backups_dir), dir.path().join(COPIES_DIRNAME));
    }

    assert_eq!(
        read(&portfolio(dir.path())).await,
        (vec!["history".to_string()], false)
    );
    assert_eq!(versions(dir.path()), ["0.28.0", "0.29.0"]);
}

// UPD-S14, UPD-043, UPD-045, UPD-047 — the failure names the version to go back to; the one that
// failed is left, and its failure is kept for the other to tell, until it opens the portfolio.
#[tokio::test]
async fn upd_s14_a_failed_update_is_kept_for_the_version_before() {
    let dir = tempfile::tempdir().expect("temp dir");
    let way_back = WayBack::in_folder(dir.path());
    launch(dir.path(), "0.30.0", &[FIRST])
        .await
        .expect("0.30.0");

    let error = launch(dir.path(), "0.31.0", &[FIRST, SECOND, BROKEN])
        .await
        .expect_err("the broken migration fails");

    assert!(matches!(
        StartFailure::from_error(&error),
        StartFailure::PutBack { version: Some(version), .. } if version == "0.30.0"
    ));
    let failed = FailedUpdate {
        from: Some("0.30.0".to_string()),
        version: "0.31.0".to_string(),
        step: UpdateStep::Migration,
        error: "MigrationFailed".to_string(),
        put_back: true,
    };
    assert_eq!(way_back.failed_update(), Some(failed.clone()));
    assert!(way_back.was_left("0.31.0"));

    launch(dir.path(), "0.30.0", &[FIRST])
        .await
        .expect("as it was");
    assert_eq!(way_back.failed_update(), Some(failed));

    launch(dir.path(), "0.31.0", &[FIRST, SECOND])
        .await
        .expect("no longer broken");
    assert_eq!(way_back.failed_update(), None);
}

// UPD-S13 — refused by the older version, the portfolio opens in the newer one as it left it.
#[tokio::test]
async fn upd_s13_the_newer_version_opens_again_what_it_recorded() {
    let dir = tempfile::tempdir().expect("temp dir");
    launch(dir.path(), "0.30.0", &[FIRST])
        .await
        .expect("0.30.0");
    launch(dir.path(), "0.31.0", &[FIRST, SECOND])
        .await
        .expect("0.31.0");
    write(dir.path(), "INSERT INTO kept VALUES ('since');").await;

    let error = launch(dir.path(), "0.30.0", &[FIRST])
        .await
        .expect_err("too recent");
    assert!(matches!(
        StartFailure::from_error(&error),
        StartFailure::TooRecent { version: Some(version), .. } if version == "0.31.0"
    ));

    launch(dir.path(), "0.31.0", &[FIRST, SECOND])
        .await
        .expect("0.31.0 again");
    assert_eq!(
        read(&portfolio(dir.path())).await,
        (vec!["history".to_string(), "since".to_string()], true)
    );
}

// UPD-S7 — up to the copies: putting one back from the window is #508's.
#[tokio::test]
async fn upd_s7_a_version_that_leaves_the_data_as_it_was_is_preceded_by_a_copy() {
    let dir = tempfile::tempdir().expect("temp dir");
    launch(dir.path(), "0.30.0", &[FIRST])
        .await
        .expect("0.30.0");
    launch(dir.path(), "0.30.1", &[FIRST])
        .await
        .expect("0.30.1");
    write(dir.path(), "INSERT INTO kept VALUES ('wrong');").await;
    launch(dir.path(), "0.30.2", &[FIRST])
        .await
        .expect("0.30.2");

    let copies = copies(dir.path());
    assert_eq!(versions(dir.path()), ["0.30.0", "0.30.1"]);
    assert_eq!(read(&copies[0].1).await.0, ["history"]);
    assert_eq!(read(&copies[1].1).await.0, ["history", "wrong"]);
}

#[tokio::test]
async fn upd_s8_the_first_update_leaves_one_copy_of_an_unknown_version() {
    let dir = tempfile::tempdir().expect("temp dir");
    launch(dir.path(), "0.28.0", &[FIRST])
        .await
        .expect("0.28.0");
    write(dir.path(), "DELETE FROM portfolio_settings;").await;
    let backups = dir.path().join(COPIES_DIRNAME);
    fs::create_dir(&backups).expect("folder");
    for day in 1..=5 {
        fs::write(
            backups.join(format!("portfolio-2026110{day}T000000000Z")),
            "",
        )
        .expect("old copy");
    }

    launch(dir.path(), "0.29.0", &[FIRST, SECOND])
        .await
        .expect("0.29.0");

    let copies = copies(dir.path());
    assert_eq!(versions(dir.path()), ["unknown"]);
    assert_eq!(
        read(&copies[0].1).await,
        (vec!["history".to_string()], false)
    );
}

#[tokio::test]
async fn upd_s9_going_back_to_an_older_version_deletes_no_other_copy() {
    let dir = tempfile::tempdir().expect("temp dir");
    launch(dir.path(), "0.29.0", &[FIRST])
        .await
        .expect("0.29.0");
    launch(dir.path(), "0.30.0", &[FIRST])
        .await
        .expect("0.30.0");
    launch(dir.path(), "0.31.0", &[FIRST, SECOND])
        .await
        .expect("0.31.0");

    for _ in 0..2 {
        let error = launch(dir.path(), "0.29.0", &[FIRST])
            .await
            .expect_err("0.29.0 cannot read 0.31.0's data");
        // UPD-040 — the failure names the version that changed it.
        assert_eq!(
            StartFailure::from_error(&error),
            StartFailure::TooRecent {
                running: env!("CARGO_PKG_VERSION").to_string(),
                version: Some("0.31.0".to_string()),
            }
        );
    }

    assert_eq!(
        read(&portfolio(dir.path())).await,
        (vec!["history".to_string()], true)
    );
    assert_eq!(versions(dir.path()), ["0.29.0", "0.30.0", "0.31.0"]);
}

#[tokio::test]
async fn upd_s10_with_no_room_for_the_copy_an_unchanged_portfolio_opens() {
    let dir = tempfile::tempdir().expect("temp dir");
    launch(dir.path(), "0.29.0", &[FIRST])
        .await
        .expect("0.29.0");
    leave_no_room(dir.path());

    launch(dir.path(), "0.30.0", &[FIRST])
        .await
        .expect("0.30.0 opens");

    assert_eq!(read(&portfolio(dir.path())).await.0, ["history"]);
    assert!(versions(dir.path()).is_empty());
}

// UPD-S11, UPD-018 — the failure names no folder: nothing was put back.
#[tokio::test]
async fn upd_s11_with_no_room_for_the_copy_no_migration_runs() {
    let dir = tempfile::tempdir().expect("temp dir");
    launch(dir.path(), "0.29.0", &[FIRST])
        .await
        .expect("0.29.0");
    leave_no_room(dir.path());

    let error = launch(dir.path(), "0.30.0", &[FIRST, SECOND])
        .await
        .expect_err("no copy, no launch");
    // REP-018 — the copy is the step that failed, and the version left is known.
    let StartFailure::NotOpened {
        version,
        step,
        error,
        ..
    } = StartFailure::from_error(&error)
    else {
        panic!("{error:#}");
    };
    assert_eq!(version.as_deref(), Some("0.29.0"));
    assert_eq!(step, UpdateStep::Copy);
    assert!(!error.contains(' ') && error != "Other", "{error}");
    assert_eq!(
        read(&portfolio(dir.path())).await,
        (vec!["history".to_string()], false)
    );

    fs::remove_file(dir.path().join(COPIES_DIRNAME)).expect("room again");
    launch(dir.path(), "0.30.0", &[FIRST, SECOND])
        .await
        .expect("0.30.0 opens");
    assert!(read(&portfolio(dir.path())).await.1);
    assert_eq!(versions(dir.path()), ["0.29.0"]);
}

// UPD-034, UPD-048 — a copy that cannot be put back stays in its folder; the failure names no
// folder and still says what the migration failed on. It is kept all the same (UPD-043, UPD-047).
#[tokio::test]
async fn upd_034_a_copy_that_cannot_be_put_back_stays() {
    let dir = tempfile::tempdir().expect("temp dir");
    launch(dir.path(), "0.29.0", &[FIRST])
        .await
        .expect("0.29.0");
    fs::create_dir(dir.path().join("portfolio.restoring")).expect("in the way of the put-back");

    let error = launch(dir.path(), "0.30.0", &[FIRST, SECOND, BROKEN])
        .await
        .expect_err("the broken migration fails");

    let StartFailure::NotOpened {
        version,
        step,
        error,
        detail,
        ..
    } = StartFailure::from_error(&error)
    else {
        panic!("{error:#}");
    };
    assert!(detail.contains("missing"), "{detail}");
    // REP-018 — the report tells the migration's failure, not the put-back's.
    assert_eq!(version.as_deref(), Some("0.29.0"));
    assert_eq!(
        (step, error.as_str()),
        (UpdateStep::Migration, "MigrationFailed")
    );
    assert_eq!(versions(dir.path()), ["0.29.0"]);
    let way_back = WayBack::in_folder(dir.path());
    assert!(way_back.was_left("0.30.0"));
    assert!(way_back
        .failed_update()
        .is_some_and(|failed| !failed.put_back));
}

// UPD-048 — a portfolio that is not one is not opened, and stays as it is.
#[tokio::test]
async fn upd_048_a_damaged_portfolio_is_left_as_it_is() {
    let dir = tempfile::tempdir().expect("temp dir");
    let damaged = "not a database, long enough to hold a header".repeat(20);
    fs::write(portfolio(dir.path()), &damaged).expect("written");

    let error = launch(dir.path(), "0.30.0", &[FIRST])
        .await
        .expect_err("not a portfolio");

    // REP-S15 — the opening failed; the kind is the database's code, without a sentence.
    let StartFailure::NotOpened { step, error, .. } = StartFailure::from_error(&error) else {
        panic!("{error:#}");
    };
    assert_eq!(
        (step, error.as_str()),
        (UpdateStep::Opening, "DatabaseError 26")
    );
    let left = fs::read(portfolio(dir.path())).expect("read");
    assert_eq!(left, damaged.as_bytes());
}

// UPD-039, UPD-040 — too recent from a version unknown: no copy is deleted, the one of the
// running version first.
#[tokio::test]
async fn upd_039_a_portfolio_too_recent_deletes_no_copy_whatever_its_version() {
    let dir = tempfile::tempdir().expect("temp dir");
    for version in ["0.29.0", "0.30.0"] {
        launch(dir.path(), version, &[FIRST]).await.expect("opens");
    }
    launch(dir.path(), "0.31.0", &[FIRST, SECOND])
        .await
        .expect("0.31.0");
    write(
        dir.path(),
        "DELETE FROM portfolio_settings WHERE name = 'last_opened_by';",
    )
    .await;

    launch(dir.path(), "0.29.0", &[FIRST])
        .await
        .expect_err("0.29.0 cannot read 0.31.0's data");

    assert_eq!(versions(dir.path()), ["0.29.0", "0.30.0", "unknown"]);
}

// UPD-037 — a portfolio older than its settings table has an unknown version.
#[tokio::test]
async fn upd_037_a_portfolio_without_settings_has_an_unknown_version() {
    let dir = tempfile::tempdir().expect("temp dir");
    launch(dir.path(), "0.28.0", &[FIRST])
        .await
        .expect("0.28.0");
    write(dir.path(), "DROP TABLE portfolio_settings;").await;

    launch(dir.path(), "0.29.0", &[FIRST, SECOND])
        .await
        .expect("0.29.0 opens");

    assert_eq!(versions(dir.path()), ["unknown"]);
}

// UPD-018 — a failure with no copy (a new portfolio) names no folder.
#[tokio::test]
async fn upd_018_a_failure_without_a_copy_names_no_folder() {
    let dir = tempfile::tempdir().expect("temp dir");
    let error = launch(dir.path(), "0.30.0", &[FIRST, BROKEN])
        .await
        .expect_err("the broken migration fails");
    assert!(matches!(
        StartFailure::from_error(&error),
        StartFailure::NotOpened { .. }
    ));
}

// UPD-040 — with no room for the copy either, a portfolio too recent is named as such.
#[tokio::test]
async fn upd_040_a_copy_that_cannot_be_made_changes_no_answer() {
    let dir = tempfile::tempdir().expect("temp dir");
    launch(dir.path(), "0.31.0", &[FIRST, SECOND])
        .await
        .expect("0.31.0");
    leave_no_room(dir.path());

    let error = launch(dir.path(), "0.30.0", &[FIRST])
        .await
        .expect_err("0.30.0 cannot read 0.31.0's data");

    assert!(matches!(
        StartFailure::from_error(&error),
        StartFailure::TooRecent { version: Some(version), .. } if version == "0.31.0"
    ));
    assert!(read(&portfolio(dir.path())).await.1);
}

// UPD-S18, UPD-043 — an older version opens a portfolio whose data kept its form, and the newer
// one is left; a newer version starting leaves none.
#[tokio::test]
async fn upd_s18_going_back_leaves_the_newer_version() {
    let dir = tempfile::tempdir().expect("temp dir");
    let left = |version: &str| WayBack::in_folder(dir.path()).was_left(version);
    for version in ["0.30.0", "0.30.1"] {
        launch(dir.path(), version, &[FIRST]).await.expect("opens");
    }
    assert!(!left("0.30.0") && !left("0.30.1"));

    launch(dir.path(), "0.30.0", &[FIRST])
        .await
        .expect("opens at once");

    assert_eq!(read(&portfolio(dir.path())).await.0, ["history"]);
    assert!(left("0.30.1") && !left("0.30.0"));
}
