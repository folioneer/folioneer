//! Income use case: what a held asset pays, a dividend (DIV) or interest (INT).

/// Tauri command handlers for the dividend and the interest.
#[cfg(feature = "app")]
mod api;
/// Use-case-owned typed errors (composites + application leaves).
mod error;
/// The free functions the agent and the command line call (AGT-063, AGT-066, AGT-072).
mod headless_api;
/// Cross-BC orchestrator.
mod orchestrator;

#[cfg(feature = "app")]
pub use api::*;
pub use error::{DividendError, DividendTask, InterestError, InterestTask};
pub use headless_api::{
    preview_named_dividend, record_named_dividend, record_named_interest, DividendAmount,
    InterestCredit,
};
pub use orchestrator::IncomeUseCase;
