use super::*;

// EXP-010 — an export is written into the folder picked, and no other.
#[test]
fn exp_010_only_the_folder_picked_is_written_into() {
    let picked = PickedPaths::default();
    picked.folder.keep("/home/ana/exports".into());
    assert_eq!(
        picked_folder(&picked, "/home/ana/exports"),
        Ok("/home/ana/exports".into())
    );
    assert_eq!(
        picked_folder(&picked, "/home/ana"),
        Err(DataExportError::FolderUnavailable)
    );
}
