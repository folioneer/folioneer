//! How two names a user typed are told apart and ordered — accounts, profiles and categories.

/// Whether two names are one name: the case is ignored for every letter, an accented one
/// included ("épargne" is "ÉPARGNE"). SQLite's `LOWER()` folds ASCII letters only, so a
/// uniqueness check compares here, not in a query (ACC-003, PFL-020, CAT-001).
pub fn same_name(one: &str, other: &str) -> bool {
    one.to_lowercase() == other.to_lowercase()
}

/// A text compared case and accents ignored (IMP-024, IMP-032): trimmed, lower case, every
/// accent of a Latin letter dropped.
pub(crate) fn folded(text: &str) -> String {
    use unicode_normalization::char::is_combining_mark;
    use unicode_normalization::UnicodeNormalization;

    text.trim()
        .nfd()
        .filter(|character| !is_combining_mark(*character))
        .flat_map(char::to_lowercase)
        .collect()
}

/// What names sort by (PMV-033, ACC-007): the case ignored, an accented letter with its plain
/// one and after it when nothing else tells two names apart. No collation of a language: `œ`
/// and `ø` come after `z`, and punctuation in the order of its codes, unlike in the window.
pub(crate) fn order_of(name: &str) -> (String, String) {
    (folded(name), name.to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::same_name;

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
}
