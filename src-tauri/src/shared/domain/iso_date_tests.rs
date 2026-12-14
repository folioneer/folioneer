use super::*;

#[test]
fn a_date_is_read_only_as_the_application_writes_it() {
    assert_eq!(
        parse_iso_date("2026-04-06"),
        NaiveDate::from_ymd_opt(2026, 4, 6)
    );
    for badly_written in [
        "2026-4-6",
        "2026-04-6",
        "+2026-4-06",
        " 2026-04-06",
        "2026-02-30",
        "06/04/2026",
        "",
    ] {
        assert_eq!(parse_iso_date(badly_written), None, "{badly_written:?}");
    }
}
