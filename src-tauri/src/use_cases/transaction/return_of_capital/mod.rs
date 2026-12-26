//! Return of capital use case: capital an asset pays back, recorded and corrected (ROC).

/// Tauri command handlers for the return of capital.
#[cfg(feature = "app")]
mod api;
/// Use-case-owned typed errors (composite + application leaf).
mod error;
/// The use case for the agent: the account and the asset by their names.
mod headless_api;
/// Cross-BC orchestrator.
mod orchestrator;

#[cfg(feature = "app")]
pub use api::*;
pub use error::{ReturnOfCapitalError, ReturnOfCapitalTask};
pub use headless_api::{
    preview_named_return_of_capital, record_named_return_of_capital, ReturnOfCapitalPaid,
};
pub use orchestrator::ReturnOfCapitalUseCase;
