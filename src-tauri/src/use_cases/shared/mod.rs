//! What several use cases share — owned by none of them. This module is support
//! infrastructure, not a use case: it holds the stateless cross-context valuation primitives (portfolio value as of a
//! date, the calendar period series, FX-rate pre-resolution, Simple Dietz metrics)
//! and the single-account performance series engine that `account_performance`,
//! `account_summary` and `global_performance` compose, so no use case has to
//! import from another (B18).

/// The AI agents a restore or another profile disconnects (BAK-027, AGT-100D).
pub mod agents_connected;
/// What the agent and the command line ask by name, turned into what a use case takes (CLI-011).
pub mod by_name;
/// A date typed at the edge, with the day it is entered on (TRX-020).
pub(crate) mod entered_today;
/// The cross-account performance aggregation in the reference currency (GPF-012–041), read by
/// `global_performance` and `profile_overview`.
pub mod global_performance;
/// Global Value arithmetic (PMV-023) shared by `account_summary` and the Price
/// Movement report so the two never diverge into separate valuation paths.
pub mod global_value;
/// The account and the asset named by what was typed (CLI-011).
pub mod name_lookup;
pub mod performance;
/// The bridge from one period's value to the next.
mod performance_bridge;
/// The yearly and the monthly rows of `performance`.
mod performance_periods;
/// The rate that converts what an account holds (FXR-035, FXR-038).
pub(crate) mod usable_rate;
pub mod valuation;
