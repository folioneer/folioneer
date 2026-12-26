use super::*;

/// The migrations written in `folder`, each named by its place.
async fn migrations(folder: &Path, statements: &[&str]) -> Migrator {
    for (place, statement) in statements.iter().enumerate() {
        std::fs::write(folder.join(format!("{}_step.sql", place + 1)), statement)
            .expect("migration");
    }
    Migrator::new(folder).await.expect("migrator")
}

const TABLES: &str = "CREATE TABLE accounts (id TEXT);
     CREATE TABLE assets (id TEXT);
     CREATE TABLE transactions (id TEXT, date TEXT);
     CREATE TABLE portfolio_settings (name TEXT, value TEXT);";

/// A backup of an older version, brought up to date by `last_step`.
async fn read_through(last_step: &str) -> Result<PortfolioSummary, CandidateRefused> {
    let folder = tempfile::tempdir().expect("folder");
    let backup = folder.path().join("backup");
    let (older, newer) = (folder.path().join("older"), folder.path().join("newer"));
    for made in [&older, &newer] {
        std::fs::create_dir(made).expect("folder");
    }
    let mut conn = SqliteConnectOptions::new()
        .filename(&backup)
        .create_if_missing(true)
        .connect()
        .await
        .expect("backup");
    migrations(&older, &[TABLES])
        .await
        .run_direct(None, &mut conn, false)
        .await
        .expect("an older portfolio");
    conn.close().await.expect("closed");

    let working = WorkingFolder::new(folder.path()).expect("working folder");
    let newer = migrations(&newer, &[TABLES, last_step]).await;
    Candidate::read(&backup, working, &newer)
        .await
        .map(|candidate| candidate.summary.clone())
}

// BAK-034 — a disk that fills while what is restored is brought up to date is not said to be
// what is restored; anything else that stops it is (BAK-022).
#[tokio::test]
async fn bak_034_no_room_to_bring_it_up_to_date_is_told_apart() {
    assert!(read_through("CREATE TABLE more (id TEXT);").await.is_ok());

    let full = read_through(
        "PRAGMA max_page_count = 1; CREATE TABLE more (id TEXT);
         INSERT INTO more VALUES (hex(randomblob(100000)));",
    )
    .await;
    assert!(
        matches!(full, Err(CandidateRefused::NotCopied(_))),
        "{full:?}"
    );

    let failed = read_through("INSERT INTO unknown VALUES (1);").await;
    assert!(
        matches!(failed, Err(CandidateRefused::Unreadable(_))),
        "{failed:?}"
    );
}
