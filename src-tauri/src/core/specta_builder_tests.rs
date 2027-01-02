use super::*;

// #1220 — the builder keeps its constants in no order: each new one may give another.
#[test]
fn the_bindings_are_the_same_at_every_run() {
    let first = typescript_bindings(&create_specta_builder()).unwrap();
    for _ in 0..20 {
        let again = typescript_bindings(&create_specta_builder()).unwrap();
        assert!(first == again, "two runs wrote two different files");
    }
}

// The debug app is started from the repository's root as well as from `src-tauri`.
#[test]
fn the_bindings_path_does_not_depend_on_the_folder_of_launch() {
    let path = bindings_path();
    assert!(path.is_absolute(), "{} depends on it", path.display());
    let repository = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let expected = repository.canonicalize().unwrap().join("src/bindings.ts");
    let written = path.canonicalize().unwrap();
    assert_eq!(written, expected);
}

#[test]
fn the_export_at_start_is_skipped_when_the_folder_is_gone() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("src/bindings.ts");

    export_bindings_at_start(&create_specta_builder(), &path).unwrap();
    assert!(!root.path().join("src").exists());
}

#[test]
fn exporting_into_a_folder_that_is_gone_fails_naming_the_path() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("src/bindings.ts");

    let error = export_bindings(&create_specta_builder(), &path).unwrap_err();
    let named = path.to_str().unwrap();
    assert!(error.to_string().contains(named));
    assert!(!root.path().join("src").exists());
}

#[test]
fn the_bindings_are_written_when_the_app_starts() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("bindings.ts");
    export_bindings_at_start(&create_specta_builder(), &path).unwrap();
    assert!(path.exists());
}

// #1310 — the window calls the core through the committed file: a forgotten `just generate-types`
// fails here, even when the types still compile.
#[test]
fn the_committed_bindings_are_what_the_core_generates() {
    let committed = std::fs::read_to_string(bindings_path()).unwrap();
    let generated = typescript_bindings(&create_specta_builder()).unwrap();
    // Not `assert_eq!`: two whole files would hide what to do.
    assert!(
        committed == generated,
        "src/bindings.ts is not what the core generates: run `just generate-types`"
    );
}
