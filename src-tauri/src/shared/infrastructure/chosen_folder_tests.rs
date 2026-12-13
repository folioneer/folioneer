use super::*;

// EXP-014 — never over what is there: the first free " (n)".
#[test]
fn a_taken_name_takes_the_first_free_number() {
    let taken = [
        "folioneer-export-2026-11-07.json",
        "folioneer-export-2026-11-07 (2).json",
    ];
    let free = free_name("folioneer-export-2026-11-07", Some("json"), |name| {
        taken.contains(&name)
    });
    assert_eq!(free, "folioneer-export-2026-11-07 (3).json");
    assert_eq!(
        free_name("folioneer-export-2026-11-07", None, |_| false),
        "folioneer-export-2026-11-07"
    );
}
