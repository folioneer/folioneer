use crate::context::account::AccountError;

/// Application-layer rejections specific to the `open_holding` use case —
/// cross-BC asset checks performed by the orchestrator before delegating to
/// `AccountService::open_holding`.
///
/// Tagged with `#[serde(tag = "code")]` so it serializes verbatim across the
/// Tauri boundary into a flat `{ code: "..." }` shape.
#[derive(Debug, thiserror::Error, serde::Serialize, specta::Type, Clone)]
#[serde(tag = "code")]
pub enum OpenHoldingTask {
    /// No asset exists with the requested ID (TRX-056).
    #[error("Asset not found")]
    AssetNotFound,
    /// Target asset is archived — cannot open a holding (TRX-050). The asset is
    /// unarchived first, through the asset BC.
    #[error("Cannot open a holding for an archived asset")]
    ArchivedAsset,
    /// Target asset is a system Cash Asset (CSH-061). Initial cash should be
    /// recorded via `record_deposit`, which goes through the cash-recording
    /// path and lazy-creates the Cash Holding.
    #[error("Opening balance cannot be recorded against a cash asset; use record_deposit instead")]
    OpeningBalanceOnCashAsset,
}

/// Use-case composite for the **open holding** failure surface — the single
/// command `open_holding` (TRX-042) and its full chain of rejections.
///
/// - `AccountError` — every account-BC rejection: `AccountNotFound`,
///   `DatabaseError` (incl. asset-side `get_asset_by_id` infra failures
///   tunnelled here so the wire carries a single `{ code: "DatabaseError" }`),
///   `InvalidTotalCost`, and the transaction-factory date / quantity invariants.
/// - `OpenHoldingTask` — use-case-owned (this file), the 3 cross-BC
///   rejections (`AssetNotFound`, `ArchivedAsset`, `OpeningBalanceOnCashAsset`).
#[derive(Debug, thiserror::Error, serde::Serialize, specta::Type)]
#[serde(untagged)]
pub enum OpenHoldingError {
    /// Account-BC rejection (lookup, infra, opening-balance + transaction validation).
    #[error(transparent)]
    Account(#[from] AccountError),
    /// Use-case-layer rejection (cross-BC asset checks).
    #[error(transparent)]
    UseCase(#[from] OpenHoldingTask),
}

#[cfg(test)]
#[path = "error_tests.rs"]
mod tests;
