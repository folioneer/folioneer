//! The demo (DEM): an invented portfolio shipped with the application, opened read-only in
//! place of the user's and left again.

/// The demo's commands.
#[cfg(feature = "app")]
pub mod api;
mod dataset;
/// The demo's errors on the wire.
pub mod error;
/// What still runs while the demo is open.
pub mod guard;
/// Opening and leaving the demo.
pub mod orchestrator;
mod services;
/// The portfolio in use.
pub mod switch;

#[cfg(feature = "app")]
pub use api::*;
pub use error::{DemoError, DemoRefusal};
pub use orchestrator::{DemoPortfolioUseCase, DemoState};
pub use switch::PortfolioSwitch;
