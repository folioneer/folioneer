use super::*;

// TRX-020, FSD-021, DIV-021, FEE-021, TRF-011, TDI-012, FEE-032 — a date from outside is
// refused as it enters, before anything is read, unless it is a calendar date written
// `YYYY-MM-DD`: a transaction's, a schedule's, an as-of date's.
#[test]
fn a_date_that_is_none_is_refused_as_it_enters() {
    assert!(matches!(date_entered("2026-04-06"), Ok(date) if date == civil::date(2026, 4, 6)));
    for none in ["soon", "2026-4-6", "2026-02-30", ""] {
        assert!(
            matches!(date_entered(none), Err(AccountError::InvalidDate)),
            "{none:?}"
        );
    }
}

// TRX-020 — the first of January 1900 is the oldest date accepted.
#[test]
fn the_first_of_january_1900_is_the_oldest_date_accepted() {
    assert!(Transaction::validate_date(civil::date(1900, 1, 1)).is_ok());
    assert!(matches!(
        Transaction::validate_date(civil::date(1899, 12, 31)),
        Err(AccountError::DateTooOld)
    ));
}
