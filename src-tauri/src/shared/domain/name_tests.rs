//! How two names are told apart and ordered.

use super::{order_of, same_name};

#[test]
fn the_case_is_ignored_for_every_letter() {
    assert!(same_name("Épargne", "éPARGNE"));
    assert!(same_name("Alpha", "ALPHA"));
    assert!(!same_name("Epargne", "Épargne"));
}

// ACC-003 — compared letter by letter as typed.
#[test]
fn two_letters_for_one_and_a_combining_accent_are_other_names() {
    assert!(!same_name("Straße", "STRASSE"));
    assert!(!same_name("\u{c9}pargne", "E\u{301}pargne"));
}

// ACC-007 / #1384 — the order the window's `localeCompare` gives these same names.
#[test]
fn acc_007_names_sort_as_in_the_window() {
    let in_order = [
        "Ad", "Æther", "Af", "Đa", "Dz", "epargne", "Épargne", "Factory", "Ła", "Lz", "Odin",
        "Oeuvres", "Œuvres", "Ofis", "Ost", "Øst", "Strasse", "Straße", "Strat", "zurich",
    ];
    let mut names = in_order;
    names.reverse();
    names.sort_by_cached_key(|name| order_of(name));
    assert_eq!(names, in_order);
}
