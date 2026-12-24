//! What the portfolio use cases share — owned by none of them, so no use case has to import
//! from another (B18).

/// The account summaries and their portfolio total over a set of accounts (ACC-021, ACC-027),
/// read by `account_summary` and `profile_overview`.
pub mod account_summaries;
/// The holdings whose price is outdated, read with those summaries (MKT-209).
pub mod outdated_prices;
