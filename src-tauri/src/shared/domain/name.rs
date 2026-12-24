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

/// What names sort by (ACC-007, ACC-051, PMV-033), as the window's lists do: the case ignored,
/// an accented letter with its plain one, `œ`, `æ`, `ß`, `ø`, `đ` and `ł` with the letters they
/// are written for, and after them when nothing else tells two names apart. No collation of a
/// language: a rarer letter comes after `z`, and punctuation in the order of its codes, unlike
/// in the window.
pub(crate) fn order_of(name: &str) -> (String, String) {
    let mut plain = String::with_capacity(name.len());
    for letter in folded(name).chars() {
        match letter {
            'œ' => plain.push_str("oe"),
            'æ' => plain.push_str("ae"),
            'ß' => plain.push_str("ss"),
            'ø' => plain.push('o'),
            'đ' => plain.push('d'),
            'ł' => plain.push('l'),
            other => plain.push(other),
        }
    }
    (plain, name.to_lowercase())
}

#[cfg(test)]
#[path = "name_tests.rs"]
mod tests;
