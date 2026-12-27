use crate::context::account::AccountError;
use crate::context::asset::AssetError;

/// What the `update_asset` command answers when it refuses: each leaf serializes with
/// `#[serde(tag = "code")]`, and `#[serde(untagged)]` makes one union of them for the window.
#[derive(Debug, thiserror::Error, serde::Serialize, specta::Type)]
#[serde(untagged)]
pub enum UpdateAssetError {
    /// The asset refuses the edit: `CurrencyNotEditable` (AST-042) and every other refusal
    /// of an edit.
    #[error(transparent)]
    Asset(#[from] AssetError),
    /// The accounts could not say whether the asset has a transaction (`DatabaseError`).
    #[error(transparent)]
    Account(#[from] AccountError),
}

#[cfg(test)]
#[path = "error_tests.rs"]
mod tests;
