//! Transfer use case: a holding moved from one account to another at its cost, or cash
//! moved from one account's cash to another's (TRF).
//!
//! Checks the asset in the asset context and resolves the default rate in the currency
//! context, then lets the account context place both sides in one write.

/// AGT-065E to AGT-065H — a cash transfer an agent records, corrects or previews.
mod agent_cash_transfer;
/// Tauri command handlers for the transfer.
#[cfg(feature = "app")]
mod api;
/// AGT-094 to AGT-097 — a withdrawal and a deposit replaced with the cash transfer they
/// stand for.
mod cash_replacement;
/// Use-case-owned typed errors (composite + application leaf).
mod error;
/// The free functions the agent calls (AGT-065A, AGT-065E).
mod headless_api;
/// Cross-BC orchestrator.
mod orchestrator;
/// AGT-090 / AGT-091 — four transactions the owner typed replaced with the transfer they
/// stand for.
mod replacement;

#[cfg(feature = "app")]
pub use api::*;
pub use cash_replacement::{CashReplacement, TwoSteps, MOST_DAYS_APART, RATE_TOLERANCE_PERCENT};
pub use error::{TransferError, TransferTask};
pub use headless_api::{
    cash_transfer_in_place_of, correct_recorded_cash_transfer, preview_named_cash_transfer,
    preview_named_transfer, preview_recorded_cash_transfer, record_named_cash_transfer,
    record_named_transfer, recorded_transfer, refusal_from_transfer, replace_with_asked,
    transfer_in_place_of, CashTransferByName, NamedTransfer, TransferByName, TransferSide,
};
pub use orchestrator::{
    AgentTransferError, CashTransferEntry, CashTransferPreview, TransferFigures, TransferUseCase,
};
pub use replacement::{AskedReplacement, Replacement, ReplacementError};
