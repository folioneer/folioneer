//! Split use case: a holding whose units change and whose cost does not — a stock split (SPL)
//! and free shares (FSD), each with the Fraction it left when there is one (FRA-024).

/// Tauri command handlers for the split, the free shares and the split's draft.
#[cfg(feature = "app")]
mod api;
/// Use-case-owned typed errors (composite + application leaf).
mod error;
/// The free functions the agent calls (AGT-063, AGT-063A, AGT-072).
mod headless_api;
/// Cross-BC orchestrator.
mod orchestrator;

#[cfg(feature = "app")]
pub use api::*;
pub use error::{FreeSharesError, FreeSharesTask, SplitError, SplitTask};
pub use headless_api::{
    preview_named_split, preview_named_split_with_fraction, record_named_split,
    record_named_split_with_fraction, FreeShares, RecordedLines, SplitAsked, StockSplit,
};
pub use orchestrator::{SplitUseCase, StockSplitDraft, StockSplitPreview};
