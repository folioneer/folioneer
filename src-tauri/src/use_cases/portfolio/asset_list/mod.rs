//! Asset list use case: what the list of assets tells of each beside its own fields, read
//! across the assets and the accounts that hold them (AST-045).

#[cfg(feature = "app")]
mod api;
mod orchestrator;

#[cfg(feature = "app")]
pub use api::*;
pub use orchestrator::*;
