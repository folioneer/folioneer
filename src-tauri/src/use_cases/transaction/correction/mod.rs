//! Correction use case: a recorded transaction corrected or removed (TRX-031, TRX-034, WOF-030),
//! whoever asks — the window, an AI agent on what an agent recorded, the owner answering an AI
//! agent.

/// What an agent corrects and removes of what an agent recorded (AGT-050).
mod agent_recording;
/// Tauri command handlers for the correction and the removal.
#[cfg(feature = "app")]
mod api;
/// What an agent changes of a transaction, by its type (AGT-050, AGT-087).
mod change;
/// The free functions the agent calls (AGT-050, AGT-080).
mod headless_api;
/// Cross-BC orchestrator.
mod orchestrator;
/// What an agent asks of a transaction the owner typed, and the owner's answer (AGT-080, AGT-087).
mod owner_request;
/// What a session recorded, read back and removed whole (AGT-052, AGT-053).
mod session;

#[cfg(feature = "app")]
pub use api::*;
pub use change::{ensure_taken, Change, ChangeAsked, Correction, CorrectionFields};
pub use headless_api::{
    agent_recording, cancel_agent_recording, change_as_shown, change_to_ask,
    correct_agent_recording, preview_agent_correction, removable_transaction, remove_as_shown,
    remove_session_recordings, session_recordings, typed_transaction,
};
pub use orchestrator::CorrectionUseCase;
pub use owner_request::{AsShown, TypedTransaction};
pub use session::{SessionRecordings, SessionRemoval};
