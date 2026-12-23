mod fee_catch_up;
mod fee_schedule;

pub use fee_catch_up::SqliteFeeCatchUpRepository;
pub use fee_schedule::SqliteFeeScheduleRepository;

use crate::shared::domain::iso_date::stored_date;

/// The written form of a date in a row (ADR-028), read into the day it names.
#[derive(sqlx::Type)]
#[sqlx(transparent)]
struct StoredDate(String);

impl StoredDate {
    /// The day, refused when the text is none.
    fn day(&self) -> anyhow::Result<jiff::civil::Date> {
        stored_date(&self.0).ok_or_else(|| anyhow::anyhow!("unreadable date in DB: '{}'", self.0))
    }
}
