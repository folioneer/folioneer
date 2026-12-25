//! Return of capital use case: capital an asset pays back, recorded and corrected (ROC).

/// Tauri command handlers for the return of capital.
#[cfg(feature = "app")]
mod api;
/// Use-case-owned typed errors (composite + application leaf).
mod error;
/// Cross-BC orchestrator.
mod orchestrator;
/// The use case for a text surface: the account and the asset by their names.
mod text_api;

#[cfg(feature = "app")]
pub use api::*;
pub use error::{ReturnOfCapitalError, ReturnOfCapitalTask};
pub use orchestrator::ReturnOfCapitalUseCase;
pub use text_api::{
    preview_named_return_of_capital, record_named_return_of_capital, ReturnOfCapitalPaid,
};
