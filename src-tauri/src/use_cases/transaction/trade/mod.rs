//! Trade use case: how a position is opened, grown and reduced — an opening balance (TRX), a
//! purchase (TRX) and a sale (SEL).

/// Tauri command handlers for the opening balance, the purchase, the sale and their drafts.
#[cfg(feature = "app")]
mod api;
/// Use-case-owned typed errors (composite + application leaf).
mod error;
/// Cross-BC orchestrator.
mod orchestrator;
/// The free functions the agent and the command line call (CLI-011, AGT-044, AGT-072).
mod text_api;

#[cfg(feature = "app")]
pub use api::*;
pub use error::{OpenHoldingError, OpenHoldingTask};
pub use orchestrator::{
    DraftKind, OpeningBalanceDraft, OpeningBalancePreview, TradeUseCase, TransactionDraft,
    TransactionPreview,
};
pub use text_api::{
    preview_named_trade, record_named_trade, Target, Trade, TradeAmount, TradeAsked,
};
