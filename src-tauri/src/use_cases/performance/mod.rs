//! The performance theme: what an account, or the whole portfolio, gained over each period.

/// Account Performance: recompute-on-read per-period values and Simple Dietz metrics (PRF spec, ADR-013).
pub mod account_performance;
/// Global Performance: portfolio-wide performance aggregated in the reference currency (GPF spec).
pub mod global_performance;
