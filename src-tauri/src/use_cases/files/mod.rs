//! The files theme: the use cases that bring the portfolio in or out through a file.

/// The whole portfolio saved to one file, and restored from one or from a kept copy (BAK spec).
pub mod backup;
/// CSV import: a broker's export read through an import mapper and previewed (IMP).
pub mod csv_import;
/// Data export: every account, asset, transaction and price as CSV or JSON (EXP).
pub mod data_export;
