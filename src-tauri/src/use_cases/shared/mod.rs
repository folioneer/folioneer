//! What several use cases share — owned by none of them. This module is support
//! infrastructure, not a use case: it holds the stateless cross-context valuation primitives (portfolio value as of a
//! date, the calendar period series, FX-rate pre-resolution, Simple Dietz metrics)
//! and the single-account performance series engine that `account_performance`,
//! `account_summary` and `global_performance` compose, so no use case has to
//! import from another (B18).

/// The account summaries and their portfolio total over a set of accounts (ACC-021, ACC-027),
/// read by `account_summary` and `profile_overview`.
pub mod account_summaries;
/// The fraction sent with a split, free shares or a share exchange (FRA-024), read by
/// `holding_transaction` and `share_exchange`.
pub mod fraction_part;
/// The cross-account performance aggregation in the reference currency (GPF-012–041), read by
/// `global_performance` and `profile_overview`.
pub mod global_performance;
/// Global Value arithmetic (PMV-023) shared by `account_summary` and the Price
/// Movement report so the two never diverge into separate valuation paths.
pub mod global_value;
pub mod performance;
/// The yearly and the monthly rows of `performance`.
mod performance_periods;
/// MKT-231 — the reported splits an account holding the asset has not recorded, read by
/// `account_details` and the agent connection.
pub mod unrecorded_split;
pub mod valuation;
