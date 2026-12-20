//! Account Fee use case: a charge the bank takes from an account's cash, tied to no asset
//! (AFE).

/// Tauri command handler for the Account Fee.
#[cfg(feature = "app")]
mod api;
/// Cross-BC orchestrator.
mod orchestrator;

#[cfg(feature = "app")]
pub use api::*;
pub use orchestrator::AccountFeeUseCase;
