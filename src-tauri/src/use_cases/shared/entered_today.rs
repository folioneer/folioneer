use crate::context::account::{date_entered, AccountError, EntryDate};
use jiff::civil::Date;

/// A transaction's date as typed in a form, entered on the core's day (TRX-020).
pub(crate) fn entered_today(text: &str) -> Result<EntryDate, AccountError> {
    date_entered(text).map(kept_today)
}

/// A date read elsewhere — a recorded transaction's, a file's — entered on the core's day.
pub(crate) fn kept_today(date: Date) -> EntryDate {
    EntryDate::new(date, crate::core::civil_today())
}
