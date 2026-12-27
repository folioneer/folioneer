//! What an account is given when it is created and when it is edited.

/// ACC-041 — an account as a surface sends it: its own fields, its country and its wrapper.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountEntry {
    /// Its name.
    pub name: String,
    /// Its bank, empty for none.
    pub bank_name: String,
    /// Its currency's ISO code.
    pub currency: String,
    /// Whether its management-fees parameter is on (FEE-075).
    pub management_fees_enabled: bool,
    /// Its own country, when not the portfolio's (ACC-041).
    pub country: Option<String>,
    /// Its wrapper's identifier (ACC-043).
    pub wrapper: Option<String>,
}
