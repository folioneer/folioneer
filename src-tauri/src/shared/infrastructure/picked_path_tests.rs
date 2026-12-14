use super::*;

// EXP-010, BAK-012, BAK-020 — the last path picked is the only one taken.
#[test]
fn only_the_last_path_picked_is_taken() {
    let picked = PickedPath::default();
    assert_eq!(picked.picked("/media/key"), None);

    let shown = picked.keep("/media/key".into());
    assert_eq!(picked.picked(&shown), Some("/media/key".into()));
    assert_eq!(picked.picked("/media/key/../other"), None);
    assert_eq!(picked.picked("/media"), None);

    picked.keep("/media/other".into());
    assert_eq!(picked.picked(&shown), None);
}

// BAK-020 — a folder picked to write into is no file picked to restore.
#[test]
fn a_folder_picked_is_no_backup_picked() {
    let paths = PickedPaths::default();
    paths.folder.keep("/media/key".into());
    assert_eq!(paths.backup.picked("/media/key"), None);
}

// EXP-010, BAK-012, BAK-020 — the picker's answer is a path, or nothing once it is closed.
#[tokio::test]
async fn the_picker_answers_a_path_or_nothing() {
    let path = answered(|answer| answer(Some(FilePath::Path("/media/key".into())))).await;
    assert_eq!(path, Some("/media/key".into()));
    assert_eq!(answered(|answer| answer(None)).await, None);
    assert_eq!(answered(drop).await, None);
    let elsewhere = tauri::Url::parse("https://example.com/a.folioneer").expect("an address");
    let no_path = answered(|answer| answer(Some(FilePath::Url(elsewhere)))).await;
    assert_eq!(no_path, None);
}
