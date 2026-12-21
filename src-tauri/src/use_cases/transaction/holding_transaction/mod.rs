//! Holding-transaction use case.
//!
//! Single cross-context orchestrator covering every operation that mutates a `Holding`
//! through a `Transaction`: opening balance, buy, sell, correct, cancel, and the families
//! not yet cut into their own use case (#1253). Injects `AccountService` + `AssetService`
//! once and shares them across its methods.

/// Tauri command handlers for transaction-recording operations.
#[cfg(feature = "app")]
mod api;
/// What the window sends, read as the core takes it (TRX-024B).
#[cfg(feature = "app")]
mod dto_reading;
/// Use-case-owned typed errors (composite + application leaf).
mod error;
/// What an agent and the command line's JSON read: figures as decimal text.
mod figures_as_text;
/// What an agent changes of a transaction, by its type (AGT-050, AGT-087).
mod named_change;
/// A Fraction recorded by what an AI agent named (AGT-063A, AGT-065D).
mod named_fraction;
/// Listing by what a person named (AGT-070).
mod named_listing;
/// Recording by what a person named (CLI-011, AGT-044).
mod named_recording;
/// The code and the sentence of a refusal of a recording by name (CLI-021, AGT-044).
mod named_refusal;
/// What a person asks recorded by name (CLI-011, AGT-044).
mod named_request;
/// The accounts a transfer names, and what a change of one takes (AGT-065A, AGT-065E).
mod named_transfer;
/// Cross-BC orchestrator (one struct, one method per operation).
mod orchestrator;

#[cfg(feature = "app")]
pub use api::*;
pub use error::{
    DividendError, DividendTask, FreeSharesError, FreeSharesTask, InterestError, InterestTask,
    OpenHoldingError, OpenHoldingTask, SplitError, SplitTask, TransactionDraftError,
    TransactionDraftTask, WriteOffError, WriteOffTask,
};
pub use figures_as_text::{figures_as_text, WHOLE_NUMBERS};
pub use named_fraction::{FractionByName, RecordedLines};
pub use named_listing::{
    ListedPrices, ListedTransaction, ListedTransactions, NamedLots, PriceRead, RecordedBy,
    TransactionsAsked, PRICES_PER_PAGE, TRANSACTIONS_PER_PAGE,
};
pub use named_recording::{
    decimal, decimal_to_micro, AsShown, Change, ChangeAsked, Correction, CorrectionFields,
    RecordedPrice, SessionRecordings, SessionRemoval, TypedTransaction,
};
pub use named_request::{
    DividendAmount, FreeShares, InterestCredit, PriceAt, Recording, StockSplit, Target, Trade,
    TradeAmount, WriteOff,
};
pub use named_transfer::ensure_taken;
pub use orchestrator::{
    DraftKind, HoldingTransactionUseCase, OpeningBalanceDraft, OpeningBalancePreview, SplitSize,
    StockSplitDraft, StockSplitPreview, TransactionDraft, TransactionPreview,
};
