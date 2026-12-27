//! What a purchase, a sale and a correction are given.

use super::EntryDate;

/// A purchase or a sale as recording takes it (TRX-027, SEL-012).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TradeOp {
    /// The asset traded.
    pub asset_id: String,
    /// The date (YYYY-MM-DD).
    pub date: EntryDate,
    /// The quantity (micro-units).
    pub quantity: i64,
    /// The unit price (micro-units).
    pub unit_price: i64,
    /// The exchange rate (micro-units).
    pub exchange_rate: i64,
    /// The fees (micro-units).
    pub fees: i64,
    /// A typed all-in total, which the unit price then follows.
    pub total_amount: Option<i64>,
    /// The note.
    pub note: Option<String>,
}

/// What a transaction is corrected with (TRX-031), its rate resolved: its type, its asset and
/// its account stay.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CorrectionTerms {
    /// The date.
    pub date: EntryDate,
    /// The quantity (micro-units): a split's factor, a deposit's amount.
    pub quantity: i64,
    /// The unit price (micro-units).
    pub unit_price: i64,
    /// The exchange rate (micro-units).
    pub exchange_rate: i64,
    /// The fees (micro-units).
    pub fees: i64,
    /// A total kept as typed (TRX-061, SEL-051); none lets it follow the unit price.
    pub total_amount: Option<i64>,
    /// The note.
    pub note: Option<String>,
}
