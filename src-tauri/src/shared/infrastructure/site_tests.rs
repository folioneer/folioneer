use super::*;

// UPD-046, #1032 — each page has one address per language: French, or else English.
#[test]
fn each_page_has_one_address_per_language() {
    for (page, in_french, expected) in [
        (DOWNLOAD_PAGE, true, "https://www.folioneer.com/fr/"),
        (DOWNLOAD_PAGE, false, "https://www.folioneer.com/en/"),
        (GUIDE, true, "https://www.folioneer.com/fr/guide.html"),
        (GUIDE, false, "https://www.folioneer.com/en/guide.html"),
    ] {
        assert_eq!(address(page, in_french), expected);
    }
}
