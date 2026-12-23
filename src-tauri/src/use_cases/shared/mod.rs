//! What several use cases share — owned by none of them. This module is support
//! infrastructure, not a use case: it holds the stateless cross-context valuation primitives (portfolio value as of a
//! date, the calendar period series, FX-rate pre-resolution, Simple Dietz metrics)
//! and the single-account performance series engine that `account_performance`,
//! `account_summary` and `global_performance` compose, so no use case has to
//! import from another (B18).

/// The AI agents a restore or another profile disconnects (BAK-027, AGT-100D).
pub mod agents_connected;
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
/// The bridge from one period's value to the next.
mod performance_bridge;
/// The yearly and the monthly rows of `performance`.
mod performance_periods;
pub mod valuation;
