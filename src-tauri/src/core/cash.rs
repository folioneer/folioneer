//! Cross-context constants and helpers for the system Cash Asset
//! introduced by the cash-tracking spec (CSH-010, CSH-014).
//!
//! Lives in `core/` because both `context/account/` and `context/asset/` need to
//! agree on the deterministic ID format without violating the no-cross-context-import
//! rule (B13).

/// Returns the deterministic id of the system Cash Asset for `currency` (CSH-014).
/// Format: `system-cash-{lowercase_currency}` (e.g. `system-cash-eur`).
pub fn system_cash_asset_id(currency: &str) -> String {
    format!("system-cash-{}", currency.to_lowercase())
}

/// Returns true when `asset_id` is a system Cash Asset id (`system-cash-{ccy}`).
/// Mirrors the frontend `isCashAsset` prefix check.
pub fn is_cash_asset(asset_id: &str) -> bool {
    asset_id.starts_with("system-cash-")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lowercases_currency_in_id() {
        assert_eq!(system_cash_asset_id("EUR"), "system-cash-eur");
        assert_eq!(system_cash_asset_id("usd"), "system-cash-usd");
        assert_eq!(system_cash_asset_id("UsD"), "system-cash-usd");
    }

    #[test]
    fn is_cash_asset_matches_cash_ids_only() {
        assert!(is_cash_asset("system-cash-eur"));
        assert!(is_cash_asset("system-cash-usd"));
        assert!(!is_cash_asset("aapl-uuid"));
        assert!(!is_cash_asset(""));
    }
}
