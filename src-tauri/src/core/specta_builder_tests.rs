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
