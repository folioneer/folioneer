//! Application use cases layer.
//!
//! Cross-cutting application use cases that orchestrate multiple bounded
//! contexts or platform capabilities.

/// Account Creation: seeds the per-currency Cash Asset + the account's 0-balance Cash Holding at creation (ACC-025, CSH-010/012).
pub mod account_creation;
/// Account Deletion: pre-deletion summary of holdings and transactions (ACC-020).
pub mod account_deletion;
/// Account Details: cross-context read of holdings + asset metadata (ACD feature),
/// live or reconstructed as of a past date.
pub mod account_details;
/// Account Fee: a charge the bank takes from an account's cash (AFE).
pub mod account_fee;
/// Account Performance: recompute-on-read per-period values and Simple Dietz metrics (PRF spec, ADR-013).
pub mod account_performance;
/// Account Summary: per-account global value for the Accounts list (ACC-021).
pub mod account_summary;
/// Archive asset: guards archiving against active holdings across bounded contexts (OQ-6).
pub mod archive_asset;
/// Asset price auto-fetch: retrieves prices from the build's External provider on launch and user demand (MKT-100+).
pub mod asset_price_fetch;
/// Asset Web Lookup: OpenFIGI search to pre-fill the Add Asset form (WEB).
pub mod asset_web_lookup;
/// The whole portfolio saved to one file, and restored from one or from a kept copy (BAK spec).
pub mod backup;
/// What this build can do, read by the interface (MKT-211).
pub mod capabilities;
/// CSV import: a broker's export read through an import mapper and previewed (IMP).
pub mod csv_import;
/// Data export: every account, asset, transaction and price as CSV or JSON (EXP).
pub mod data_export;
/// Delete asset: guards hard-deletion against existing transactions.
pub mod delete_asset;
/// Fee generation: lazy catch-up management fee deduction across all active schedules (FEE-040+).
pub mod fee_generation;
/// First steps: which of a new portfolio's steps are done, read as it stands (FST).
pub mod first_steps;
/// Global Performance: portfolio-wide performance aggregated in the reference currency (GPF spec).
pub mod global_performance;
/// Holding transaction: unified cross-BC orchestrators for buy/sell/correct/cancel/open (TRX, SEL, CSH).
pub mod holding_transaction;
/// Why this installation's last fetch left each asset unpriced (MKT-221).
pub mod price_fetch_failures;
/// Price freshness: newest price date among held assets and the last fetch on this device (MKT-200–203).
pub mod price_freshness;
/// Price history backfill of one holding over the period the account held it (MKT-190–199).
pub mod price_history_backfill;
/// The External provider chosen on this computer (MKT-214).
pub mod price_provider_choice;
/// Problem report (REP): what a user tells the maintainer, handed to their email program.
pub mod problem_report;
/// An account moved into another profile, checked against the profiles (PFL-031).
pub mod profile_move;
/// Every profile with its own figures, never added across profiles (PFL-055).
pub mod profile_overview;
/// Historical exchange-rate backfill for every persisted pair (FXR-110–114).
pub mod rate_history_backfill;
/// Launch rate refresh for every persisted pair, in every build (FXR-075).
pub mod rate_refresh;
/// Scheduled Price Fetch: daily download of closing prices and exchange rates, even while the app is closed (SPF spec).
pub mod scheduled_fetch;
/// Share exchange: one asset given for another within an account, its cost moved (SHX spec).
pub mod share_exchange;
/// Shared stateless valuation helpers reused across performance/summary use cases — owned by neither.
pub mod shared;
/// Transfer: a holding moved from one account to another at its cost (TRF spec).
pub mod transfer;
/// Application auto-update: detection, download, and installation (UPD spec).
#[cfg(feature = "app")]
pub mod update_checker;
