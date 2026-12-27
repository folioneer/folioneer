//! A transaction the owner typed, as the owner is shown it before removing or changing it
//! (AGT-081, AGT-088), and the values a change moves.

use jiff::civil::Date;
use serde::Serialize;
use specta::Type;

use crate::context::account::TransactionType;

/// A transaction the owner typed, as the owner is shown it before removing or changing it
/// (AGT-081, AGT-088).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub(crate) struct TransactionShown {
    /// The transaction's id.
    pub id: String,
    /// Its date.
    #[specta(type = String)]
    pub date: Date,
    /// The name of its account.
    pub account: String,
    /// The account's currency, which its amount is in.
    pub currency: String,
    /// What kind of transaction.
    pub kind: TransactionType,
    /// Its asset's name; `None` for a transaction on the account's cash.
    pub asset_name: Option<String>,
    /// Its asset's reference; `None` for a transaction on the account's cash.
    pub asset_reference: Option<String>,
    /// Its quantity, as decimal text (TRX-024A).
    pub quantity: String,
    /// The currency a dividend's or a return of capital's quantity, an amount received, is in
    /// (AGT-081); `None` for every other type.
    pub received_currency: Option<String>,
    /// Its amount in the account's currency, in micro-units.
    pub amount: i64,
    /// Its unit price, in micro-units.
    pub unit_price: i64,
    /// Its fees, in micro-units.
    pub fees: i64,
    /// Its exchange rate, in micro-units.
    pub exchange_rate: i64,
    /// Its note.
    pub note: Option<String>,
}

/// A value of a transaction the owner is shown, as a change request names what it moves
/// (AGT-088).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ShownValue {
    /// Its date.
    Date,
    /// Its quantity.
    Quantity,
    /// The currency its quantity, an amount paid, is in.
    Currency,
    /// Its amount.
    Amount,
    /// Its unit price.
    UnitPrice,
    /// Its fees.
    Fees,
    /// Its exchange rate.
    ExchangeRate,
    /// Its note.
    Note,
}

impl TransactionShown {
    /// AGT-088 — the values `becomes` holds that differ from these.
    pub(crate) fn moved_to(&self, becomes: &TransactionShown) -> Vec<ShownValue> {
        [
            (ShownValue::Date, self.date != becomes.date),
            (ShownValue::Quantity, self.quantity != becomes.quantity),
            (
                ShownValue::Currency,
                self.received_currency != becomes.received_currency,
            ),
            (ShownValue::Amount, self.amount != becomes.amount),
            (ShownValue::UnitPrice, self.unit_price != becomes.unit_price),
            (ShownValue::Fees, self.fees != becomes.fees),
            (
                ShownValue::ExchangeRate,
                self.exchange_rate != becomes.exchange_rate,
            ),
            (ShownValue::Note, self.note != becomes.note),
        ]
        .into_iter()
        .filter_map(|(value, moves)| moves.then_some(value))
        .collect()
    }
}
