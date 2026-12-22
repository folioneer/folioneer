use super::*;
use crate::core::Database;

// BAK-012 — a backup is written into the folder picked, and no other.
#[test]
fn bak_012_only_the_folder_picked_is_written_into() {
    let picked = PickedPaths::default();
    picked.folder.keep("/media/key".into());
    assert_eq!(
        picked_folder(&picked, "/media/key"),
        Ok("/media/key".into())
    );
    assert_eq!(
        picked_folder(&picked, "/media"),
        Err(BackupError::FolderUnavailable)
    );
}

// BAK-020, BAK-030 — a restore reads the backup file picked or a copy kept, and no other file.
#[test]
fn bak_020_only_the_file_picked_or_a_copy_kept_is_read() {
    let file = |path: &str| RestoreSource::File { path: path.into() };
    let copy = RestoreSource::KeptCopy {
        id: "update/one".into(),
    };
    let picked = PickedPaths::default();
    assert_eq!(picked_or_kept(&picked, &copy), Ok(()));
    picked.backup.keep("/media/key/a.folioneer".into());
    let chosen = file("/media/key/a.folioneer");
    assert_eq!(picked_or_kept(&picked, &chosen), Ok(()));
    let other = file("/media/key/b.folioneer");
    assert_eq!(
        picked_or_kept(&picked, &other),
        Err(BackupError::Unreadable)
    );
}

// BAK-029 — before the portfolio opens too, the command reads no file until it is picked.
#[tokio::test]
async fn bak_029_a_refused_start_reads_only_the_file_picked() {
    let key = tempfile::tempdir().expect("a USB key");
    let saved = Database::new(key.path().to_path_buf())
        .await
        .expect("a portfolio");
    saved.pool.close().await;
    let computer = tempfile::tempdir().expect("folder");
    let app = tauri::test::mock_app();
    app.manage(PickedPaths::default());
    app.manage(Arc::new(RestoreAtStartUseCase::new(
        computer.path().to_path_buf(),
        env!("CARGO_PKG_VERSION"),
        None,
    )));
    let path = key.path().join("portfolio");
    let file = RestoreSource::File {
        path: path.to_string_lossy().into_owned(),
    };

    let refused = read_restore_at_start(app.state(), app.state(), file.clone()).await;
    assert_eq!(refused, Err(BackupError::Unreadable));

    app.state::<PickedPaths>().backup.keep(path);
    let read = read_restore_at_start(app.state(), app.state(), file).await;
    assert!(read.is_ok(), "{read:?}");
}
