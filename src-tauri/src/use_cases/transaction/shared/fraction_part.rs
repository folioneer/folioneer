//! FRA-024 — the fraction a surface sends with a split, free shares or a share exchange, read
//! by the `split` and `share_exchange` use cases alike.

use crate::context::account::{AccountError, FractionPart};
use crate::shared::domain::quantity::stored_quantity;
use crate::use_cases::shared::entered_today::entered_today;
use serde::{Deserialize, Serialize};
use specta::Type;

/// FRA-024 — the fraction sold with a split, free shares or a share exchange.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct FractionPartDTO {
    /// The fraction, below one share, as decimal text.
    pub quantity: String,
    /// The cash credited, in the account's currency (micro-units).
    pub cash: i64,
    /// The day it was paid (YYYY-MM-DD); `null` takes the operation's date.
    pub date: Option<String>,
}

impl FractionPartDTO {
    /// The fraction of `asset_id` as the core takes it (TRX-024B).
    pub fn read(&self, asset_id: &str) -> Result<FractionPart, AccountError> {
        Ok(FractionPart {
            quantity: stored_quantity(asset_id, &self.quantity)?,
            cash: self.cash,
            date: self.date.as_deref().map(entered_today).transpose()?,
        })
    }
}
