use super::*;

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
    "CREATE TABLE kept (name TEXT); INSERT INTO kept VALUES ('history');",
);
const SECOND: (&str, &str) = ("2_second.sql", "CREATE TABLE added (name TEXT);");
const BROKEN: (&str, &str) = ("3_broken.sql", "INSERT INTO missing VALUES (1);");

fn copies_in(app_data_dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(app_data_dir.join(BACKUPS_DIRNAME)) else {
        return Vec::new();
    };
    entries.map(|entry| entry.expect("entry").path()).collect()
}

async fn table_exists(db: &Database, name: &str) -> bool {
    let (count,): (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?")
            .bind(name)
            .fetch_one(&db.pool)
            .await
            .expect("table query");
    count == 1
}

// UPD-032 — a new portfolio, and a launch with nothing to apply, copy nothing.
#[tokio::test]
async fn nothing_to_migrate_copies_nothing() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (_m, first) = migrator_of(&[FIRST]).await;
    Database::open_with(dir.path().to_path_buf(), &first)
        .await
        .expect("new")
        .pool
        .close()
        .await;
    Database::open_with(dir.path().to_path_buf(), &first)
        .await
        .expect("again")
        .pool
        .close()
        .await;
    assert!(copies_in(dir.path()).is_empty());
}

// UPD-032 — a migration to apply is preceded by a copy of the portfolio as it was.
#[tokio::test]
async fn a_migration_to_apply_is_preceded_by_a_copy() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (_m1, first) = migrator_of(&[FIRST]).await;
    Database::open_with(dir.path().to_path_buf(), &first)
        .await
        .expect("v1")
        .pool
        .close()
        .await;

    let (_m2, second) = migrator_of(&[FIRST, SECOND]).await;
    let db = Database::open_with(dir.path().to_path_buf(), &second)
        .await
        .expect("v2");
    assert!(table_exists(&db, "added").await);

    let copies = copies_in(dir.path());
    assert_eq!(copies.len(), 1);
    let copy_dir = tempfile::tempdir().expect("copy dir");
    fs::copy(&copies[0], copy_dir.path().join(DATABASE_FILENAME)).expect("copy");
    let copy = Database::open_read_only(copy_dir.path())
        .await
        .expect("open copy");
    assert!(table_exists(&copy, "kept").await);
    assert!(!table_exists(&copy, "added").await);
}

// UPD-034 — a failed migration puts the copy back: what the run had applied is gone,
// the history is there, and the error says where the copies are.
#[tokio::test]
async fn a_failed_migration_puts_the_portfolio_back() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (_m1, first) = migrator_of(&[FIRST]).await;
    Database::open_with(dir.path().to_path_buf(), &first)
        .await
        .expect("v1")
        .pool
        .close()
        .await;

    let (_m2, broken) = migrator_of(&[FIRST, SECOND, BROKEN]).await;
    let error = Database::open_with(dir.path().to_path_buf(), &broken)
        .await
        .err()
        .expect("the broken migration fails");
    let failure = MigrationFailure::from_error(&error);
    assert_eq!(
        failure.backups_dir.as_deref(),
        Some(dir.path().join(BACKUPS_DIRNAME).to_string_lossy().as_ref())
    );

    let db = Database::open_with(dir.path().to_path_buf(), &first)
        .await
        .expect("v1 again");
    assert!(table_exists(&db, "kept").await);
    assert!(!table_exists(&db, "added").await);
    let (name,): (String,) = sqlx::query_as("SELECT name FROM kept")
        .fetch_one(&db.pool)
        .await
        .expect("history");
    assert_eq!(name, "history");
}

// UPD-035 — a failure with no copy (a new portfolio) names no folder.
#[tokio::test]
async fn a_failure_without_a_copy_names_no_folder() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (_m, broken) = migrator_of(&[FIRST, BROKEN]).await;
    let error = Database::open_with(dir.path().to_path_buf(), &broken)
        .await
        .err()
        .expect("the broken migration fails");
    assert_eq!(MigrationFailure::from_error(&error).backups_dir, None);
}

// UPD-018 / UPD-032 — a copy that cannot be made stops the launch before any migration,
// and the failure names no folder.
#[tokio::test]
async fn no_migration_runs_when_the_copy_cannot_be_made() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (_m1, first) = migrator_of(&[FIRST]).await;
    Database::open_with(dir.path().to_path_buf(), &first)
        .await
        .expect("v1")
        .pool
        .close()
        .await;
    fs::write(dir.path().join(BACKUPS_DIRNAME), "").expect("a file where the folder goes");

    let (_m2, second) = migrator_of(&[FIRST, SECOND]).await;
    let error = Database::open_with(dir.path().to_path_buf(), &second)
        .await
        .err()
        .expect("no copy, no launch");
    assert_eq!(MigrationFailure::from_error(&error).backups_dir, None);

    fs::remove_file(dir.path().join(BACKUPS_DIRNAME)).expect("clear");
    let db = Database::open_with(dir.path().to_path_buf(), &first)
        .await
        .expect("v1 again");
    assert!(!table_exists(&db, "added").await, "nothing was migrated");
}

// UPD-033 — a copy that cannot be deleted is left; the older ones are still deleted.
#[test]
fn a_copy_that_cannot_be_deleted_leaves_the_others_pruned() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = |stamp: u32| {
        dir.path()
            .join(format!("{DATABASE_FILENAME}-2026102{stamp}T000000000Z"))
    };
    fs::create_dir(path(1)).expect("a copy that cannot be deleted as a file");
    for stamp in 2..=4 {
        fs::write(path(stamp), "").expect("copy");
    }

    prune_backups(dir.path(), 1, &path(4)).expect("prune");

    assert!(path(1).exists(), "the undeletable copy is left");
    assert!(
        !path(2).exists() && !path(3).exists(),
        "the others are deleted"
    );
    assert!(path(4).exists());
}

// UPD-033 — the copy just made is kept even when the clock went back.
#[test]
fn the_copy_just_made_is_never_pruned() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = |stamp: u32| {
        dir.path()
            .join(format!("{DATABASE_FILENAME}-2026102{stamp}T000000000Z"))
    };
    for stamp in 2..=3 {
        fs::write(path(stamp), "").expect("copy");
    }

    prune_backups(dir.path(), 1, &path(2)).expect("prune");

    assert!(path(2).exists(), "the copy just made is kept");
}

// UPD-033 — only the newest copies are kept.
#[test]
fn only_the_newest_copies_are_kept() {
    let dir = tempfile::tempdir().expect("temp dir");
    for stamp in 1..=7 {
        fs::write(
            dir.path()
                .join(format!("{DATABASE_FILENAME}-2026102{stamp}T000000000Z")),
            "",
        )
        .expect("copy");
    }
    fs::write(dir.path().join("notes.txt"), "").expect("other file");

    let newest = dir
        .path()
        .join(format!("{DATABASE_FILENAME}-20261027T000000000Z"));
    prune_backups(dir.path(), 5, &newest).expect("prune");

    let mut names: Vec<String> = fs::read_dir(dir.path())
        .expect("list")
        .map(|entry| {
            entry
                .expect("entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort();
    let expected: Vec<String> = std::iter::once("notes.txt".to_string())
        .chain((3..=7).map(|stamp| format!("{DATABASE_FILENAME}-2026102{stamp}T000000000Z")))
        .collect();
    assert_eq!(names, expected);
}
