//! The demo (DEM): an invented portfolio shipped with the application, opened read-only in
//! place of the user's and left again.

/// The demo's commands.
#[cfg(feature = "app")]
pub(crate) mod api;
mod dataset;
/// The demo's errors on the wire.
pub(crate) mod error;
/// What still runs while the demo is open.
pub(crate) mod guard;
/// Opening and leaving the demo.
pub(crate) mod orchestrator;
mod services;
/// The portfolio in use.
pub(crate) mod switch;

#[cfg(feature = "app")]
pub(crate) use api::*;
pub(crate) use error::DemoRefusal;
pub(crate) use orchestrator::DemoPortfolio;
pub(crate) use switch::PortfolioSwitch;
