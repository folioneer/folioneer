//! Account Details use case: cross-context read orchestrating account + asset data (B18).

#[cfg(feature = "app")]
mod api;
mod headless_api;
mod orchestrator;
mod unrecorded_split;

#[cfg(feature = "app")]
pub use api::*;
pub use headless_api::read_account_details;
pub use orchestrator::*;
pub use unrecorded_split::UnrecordedSplit;
