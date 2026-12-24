//! Fraction use case: a fraction of a share sold for cash, recorded alone or naming its
//! operation (FRA).

/// Tauri command handlers for the Fraction recorded alone and the operation group.
#[cfg(feature = "app")]
mod api;
/// Cross-BC orchestrator.
mod orchestrator;
/// The free functions the agent calls (AGT-065D, AGT-072).
mod text_api;

#[cfg(feature = "app")]
pub use api::*;
pub use orchestrator::FractionUseCase;
pub use text_api::{preview_named_fraction, record_named_fraction, FractionByName};
