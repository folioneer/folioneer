//! Holding-transaction use case.
//!
//! Single cross-context orchestrator covering every operation that mutates a `Holding`
//! through a `Transaction`: opening balance, buy, sell, correct, cancel. Injects
//! `AccountService` + `AssetService` once and shares them across all five methods.
//! Will use `ensure_cash_asset(currency)` (CSH-010 helper) once cash-tracking lands.

/// Tauri command handlers for transaction-recording operations.
#[cfg(feature = "app")]
mod api;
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
/// The accounts a transfer names, and what a change of one takes (AGT-065A, AGT-065E).
mod named_transfer;
/// Cross-BC orchestrator (one struct, one method per operation).
mod orchestrator;
/// Shared helpers used by the orchestrator.
mod shared;

#[cfg(feature = "app")]
pub use api::*;
pub use error::{
    DividendError, DividendTask, FreeSharesError, FreeSharesTask, InterestError, InterestTask,
    ManagementFeeError, ManagementFeeTask, NameLookupError, OpenHoldingError, OpenHoldingTask,
    SplitError, SplitTask, TransactionDraftError, TransactionDraftTask, WriteOffError,
    WriteOffTask,
};
pub use figures_as_text::{figures_as_text, WHOLE_NUMBERS};
pub use named_fraction::{FractionByName, RecordedLines};
pub use named_listing::{
    ListedPrices, ListedTransaction, ListedTransactions, NamedLots, PriceRead, RecordedBy,
    TransactionsAsked, PRICES_PER_PAGE, TRANSACTIONS_PER_PAGE,
};
pub use named_recording::{
    code_of, decimal, decimal_to_micro, refusal_from_account, AccountAsOf, AsShown, CashAmount,
    Change, ChangeAsked, Correction, CorrectionFields, DividendAmount, FreeShares, HeldAsOf,
    InterestCredit, ManagementFee, Previewed, PriceAt, Recorded, RecordedPrice, Recording, Refusal,
    SessionRecordings, SessionRemoval, StockSplit, Target, Trade, TradeAmount, TypedTransaction,
    WriteOff,
};
pub use named_transfer::ensure_taken;
pub use orchestrator::{
    DraftKind, HoldingTransactionUseCase, NamedTarget, OpeningBalanceDraft, OpeningBalancePreview,
    SplitSize, StockSplitDraft, StockSplitPreview, TransactionDraft, TransactionPreview,
};
