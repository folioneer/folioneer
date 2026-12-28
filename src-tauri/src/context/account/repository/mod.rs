mod account;
mod holding;
mod split_mark;
mod transaction;

pub use account::SqliteAccountRepository;
pub use holding::SqliteHoldingRepository;
pub use split_mark::SqliteSplitMarkRepository;
pub use transaction::SqliteTransactionRepository;

use crate::shared::domain::iso_date::stored_date;

/// The date a row holds, refused when the text is none (ADR-028).
fn date_in_row(text: &str) -> anyhow::Result<jiff::civil::Date> {
    stored_date(text).ok_or_else(|| anyhow::anyhow!("unreadable date in DB: '{text}'"))
}
