//! Account Fee use case: a charge the bank takes from an account's cash, tied to no asset
//! (AFE).

/// Tauri command handler for the Account Fee.
#[cfg(feature = "app")]
mod api;
/// Cross-BC orchestrator.
mod orchestrator;
/// The free functions the agent calls (AGT-060, AGT-072).
mod text_api;

#[cfg(feature = "app")]
pub use api::*;
pub use orchestrator::AccountFeeUseCase;
pub use text_api::{preview_named_fee, record_named_fee, FeeAmount};
