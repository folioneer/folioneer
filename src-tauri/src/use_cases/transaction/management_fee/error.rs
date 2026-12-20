//! The management fee's errors: what the use case refuses itself, and the composite the
//! window receives (FEE-011, FEE-012).

use crate::context::account::AccountError;

/// Application-layer rejections specific to the `record_management_fee` use case —
/// cross-BC asset and holding checks performed by the orchestrator before
/// delegating to `AccountService::record_management_fee`.
///
/// Tagged with `#[serde(tag = "code")]` so it serializes verbatim across the
/// Tauri boundary into a flat `{ code: "..." }` shape.
#[derive(Debug, thiserror::Error, serde::Serialize, specta::Type, Clone)]
#[serde(tag = "code")]
pub enum ManagementFeeTask {
    /// No asset exists with the requested ID (FEE-011).
    #[error("Asset not found")]
    AssetNotFound,
    /// The asset is not currently held (quantity = 0 or no holding) (FEE-011).
    #[error("Asset is not currently held in this account")]
    AssetNotHeld,
    /// Target asset is a system Cash Asset — management fees must be on non-cash
    /// holdings (FEE-011).
    #[error("Management fees cannot be recorded against a cash asset")]
    ManagementFeeOnCashAsset,
}

/// Use-case composite for the **record management fee** failure surface.
///
/// - `AccountError` — every account-BC rejection (lookup, infrastructure, and
///   the transaction-factory date / percent validation).
/// - `ManagementFeeTask` — use-case-owned (this file), the cross-BC
///   asset/holding checks.
#[derive(Debug, thiserror::Error, serde::Serialize, specta::Type)]
#[serde(untagged)]
pub enum ManagementFeeError {
    /// Account-BC rejection (lookup, infra, transaction validation).
    #[error(transparent)]
    Account(#[from] AccountError),
    /// Use-case-layer rejection (cross-BC asset checks).
    #[error(transparent)]
    UseCase(#[from] ManagementFeeTask),
}

#[cfg(test)]
#[path = "error_tests.rs"]
mod tests;
