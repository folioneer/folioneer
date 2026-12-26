use super::*;
use sqlx::Connection;

fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(folder)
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
    names
}

fn folder_of(files: &[&str]) -> tempfile::TempDir {
    let folder = tempfile::tempdir().expect("temp dir");
    for file in files {
        fs::write(folder.path().join(file), "").expect("file");
    }
    folder
}

// UPD-033 — the latest copy of a version stands for it, and a file that is no copy is left.
#[test]
fn upd_033_the_latest_copy_of_each_of_two_versions_is_kept() {
    let folder = folder_of(&[
        "notes.txt",
        "portfolio-0.28.0-20261001T000000000Z",
        "portfolio-0.29.0-20261002T000000000Z",
        "portfolio-0.29.0-20261003T000000000Z",
        "portfolio-1.0.0-alpha-1-20261004T000000000Z",
        "portfolio-of-mine",
    ]);
    let current = folder
        .path()
        .join("portfolio-1.0.0-alpha-1-20261004T000000000Z");

    keep_latest_copies(folder.path(), &current, false).expect("keep");

    assert_eq!(
        names(folder.path()),
        [
            "notes.txt",
            "portfolio-0.29.0-20261003T000000000Z",
            "portfolio-1.0.0-alpha-1-20261004T000000000Z",
            "portfolio-of-mine",
        ]
    );
}

// UPD-033 — unnamed and unknown copies are one version.
#[test]
fn upd_033_an_unknown_version_counts_as_one() {
    let folder = folder_of(&[
        "portfolio-20261001T000000000Z",
        "portfolio-0.28.0-20261002T000000000Z",
        "portfolio-unknown-20261003T000000000Z",
    ]);
    let current = folder.path().join("portfolio-unknown-20261003T000000000Z");

    keep_latest_copies(folder.path(), &current, false).expect("keep");

    assert_eq!(
        names(folder.path()),
        [
            "portfolio-0.28.0-20261002T000000000Z",
            "portfolio-unknown-20261003T000000000Z",
        ]
    );
}

// UPD-033 — the copy just made is kept even when the clock went back.
#[test]
fn upd_033_the_copy_just_made_is_never_deleted() {
    let folder = folder_of(&[
        "portfolio-0.28.0-20261001T000000000Z",
        "portfolio-0.29.0-20261003T000000000Z",
        "portfolio-0.30.0-20261004T000000000Z",
        "portfolio-0.28.0-20261002T000000000Z",
    ]);
    let current = folder.path().join("portfolio-0.28.0-20261001T000000000Z");

    keep_latest_copies(folder.path(), &current, false).expect("keep");

    assert_eq!(
        names(folder.path()),
        [
            "portfolio-0.28.0-20261001T000000000Z",
            "portfolio-0.30.0-20261004T000000000Z",
        ]
    );
}

// UPD-033 — a copy that cannot be deleted is left; the older ones are still deleted.
#[test]
fn upd_033_a_copy_that_cannot_be_deleted_is_left() {
    let folder = folder_of(&[
        "portfolio-0.27.0-20261001T000000000Z",
        "portfolio-0.29.0-20261003T000000000Z",
        "portfolio-0.30.0-20261004T000000000Z",
    ]);
    let stuck = "portfolio-0.28.0-20261002T000000000Z";
    fs::create_dir(folder.path().join(stuck)).expect("a folder is not deleted as a file");
    let current = folder.path().join("portfolio-0.30.0-20261004T000000000Z");

    keep_latest_copies(folder.path(), &current, false).expect("keep");

    assert_eq!(
        names(folder.path()),
        [
            stuck,
            "portfolio-0.29.0-20261003T000000000Z",
            "portfolio-0.30.0-20261004T000000000Z",
        ]
    );
}

// UPD-039 — going back deletes only the older copies of the version just copied.
#[test]
fn upd_039_going_back_keeps_the_other_versions() {
    let folder = folder_of(&[
        "portfolio-0.28.0-20261001T000000000Z",
        "portfolio-0.29.0-20261002T000000000Z",
        "portfolio-0.31.0-20261003T000000000Z",
        "portfolio-0.31.0-20261004T000000000Z",
    ]);
    let current = folder.path().join("portfolio-0.31.0-20261004T000000000Z");

    keep_latest_copies(folder.path(), &current, true).expect("keep");

    assert_eq!(
        names(folder.path()),
        [
            "portfolio-0.28.0-20261001T000000000Z",
            "portfolio-0.29.0-20261002T000000000Z",
            "portfolio-0.31.0-20261004T000000000Z",
        ]
    );
}

// UPD-039 — 0.9.0 is older than 0.10.0, and no version is older than an unknown one.
#[test]
fn upd_039_versions_are_compared_by_their_numbers() {
    assert!(is_older("0.9.0", Some("0.10.0")));
    assert!(is_older("1.0.0-alpha.1", Some("1.0.0")));
    assert!(!is_older("0.10.0", Some("0.9.0")));
    assert!(!is_older("0.10.0", None));
}

// UPD-032 (#1218) — a copy the computer stopped in is deleted by the next one, whichever came of
// it; one another process may still be writing is left, and so is a file that is no copy.
#[tokio::test]
async fn upd_032_the_next_copy_deletes_the_one_a_crash_cut_short() {
    let folder = folder_of(&[
        "portfolio-20261001T000000000Z.partial",
        "portfolio-20261001T000000000Z.partial-journal",
        "portfolio-of-mine.partial",
    ]);
    let started = chrono::Utc::now().format(STAMP_FORMAT);
    let being_written = format!("portfolio-{started}.partial");
    fs::write(folder.path().join(&being_written), "").expect("file");
    let portfolio = tempfile::NamedTempFile::new().expect("portfolio");
    let options = sqlx::sqlite::SqliteConnectOptions::new().filename(portfolio.path());
    let mut conn = SqliteConnection::connect_with(&options)
        .await
        .expect("open");
    sqlx::query("CREATE TABLE accounts (id TEXT)")
        .execute(&mut conn)
        .await
        .expect("something to copy");

    let copy = write_copy(&mut conn, folder.path(), Some("0.30.0"))
        .await
        .expect("copy");

    let copy = copy.file_name().expect("name").to_string_lossy();
    assert_eq!(
        names(folder.path()),
        [copy.as_ref(), &being_written, "portfolio-of-mine.partial"]
    );
}
