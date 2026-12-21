use super::*;
use jiff::civil::date;

// TRX-020, MKT-022, FXR-022 — a date is read only as the application writes it.
#[test]
fn a_date_is_read_only_as_the_application_writes_it() {
    assert_eq!(parse_iso_date("2026-04-06"), Some(date(2026, 4, 6)));
    for badly_written in [
        "2026-4-6",
        "2026-04-6",
        "+2026-4-06",
        " 2026-04-06",
        "2026-02-30",
        "06/04/2026",
        "20260406",
        "2026-04-06T10:00:00",
        "",
    ] {
        assert_eq!(parse_iso_date(badly_written), None, "{badly_written:?}");
    }
}

// ADR-028 — a date is written as it is read back.
#[test]
fn a_date_is_written_as_it_is_read() {
    for text in ["2026-04-06", "1900-01-01", "2024-02-29"] {
        assert_eq!(parse_iso_date(text).map(iso_text).as_deref(), Some(text));
    }
}

// A date stored as typed until 0.28 is read as the day it names; text that names none is not.
#[test]
fn a_stored_date_is_read_as_the_day_it_names() {
    assert_eq!(stored_date("2026-4-6"), Some(date(2026, 4, 6)));
    assert_eq!(stored_date("2026-04-06"), Some(date(2026, 4, 6)));
    for none in ["2026-02-30", "soon", "2026-04-06-01", "2026-04", ""] {
        assert_eq!(stored_date(none), None, "{none:?}");
    }
}

// #1065 — the bridge to chrono's type keeps the day.
#[test]
fn the_bridge_to_chrono_keeps_the_day() {
    let day = date(2024, 2, 29);
    assert_eq!(
        to_chrono(day),
        chrono::NaiveDate::from_ymd_opt(2024, 2, 29).expect("a date")
    );
    assert_eq!(from_chrono(to_chrono(day)), day);
}

// A stored date is read only from digits: a sign or a space is no part of a date.
#[test]
fn a_stored_date_is_read_from_digits_only() {
    for text in ["2026-+4-+6", "+2026-04-06", "2026- 4-06", "2026--06"] {
        assert_eq!(stored_date(text), None, "{text}");
    }
    assert_eq!(stored_date("2026-4-6"), Some(day("2026-04-06")));
}
