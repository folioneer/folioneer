//! Application use cases layer.
//!
//! Cross-cutting application use cases that orchestrate multiple bounded
//! contexts or platform capabilities.

/// The files theme: the portfolio brought in or out through a file (#1266).
pub mod files;
/// Market data: the prices and the currency rates fetched from the providers, what they cover
/// and how fresh they are (MKT, FXR, SPF).
pub mod market_data;
/// The performance theme: what an account, or the whole portfolio, gained over each period (#1264).
pub mod performance;
/// The portfolio theme: the accounts, the assets and the profiles created, read, archived and
/// deleted, and the first steps (#1263).
pub mod portfolio;
/// Problem report (REP): what a user tells the maintainer, handed to their email program.
pub mod problem_report;
/// Shared stateless valuation helpers reused across performance/summary use cases — owned by neither.
pub mod shared;
/// The transaction theme: one use case per transaction family (#1253).
pub mod transaction;
/// Application auto-update: detection, download, and installation (UPD spec).
#[cfg(feature = "app")]
pub mod update_checker;
