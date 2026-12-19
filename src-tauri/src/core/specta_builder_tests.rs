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
