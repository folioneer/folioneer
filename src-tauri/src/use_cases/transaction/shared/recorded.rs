//! What a recording by name recorded, with what names it for a person.

use crate::context::account::Transaction;

/// What was recorded, with what names it for a person.
#[derive(Debug, Clone)]
pub struct Recorded {
    /// The transaction as recorded.
    pub transaction: Box<Transaction>,
    /// The account's name as stored.
    pub account_name: String,
    /// The account's currency.
    pub currency: String,
    /// The asset's reference; none for a deposit or a withdrawal, which are cash.
    pub asset_reference: Option<String>,
    /// An opening balance of zero cost (TRX-065).
    pub zero_cost: bool,
}
