/// Account management API handlers.
#[cfg(feature = "app")]
mod api;
/// Account domain models and traits.
mod domain;
/// Flat BC error enum (`AccountError`).
mod error;
/// The free functions the agent and the command line call (AGT-040, CLI-018).
mod headless_api;
/// HNO — the holding notes.
mod holding_note_service;
/// Account repository implementations.
mod repository;
/// Account business logic service.
mod service;
/// MKT-235 to MKT-238 — the split marks: the owner's marks on reported splits.
mod split_mark_service;

#[cfg(feature = "app")]
pub use api::*;
pub use domain::*;
pub use error::AccountError;
pub use headless_api::*;
pub use holding_note_service::HoldingNoteService;
pub use repository::*;
pub use service::*;
pub use split_mark_service::SplitMarkService;
