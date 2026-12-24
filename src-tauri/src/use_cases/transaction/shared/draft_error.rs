//! What refuses a draft checked as it is entered (TRX-062, TRX-066, SPL-062): a purchase, a
//! sale, an opening balance or a split.

use crate::context::account::AccountError;

/// A field of a transaction draft not filled yet (TRX-062). The draft's figures are
/// checked by the account domain, whose `AccountError` codes the composite carries.
#[derive(Debug, thiserror::Error, serde::Serialize, specta::Type, Clone, PartialEq, Eq)]
#[serde(tag = "code")]
pub enum TransactionDraftTask {
    /// No account chosen.
    #[error("No account chosen")]
    AccountMissing,
    /// No asset chosen.
    #[error("No asset chosen")]
    AssetMissing,
    /// No date entered.
    #[error("No date entered")]
    DateMissing,
    /// No total cost entered, for an opening balance (TRX-066).
    #[error("No total cost entered")]
    TotalCostMissing,
}

/// Failure surface of `validate_transaction_draft`: a field not filled yet, or the
/// account-domain rejection recording the transaction would meet (TRX-020, TRX-060,
/// SEL-022, SEL-050) — the same codes the recording commands return.
#[derive(Debug, thiserror::Error, serde::Serialize, specta::Type)]
#[serde(untagged)]
pub enum TransactionDraftError {
    /// Account-domain rejection (figures, oversell) or holding lookup failure.
    #[error(transparent)]
    Account(#[from] AccountError),
    /// A field not filled yet.
    #[error(transparent)]
    Draft(#[from] TransactionDraftTask),
}

#[cfg(test)]
#[path = "draft_error_tests.rs"]
mod tests;
