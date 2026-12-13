//! Core system utilities and shared components.

/// Application-wide event system.
pub mod event_bus;
pub use event_bus::{Event, SideEffectEventBus};

/// SQLite database connection and migrations.
mod db;
pub use db::{Database, MigrationFailure};

/// The copies of the portfolio made at each change of version (UPD-032).
mod portfolio_copy;

/// The portfolio saved whole, and replaced whole by another (BAK).
mod portfolio_store;
pub use portfolio_store::{
    Candidate, CandidateRefused, CopyOrigin, KeptFile, PortfolioStore, PortfolioSummary,
    ReplaceRefused,
};
/// What a replacement may take the portfolio's place from (BAK-022, BAK-025).
mod portfolio_candidate;

/// Cross-context cash constants (CSH-014, CSH-017).
pub mod cash;

/// Logging infrastructure and frontend log bridge.
pub mod logger;
pub use logger::{BACKEND, FRONTEND};
/// The log kept line by line, its values apart (REP-010).
pub mod log_lines;

/// The date a read takes as today (DEM-017).
pub mod today;
pub use today::today;

/// Specta type serialization documentation.
pub mod specta_types;

/// Tauri-Specta builder configuration.
#[cfg(feature = "app")]
mod specta_builder;
#[cfg(feature = "app")]
pub use specta_builder::create_specta_builder;
