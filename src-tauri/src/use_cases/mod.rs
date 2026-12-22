//! Application use cases layer.
//!
//! Cross-cutting application use cases that orchestrate multiple bounded
//! contexts or platform capabilities.

/// Account Fee: a charge the bank takes from an account's cash (AFE).
pub mod account_fee;
/// Account Performance: recompute-on-read per-period values and Simple Dietz metrics (PRF spec, ADR-013).
pub mod account_performance;
/// The whole portfolio saved to one file, and restored from one or from a kept copy (BAK spec).
pub mod backup;
/// CSV import: a broker's export read through an import mapper and previewed (IMP).
pub mod csv_import;
/// Data export: every account, asset, transaction and price as CSV or JSON (EXP).
pub mod data_export;
/// Fee generation: lazy catch-up management fee deduction across all active schedules (FEE-040+).
pub mod fee_generation;
/// Global Performance: portfolio-wide performance aggregated in the reference currency (GPF spec).
pub mod global_performance;
/// Market data: the prices and the currency rates fetched from the providers, what they cover
/// and how fresh they are (MKT, FXR, SPF).
pub mod market_data;
/// The portfolio theme: the accounts, the assets and the profiles created, read, archived and
/// deleted, and the first steps (#1263).
pub mod portfolio;
/// Problem report (REP): what a user tells the maintainer, handed to their email program.
pub mod problem_report;
/// Share exchange: one asset given for another within an account, its cost moved (SHX spec).
pub mod share_exchange;
/// Shared stateless valuation helpers reused across performance/summary use cases — owned by neither.
pub mod shared;
/// The transaction theme: one use case per transaction family (#1253).
pub mod transaction;
/// Transfer: a holding moved from one account to another at its cost (TRF spec).
pub mod transfer;
/// Application auto-update: detection, download, and installation (UPD spec).
#[cfg(feature = "app")]
pub mod update_checker;
