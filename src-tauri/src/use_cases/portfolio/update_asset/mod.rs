/// Tauri command handler for the edit of an asset.
#[cfg(feature = "app")]
mod api;
/// Typed errors of the edit of an asset.
mod error;
/// Asks the accounts whether the asset has a transaction, then has the asset edited.
mod orchestrator;

#[cfg(feature = "app")]
pub use api::*;
pub use error::UpdateAssetError;
pub use orchestrator::UpdateAssetUseCase;
