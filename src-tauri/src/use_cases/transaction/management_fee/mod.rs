//! Management fee use case: a one-off fee taken in units from a held asset (FEE-020 to
//! FEE-029), from the window and by name for the agent (AGT-066).

/// Tauri command handlers (`record_management_fee`, `preview_management_fee`).
#[cfg(feature = "app")]
mod api;
/// What the use case refuses (FEE-011, FEE-012).
mod error;
/// A fee named by what an agent typed (AGT-066).
mod named;
/// The fee recorded and previewed.
mod orchestrator;

#[cfg(feature = "app")]
pub use api::*;
pub use error::{ManagementFeeError, ManagementFeeTask};
pub use named::ManagementFee;
pub use orchestrator::ManagementFeeUseCase;
