mod account;
mod fee_catch_up;
mod fee_schedule;
mod holding;
mod holding_note;
mod profile;
mod split_mark;
mod transaction;

pub use account::SqliteAccountRepository;
pub use fee_catch_up::SqliteFeeCatchUpRepository;
pub use fee_schedule::SqliteFeeScheduleRepository;
pub use holding::SqliteHoldingRepository;
pub use holding_note::SqliteHoldingNoteRepository;
pub use profile::SqliteProfileRepository;
pub use split_mark::SqliteSplitMarkRepository;
pub use transaction::SqliteTransactionRepository;

use crate::shared::domain::iso_date::stored_date;

/// The date a row holds, refused when the text is none (ADR-028).
fn date_in_row(text: &str) -> anyhow::Result<jiff::civil::Date> {
    stored_date(text).ok_or_else(|| anyhow::anyhow!("unreadable date in DB: '{text}'"))
}
