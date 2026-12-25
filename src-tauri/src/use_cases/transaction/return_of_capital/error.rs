use crate::context::account::AccountError;

/// What the return of capital's use case refuses of the asset it names (ROC-010), before the
/// account is asked.
#[derive(Debug, thiserror::Error, serde::Serialize, specta::Type, Clone)]
#[serde(tag = "code")]
pub enum ReturnOfCapitalTask {
    /// No asset has this id.
    #[error("Asset not found")]
    AssetNotFound,
    /// The asset is a Cash Asset: cash pays no capital back.
    #[error("A return of capital cannot be recorded against a cash asset")]
    ReturnOfCapitalOnCashAsset,
}

/// What recording or correcting a return of capital can fail with: the account's refusals
/// (its dates, figures, rate, ROC-011's holding check, the cash), then the use case's own.
#[derive(Debug, thiserror::Error, serde::Serialize, specta::Type)]
#[serde(untagged)]
pub enum ReturnOfCapitalError {
    /// A refusal of the account.
    #[error(transparent)]
    Account(#[from] AccountError),
    /// A refusal of the use case.
    #[error(transparent)]
    UseCase(#[from] ReturnOfCapitalTask),
}

#[cfg(test)]
#[path = "error_tests.rs"]
mod tests;
