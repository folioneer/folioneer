//! Holding-transaction use case.
//!
//! Single cross-context orchestrator covering every operation that mutates a `Holding`
//! through a `Transaction` and has no use case of its own yet: the correction, the
//! cancellation and the Fraction (#1253). Injects `AccountService` and `AssetService` once and
//! shares them across its methods.

/// Tauri command handlers for transaction-recording operations.
#[cfg(feature = "app")]
mod api;
/// What the window sends, read as the core takes it (TRX-024B).
#[cfg(feature = "app")]
mod dto_reading;
/// What an agent and the command line's JSON read: figures as decimal text.
mod figures_as_text;
/// What an agent changes of a transaction, by its type (AGT-050, AGT-087).
mod named_change;
/// A Fraction recorded on its own by what an AI agent named (AGT-065D).
mod named_fraction;
/// Listing by what a person named (AGT-070).
mod named_listing;
/// What a session corrects, removes and reads back, and a price by name (AGT-050, CLI-029).
mod named_recording;
/// The code and the sentence of a price's refusal (CLI-021).
mod named_refusal;
/// The price a person asks recorded by name (CLI-029, AGT-062).
mod named_request;
/// The accounts a transfer names, and what a change of one takes (AGT-065A, AGT-065E).
mod named_transfer;
/// Cross-BC orchestrator (one struct, one method per operation).
mod orchestrator;

#[cfg(feature = "app")]
pub use api::*;
pub use figures_as_text::{figures_as_text, WHOLE_NUMBERS};
pub use named_fraction::FractionByName;
pub use named_listing::{
    ListedPrices, ListedTransaction, ListedTransactions, NamedLots, PriceRead, RecordedBy,
    TransactionsAsked, PRICES_PER_PAGE, TRANSACTIONS_PER_PAGE,
};
pub use named_recording::{
    decimal, decimal_to_micro, AsShown, Change, ChangeAsked, Correction, CorrectionFields,
    RecordedPrice, SessionRecordings, SessionRemoval, TypedTransaction,
};
pub use named_request::PriceAt;
pub use named_transfer::ensure_taken;
pub use orchestrator::HoldingTransactionUseCase;
