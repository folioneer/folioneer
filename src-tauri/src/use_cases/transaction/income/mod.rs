//! Income use case: what a held asset pays, a dividend (DIV) or interest (INT).

/// Tauri command handlers for the dividend and the interest.
#[cfg(feature = "app")]
mod api;
/// Use-case-owned typed errors (composites + application leaves).
mod error;
/// Cross-BC orchestrator.
mod orchestrator;
/// The free functions the agent and the command line call (AGT-063, AGT-066, AGT-072).
mod text_api;

#[cfg(feature = "app")]
pub use api::*;
pub use error::{DividendError, DividendTask, InterestError, InterestTask};
pub use orchestrator::IncomeUseCase;
pub use text_api::{
    preview_named_dividend, record_named_dividend, record_named_interest, DividendAmount,
    InterestCredit,
};
