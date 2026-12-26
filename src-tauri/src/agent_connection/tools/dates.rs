//! The dates an agent types (TRX-020, AGT-043), and today as a recording without a date
//! takes it.

use jiff::civil::Date;
use serde_json::Value;

use super::{optional_text, Refusal};
use crate::context::account::date_entered;
use crate::shared::domain::iso_date::stored_date;

/// Today on this computer's clock, for what an agent records and reads.
pub(in crate::agent_connection) use crate::shared::domain::iso_date::today;

/// AGT-043 — a date that is not one, refused as a read refuses it.
pub(super) fn not_a_date(name: &str) -> Refusal {
    Refusal {
        code: "InvalidDate".to_string(),
        message: format!("{name} is not a past date written YYYY-MM-DD"),
    }
}

/// A date a read is asked for (AGT-070, AGT-071, AGT-075): absent or null is none; one that is
/// no date, or no text, is refused, never read as no bound (AGT-043).
pub(super) fn date_read(arguments: &Value, name: &str) -> Result<Option<Date>, Refusal> {
    let refused = || Refusal {
        code: "InvalidDate".to_string(),
        message: format!("{name} is not a date written YYYY-MM-DD"),
    };
    optional_text(arguments, name)
        .map_err(|_| refused())?
        .map(|typed| stored_date(typed.trim()).ok_or_else(refused))
        .transpose()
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
