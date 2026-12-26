//! Account Fee use case: a charge the bank takes from an account's cash, tied to no asset
//! (AFE).

/// Tauri command handler for the Account Fee.
#[cfg(feature = "app")]
mod api;
/// The free functions the agent calls (AGT-060, AGT-072).
mod headless_api;
/// Cross-BC orchestrator.
mod orchestrator;

#[cfg(feature = "app")]
pub use api::*;
pub use headless_api::{preview_named_fee, record_named_fee, FeeAmount};
pub use orchestrator::AccountFeeUseCase;
