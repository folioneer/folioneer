//! What a person asks recorded by name of an asset alone (CLI-011, CLI-029): a price.

use jiff::civil::Date;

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
