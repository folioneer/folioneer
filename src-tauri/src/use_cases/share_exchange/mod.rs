//! Share exchange use case: a merger or an acquisition giving one asset for another within an
//! account, the cost basis moved (SHX).
//!
//! Checks both assets in the asset context, resolves the value of the shares received and the
//! rates in the asset and currency contexts, then lets the account context place the parts in
//! one write.

/// Tauri command handlers for the share exchange.
#[cfg(feature = "app")]
mod api;
/// Use-case-owned typed errors (composite + application leaf).
mod error;
/// Cross-BC orchestrator.
mod orchestrator;

#[cfg(feature = "app")]
pub use api::*;
pub use error::{ShareExchangeError, ShareExchangeTask};
pub use orchestrator::{
    AgentShareExchangeError, ShareExchangeCorrection, ShareExchangeRequest, ShareExchangeUseCase,
};
