//! Core system utilities and shared components.

/// Application-wide event system.
pub mod event_bus;
pub use event_bus::{Event, SideEffectEventBus};

/// SQLite database connection and migrations.
mod db;
pub use db::Database;

/// The copies of the portfolio made at each change of version (UPD-032).
mod portfolio_copy;

/// The portfolio saved whole, and replaced whole by another (BAK).
mod portfolio_store;
pub use portfolio_store::{
    Candidate, CandidateRefused, CopyOrigin, KeptFile, PortfolioStore, PortfolioSummary,
    ReplaceRefused,
};
/// The data folder around the portfolio: the copies kept, the portfolios put aside.
mod portfolio_folder;
/// The portfolio a newer version changed, replaced before it is open (UPD-040, BAK-029).
mod unopened_portfolio;
pub use unopened_portfolio::UnopenedPortfolio;
/// What stopped the portfolio from opening, as the window is told (UPD-018).
mod start_failure;
pub use start_failure::StartFailure;
/// What a way back to another version leaves on this computer (UPD-043, UPD-047).
mod way_back;
pub use way_back::{FailedUpdate, RestoredAtStart, UpdateStep, WayBack};
/// What a replacement may take the portfolio's place from (BAK-022, BAK-025).
mod portfolio_candidate;

/// Cross-context cash constants (CSH-014).
pub mod cash;

/// Logging infrastructure and frontend log bridge.
pub mod logger;
pub use logger::{BACKEND, FRONTEND};
/// The log kept line by line, its values apart (REP-010).
pub mod log_lines;

/// The date taken as today (DEM-017).
pub mod today;
pub use today::today;
pub(crate) use today::{this_computers_day, this_computers_moment};

/// Specta type serialization documentation.
pub mod specta_types;

/// Tauri-Specta builder configuration.
#[cfg(feature = "app")]
mod specta_builder;
#[cfg(all(feature = "app", debug_assertions))]
pub(crate) use specta_builder::export_bindings_at_start;
#[cfg(feature = "app")]
pub use specta_builder::{bindings_path, create_specta_builder, export_bindings};
