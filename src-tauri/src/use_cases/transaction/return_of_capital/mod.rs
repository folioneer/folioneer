//! Return of capital use case: capital an asset pays back, recorded and corrected (ROC).

/// Tauri command handlers for the return of capital.
#[cfg(feature = "app")]
mod api;
/// Use-case-owned typed errors (composite + application leaf).
mod error;
/// Cross-BC orchestrator.
mod orchestrator;

#[cfg(feature = "app")]
pub use api::*;
pub use error::{ReturnOfCapitalError, ReturnOfCapitalTask};
pub use orchestrator::ReturnOfCapitalUseCase;
