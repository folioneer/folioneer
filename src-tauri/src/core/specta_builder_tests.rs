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

// #1220 — the debug app writes the bindings wherever it starts, as the E2E run starts it.
#[test]
fn the_bindings_are_written_in_a_folder_not_there_yet() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("src/bindings.ts");
    export_bindings(&create_specta_builder(), path.to_str().unwrap()).unwrap();
    assert!(path.exists());
}

// #1310 — the window calls the core through the committed file: a forgotten `just generate-types`
// fails here, even when the types still compile.
#[test]
fn the_committed_bindings_are_what_the_core_generates() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../src/bindings.ts");
    let committed = std::fs::read_to_string(path).unwrap();
    let generated = typescript_bindings(&create_specta_builder()).unwrap();
    // Not `assert_eq!`: two whole files would hide what to do.
    assert!(
        committed == generated,
        "src/bindings.ts is not what the core generates: run `just generate-types`"
    );
}
