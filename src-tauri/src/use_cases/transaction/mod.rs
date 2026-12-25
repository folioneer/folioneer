//! The transaction theme: the use cases that record, correct and preview an operation on an
//! account, one per transaction family, and what they share.

/// Account Fee: a charge the bank takes from an account's cash (AFE).
pub mod account_fee;
/// Cash: the deposit and the withdrawal (CSH-022, CSH-032).
pub mod cash;
/// Correction: a recorded transaction corrected or removed, whoever asks (TRX-031, TRX-034).
pub mod correction;
/// Fee generation: lazy catch-up management fee deduction across all active schedules (FEE-040+).
pub mod fee_generation;
/// Fee schedule: the recurring fee schedule of a holding, once its account allows it (FEE-030).
pub mod fee_schedule;
/// Fraction: a fraction of a share sold for cash, recorded alone (FRA).
pub mod fraction;
/// Income: what a held asset pays, a dividend (DIV) or interest (INT).
pub mod income;
/// Listing: the transactions of an account and the lots of a holding, by name (AGT-070, AGT-076).
pub mod listing;
/// Management fee: a one-off fee taken in units (FEE-020).
pub mod management_fee;
/// Return of capital: capital an asset pays back, its holding's cost lowered (ROC).
pub mod return_of_capital;
/// Share exchange: one asset given for another within an account, its cost moved (SHX spec).
pub mod share_exchange;
/// What the theme's use cases share.
pub mod shared;
/// Split: a stock split (SPL) or free shares (FSD), with its Fraction when it has one.
pub mod split;
/// Trade: an opening balance, a purchase or a sale (TRX, SEL).
pub mod trade;
/// Transfer: a holding moved from one account to another at its cost (TRF spec).
pub mod transfer;
/// Write-off: a quantity that leaves a holding without proceeds (WOF).
pub mod write_off;
