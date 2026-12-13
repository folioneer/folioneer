//! Core system utilities and shared components.

/// Application-wide event system.
pub mod event_bus;
pub use event_bus::{Event, SideEffectEventBus};

/// SQLite database connection and migrations.
mod db;
pub use db::{Database, MigrationFailure};

/// The copies of the portfolio made at each change of version (UPD-032).
mod portfolio_copy;

/// Cross-context cash constants (CSH-014, CSH-017).
pub mod cash;

/// Logging infrastructure and frontend log bridge.
pub mod logger;
pub use logger::{BACKEND, FRONTEND};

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
