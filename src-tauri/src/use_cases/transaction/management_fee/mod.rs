//! Management fee use case: a one-off fee taken in units from a held asset (FEE-020 to
//! FEE-029), from the window and by name for the agent (AGT-066).

/// Tauri command handlers (`record_management_fee`, `preview_management_fee`).
#[cfg(feature = "app")]
mod api;
/// What the use case refuses (FEE-011, FEE-012).
mod error;
/// The free function the agent calls (AGT-066).
mod headless_api;
/// The fee recorded and previewed.
mod orchestrator;

#[cfg(feature = "app")]
pub use api::*;
pub use error::{AgentManagementFeeError, ManagementFeeError, ManagementFeeTask};
pub use headless_api::{record_named_management_fee, ManagementFee};
pub use orchestrator::ManagementFeeUseCase;
