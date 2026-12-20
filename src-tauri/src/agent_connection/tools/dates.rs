//! The dates an agent types (TRX-020, AGT-043), and today as a recording without a date
//! takes it.

use jiff::civil::Date;
use serde_json::Value;

use super::{optional_text, Refusal};
use crate::context::account::date_entered;

/// Today on this computer, as a recording without a date takes it.
pub(in crate::agent_connection) fn today() -> Date {
    jiff::ZonedDateTime::now().date()
}

/// A date written `YYYY-MM-DD`.
pub(super) fn is_a_date(text: &str) -> bool {
    crate::shared::domain::iso_date::parse_iso_date(text).is_some()
}

/// AGT-043 — a date that is not one, refused as a read refuses it.
pub(super) fn not_a_date(name: &str) -> Refusal {
    Refusal {
        code: "InvalidDate".to_string(),
        message: format!("{name} is not a past date written YYYY-MM-DD"),
    }
}

/// A date argument (TRX-020): absent or null is none; one that is no date is refused as the
/// recording refuses it.
pub(super) fn optional_date(arguments: &Value, name: &str) -> Result<Option<Date>, Refusal> {
    optional_text(arguments, name)?
        .map(|typed| {
            date_entered(&typed).map_err(|error| {
                crate::use_cases::transaction::shared::refusal_from_account(&error).into()
            })
        })
        .transpose()
}
