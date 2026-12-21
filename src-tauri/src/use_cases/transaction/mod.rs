//! The transaction theme: the use cases that record, correct and preview an operation on an
//! account, one per transaction family, and what they share.

/// Cash: the deposit and the withdrawal (CSH-022, CSH-032).
pub mod cash;
/// Holding transaction: unified cross-BC orchestrators for buy/sell/correct/cancel/open (TRX, SEL, CSH).
pub mod holding_transaction;
/// Management fee: a one-off fee taken in units (FEE-020).
pub mod management_fee;
/// What the theme's use cases share.
pub mod shared;
