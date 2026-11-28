use crate::context::account::AccountError;

/// Application-layer rejections of a share exchange — the cross-BC asset checks performed by
/// the orchestrator before delegating to the account context (SHX-010).
#[derive(Debug, thiserror::Error, serde::Serialize, specta::Type, Clone, PartialEq, Eq)]
#[serde(tag = "code")]
pub enum ShareExchangeTask {
    /// No asset exists with the requested ID (SHX-010).
    #[error("Asset not found")]
    AssetNotFound,
    /// An asset of the exchange is archived (SHX-010, as SEL-037).
    #[error("An archived asset takes no share exchange")]
    ArchivedAsset,
    /// An asset of the exchange is a Cash Asset (SHX-010).
    #[error("Cash takes no share exchange")]
    ShareExchangeOfCash,
}

/// Use-case composite for the share exchange failure surface.
///
/// - `AccountError` — every account-BC rejection (lookup, infrastructure, the figures and
///   rates SHX-010/011, the replay guards SHX-012/040).
/// - `ShareExchangeTask` — use-case-owned (this file), the cross-BC asset checks.
#[derive(Debug, thiserror::Error, serde::Serialize, specta::Type)]
#[serde(untagged)]
pub enum ShareExchangeError {
    /// Account-BC rejection.
    #[error(transparent)]
    Account(#[from] AccountError),
    /// Use-case-layer rejection (cross-BC asset checks).
    #[error(transparent)]
    UseCase(#[from] ShareExchangeTask),
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, to_value};

    #[test]
    fn share_exchange_errors_serialize_as_their_code() {
        let task = to_value(ShareExchangeError::UseCase(
            ShareExchangeTask::ShareExchangeOfCash,
        ))
        .expect("serializes");
        let account = to_value(ShareExchangeError::Account(
            AccountError::ShareExchangeNotFound,
        ))
        .expect("serializes");
        assert_eq!(task, json!({ "code": "ShareExchangeOfCash" }));
        assert_eq!(account, json!({ "code": "ShareExchangeNotFound" }));
    }
}
