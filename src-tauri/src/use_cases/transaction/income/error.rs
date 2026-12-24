use crate::context::account::AccountError;

/// Application-layer rejections specific to the `record_dividend` use case —
/// cross-BC asset and holding checks performed by the orchestrator before
/// delegating to `AccountService::record_dividend`.
///
/// Tagged with `#[serde(tag = "code")]` so it serializes verbatim across the
/// Tauri boundary into a flat `{ code: "..." }` shape.
#[derive(Debug, thiserror::Error, serde::Serialize, specta::Type, Clone)]
#[serde(tag = "code")]
pub enum DividendTask {
    /// No asset exists with the requested ID (DIV-011).
    #[error("Asset not found")]
    AssetNotFound,
    /// The asset was not held on the dividend's date (DIV-011).
    #[error("Asset was not held in this account on that date")]
    AssetNotHeld,
    /// Target asset is a system Cash Asset — dividends must be on non-cash
    /// holdings (DIV-011).
    #[error("Dividends cannot be recorded against a cash asset")]
    DividendOnCashAsset,
}

/// Use-case composite for the **record dividend** failure surface.
///
/// - `AccountError` — every account-BC rejection (lookup, infrastructure, and
///   the transaction-factory date / amount / rate validation).
/// - `DividendTask` — use-case-owned (this file), the cross-BC
///   asset/holding checks.
#[derive(Debug, thiserror::Error, serde::Serialize, specta::Type)]
#[serde(untagged)]
pub enum DividendError {
    /// Account-BC rejection (lookup, infra, transaction validation).
    #[error(transparent)]
    Account(#[from] AccountError),
    /// Use-case-layer rejection (cross-BC asset checks).
    #[error(transparent)]
    UseCase(#[from] DividendTask),
}

/// Application-layer rejections specific to the `record_interest` use case —
/// cross-BC asset and holding checks performed by the orchestrator before
/// delegating to `AccountService::record_interest`. The account's Cash Asset is
/// always a valid target (INT-023), so there is no cash-asset rejection here.
///
/// Tagged with `#[serde(tag = "code")]` so it serializes verbatim across the
/// Tauri boundary into a flat `{ code: "..." }` shape.
#[derive(Debug, thiserror::Error, serde::Serialize, specta::Type, Clone)]
#[serde(tag = "code")]
pub enum InterestTask {
    /// No asset exists with the requested ID (INT-011).
    #[error("Asset not found")]
    AssetNotFound,
    /// The non-cash asset is not `interest_bearing` (INT-012).
    #[error("Asset is not an eligible interest target")]
    InterestNotEligible,
    /// The non-cash asset is not currently held (quantity = 0 or no holding) (INT-011).
    #[error("Asset is not currently held in this account")]
    AssetNotHeld,
}

/// Use-case composite for the **record interest** failure surface.
///
/// - `AccountError` — every account-BC rejection (lookup, infrastructure, and
///   the INT-021 amount / date validation).
/// - `InterestTask` — use-case-owned (this file), the cross-BC
///   asset/holding checks.
#[derive(Debug, thiserror::Error, serde::Serialize, specta::Type)]
#[serde(untagged)]
pub enum InterestError {
    /// Account-BC rejection (lookup, infra, transaction validation).
    #[error(transparent)]
    Account(#[from] AccountError),
    /// Use-case-layer rejection (cross-BC asset checks).
    #[error(transparent)]
    UseCase(#[from] InterestTask),
}

#[cfg(test)]
#[path = "error_tests.rs"]
mod tests;
