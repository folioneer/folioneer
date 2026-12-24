//! What a person asks recorded by name (CLI-011, CLI-012, AGT-044): the account and the
//! asset as typed, and each transaction's values.

use jiff::civil::Date;

/// A stock split as typed: its size is a "new for old" ratio, as the window takes it
/// (SPL-062).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StockSplit {
    /// The account's name as typed.
    pub account: String,
    /// The asset's name or reference as typed.
    pub asset: String,
    /// The date, or `None` for today.
    pub date: Option<Date>,
    /// Shares after, for `old` shares before.
    pub new: i64,
    /// Shares before.
    pub old: i64,
    /// Optional note.
    pub note: Option<String>,
}

/// Free shares as typed: a quantity received at no cost.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FreeShares {
    /// The account's name as typed.
    pub account: String,
    /// The distributing asset's name or reference as typed.
    pub asset: String,
    /// The date, or `None` for today.
    pub date: Option<Date>,
    /// How many shares were received, on the stored scale of a non-cash asset (TRX-024).
    pub quantity: i64,
    /// Optional note.
    pub note: Option<String>,
}

/// A price of an asset at a date, as typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PriceAt {
    /// The asset's name or reference as typed.
    pub asset: String,
    /// The date, or `None` for today.
    pub date: Option<Date>,
    /// The unit price in the asset's currency (micro-units).
    pub price: i64,
}

/// A command that records a transaction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Recording {
    /// A stock split of a held asset (SPL-010).
    Split(StockSplit),
    /// Free shares of a held asset (FSD-022).
    FreeShares(FreeShares),
}
