use super::*;

// UPD-043 — a version left stays left, and another is not.
#[test]
fn upd_043_a_version_left_is_kept() {
    let folder = tempfile::tempdir().expect("folder");
    let way_back = WayBack::in_folder(folder.path());
    assert!(!way_back.was_left("0.31.0"));

    way_back.leave("0.31.0").expect("kept");
    way_back.leave("0.31.0").expect("kept");

    let next_start = WayBack::in_folder(folder.path());
    assert!(next_start.was_left("0.31.0"));
    assert!(!next_start.was_left("0.32.0"));
}

// UPD-047 — a restore is kept until it is told; the versions left stay.
#[test]
fn upd_047_a_restore_is_kept_until_it_is_told() {
    let folder = tempfile::tempdir().expect("folder");
    let way_back = WayBack::in_folder(folder.path());
    way_back.leave("0.31.0").expect("kept");
    let restored = RestoredAtStart {
        copied_at: Some("2027-01-12T08:14:00+00:00".to_string()),
        left_by: Some("0.30.0".to_string()),
        version_left: Some("0.31.0".to_string()),
        version_reached: "0.30.0".to_string(),
    };

    way_back
        .keep_restored(Some(restored.clone()))
        .expect("kept");
    assert_eq!(way_back.restored(), Some(restored));

    way_back.keep_restored(None).expect("forgotten");
    assert_eq!(way_back.restored(), None);
    assert!(way_back.was_left("0.31.0"));
}

// A file that cannot be read stops nothing.
#[test]
fn a_damaged_file_holds_nothing() {
    let folder = tempfile::tempdir().expect("folder");
    std::fs::write(folder.path().join(FILE_NAME), "{").expect("written");
    let way_back = WayBack::in_folder(folder.path());

    assert_eq!(way_back.restored(), None);
    way_back.leave("0.31.0").expect("kept");
    assert!(way_back.was_left("0.31.0"));
}

// UPD-043, UPD-047 — the version that failed writes what an older one reads: a step the older one
// does not know loses the failure alone.
#[test]
fn upd_043_a_failure_of_a_later_version_leaves_the_rest_readable() {
    let folder = tempfile::tempdir().expect("folder");
    let written = r#"{"versions_left":["0.40.0"],
        "failed_update":{"version":"0.40.0","step":"NotKnownYet","error":"Other","put_back":true}}"#;
    std::fs::write(folder.path().join(FILE_NAME), written).expect("written");
    let way_back = WayBack::in_folder(folder.path());

    assert!(way_back.was_left("0.40.0"));
    assert_eq!(way_back.failed_update(), None);
}
