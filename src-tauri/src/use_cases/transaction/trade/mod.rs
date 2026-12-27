//! Trade use case: how a position is opened, grown and reduced — an opening balance (TRX), a
//! purchase (TRX) and a sale (SEL).

/// Tauri command handlers for the opening balance, the purchase, the sale and their drafts.
#[cfg(feature = "app")]
mod api;
/// Use-case-owned typed errors (composite + application leaf).
mod error;
/// The free functions the agent and the command line call (CLI-011, AGT-044, AGT-072).
mod headless_api;
/// Cross-BC orchestrator.
mod orchestrator;

#[cfg(feature = "app")]
pub use api::*;
pub use error::{OpenHoldingError, OpenHoldingTask};
pub use headless_api::{
    preview_named_trade, record_named_trade, Target, Trade, TradeAmount, TradeAsked,
};
pub use orchestrator::{
    DraftKind, OpeningBalanceDraft, OpeningBalancePreview, TradeFigures, TradeUseCase,
    TransactionDraft, TransactionPreview,
};
