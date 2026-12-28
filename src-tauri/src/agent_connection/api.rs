// Allow unreachable lint as tauri::command and specta::specta macros generate false positives
#![allow(clippy::unreachable)]

//! The window's commands over the agent connection (AGT-022, AGT-032 to AGT-036, AGT-053):
//! the owner's setting, the answer to a connection request or to a session's requests
//! (AGT-081, AGT-088, AGT-091, AGT-111), the disconnect, and the removal of what a session recorded.

use std::path::PathBuf;
use std::sync::Arc;

use serde::Serialize;
use specta::Type;
use tauri::{AppHandle, State};

use super::channel;
use super::claude_desktop_file;
use super::gate::{
    answer_archiving, answer_change, answer_removal, answer_replacement, AgentGate, AnswerRefused,
    GateError,
};
use super::requests::{
    AgentConnectionRequest, ArchivingRequest, ChangeRequest, RemovalRequest, ReplacementRequest,
};
use super::sessions::AgentSession;
use crate::core::BACKEND;
use crate::shared::infrastructure::program_path::program_path;
use crate::use_cases::transaction::correction::{
    remove_session_recordings, session_recordings, CorrectionUseCase, SessionRemoval,
};
use crate::use_cases::transaction::transfer::TransferUseCase;
use crate::AppState;

/// Failures of the agent connection commands.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Type)]
#[serde(tag = "code")]
pub(crate) enum AgentConnectionError {
    /// This system has no agent connection yet (AGT-023).
    #[error("The agent connection is not available on this system")]
    NoAgentChannel,
    /// The setting or the channel could not be written; the cause is in the log.
    #[error("The agent connection could not be changed")]
    AgentChannelFailed,
    /// The request was already answered, or its agent client went away.
    #[error("No such connection request")]
    ConnectionRequestGone,
    /// The session already ended.
    #[error("No such agent session")]
    SessionAlreadyEnded,
    /// The removal request was already answered, or its session ended (AGT-081).
    #[error("No such removal request")]
    RemovalRequestGone,
    /// The deletion refused to remove the transaction (AGT-081): `reason` is its code.
    #[error("The transaction could not be removed")]
    TransactionNotRemoved {
        /// The deletion's code.
        reason: String,
    },
    /// The change request was already answered, or its session ended (AGT-088).
    #[error("No such change request")]
    ChangeRequestGone,
    /// The correction refused to change the transaction (AGT-088): `reason` is its code.
    #[error("The transaction could not be changed")]
    TransactionNotChanged {
        /// The correction's code.
        reason: String,
    },
    /// The replacement request was already answered, or its session ended (AGT-091).
    #[error("No such replacement request")]
    ReplacementRequestGone,
    /// A yes replaced nothing (AGT-091): `reason` is the code the agent is given.
    #[error("The transactions could not be replaced")]
    TransactionsNotReplaced {
        /// The code the agent is given.
        reason: String,
    },
    /// The archiving request was already answered, or its session ended (AGT-111).
    #[error("No such archiving request")]
    ArchivingRequestGone,
    /// A yes left the account as it was (AGT-111): `reason` is the code the agent is given.
    #[error("The account could not be archived or unarchived")]
    ArchivingNotDone {
        /// The code the agent is given.
        reason: String,
    },
    /// The system does not say where this program is; the cause is in the log.
    #[error("The path of the program could not be read")]
    ProgramPathUnknown,
    /// The portfolio could not be read or written; the cause is in the log.
    #[error("The portfolio could not be read or written")]
    DatabaseError,
}

impl AgentConnectionError {
    /// The owner's answer to a removal request that did nothing (AGT-081).
    fn of_removal(refused: AnswerRefused) -> Self {
        match refused {
            AnswerRefused::Gone => Self::RemovalRequestGone,
            AnswerRefused::NotDone { reason } => Self::TransactionNotRemoved { reason },
            AnswerRefused::Unreadable => Self::DatabaseError,
        }
    }

    /// The owner's answer to a replacement request that did nothing (AGT-091).
    fn of_replacement(refused: AnswerRefused) -> Self {
        match refused {
            AnswerRefused::Gone => Self::ReplacementRequestGone,
            AnswerRefused::NotDone { reason } => Self::TransactionsNotReplaced { reason },
            AnswerRefused::Unreadable => Self::DatabaseError,
        }
    }

    /// The owner's answer to an archiving request that did nothing (AGT-111).
    fn of_archiving(refused: AnswerRefused) -> Self {
        match refused {
            AnswerRefused::Gone => Self::ArchivingRequestGone,
            AnswerRefused::NotDone { reason } => Self::ArchivingNotDone { reason },
            AnswerRefused::Unreadable => Self::DatabaseError,
        }
    }

    /// The owner's answer to a change request that did nothing (AGT-088).
    fn of_change(refused: AnswerRefused) -> Self {
        match refused {
            AnswerRefused::Gone => Self::ChangeRequestGone,
            AnswerRefused::NotDone { reason } => Self::TransactionNotChanged { reason },
            AnswerRefused::Unreadable => Self::DatabaseError,
        }
    }
}

impl From<GateError> for AgentConnectionError {
    fn from(error: GateError) -> Self {
        match error {
            GateError::Unavailable => Self::NoAgentChannel,
            GateError::Failed => Self::AgentChannelFailed,
        }
    }
}

/// What the window shows of the agent connection (AGT-036).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub(crate) struct AgentConnectionState {
    /// Whether this system has an agent connection (AGT-023).
    pub available: bool,
    /// Whether the owner allows agents to connect (AGT-022).
    pub allowed: bool,
    /// The user this application runs as — the only one whose programs can connect
    /// (AGT-021); absent when the system does not say.
    pub user: Option<String>,
    /// The agent clients waiting for the owner's answer, oldest first.
    pub requests: Vec<AgentConnectionRequest>,
    /// The agent clients connected, oldest first.
    pub sessions: Vec<AgentSession>,
    /// The removal requests waiting for the owner's answer, oldest first (AGT-081).
    pub removals: Vec<RemovalRequest>,
    /// The change requests waiting for the owner's answer, oldest first (AGT-088); they
    /// share one order with the removal requests.
    pub changes: Vec<ChangeRequest>,
    /// The replacement requests waiting for the owner's answer, oldest first (AGT-091); they
    /// share one order with the removal and change requests.
    pub replacements: Vec<ReplacementRequest>,
    /// The archiving requests waiting for the owner's answer, oldest first (AGT-111); they
    /// share one order with the other requests.
    pub archivings: Vec<ArchivingRequest>,
}

/// The state of `gate`, as the window reads it.
pub(crate) fn state_of(gate: &AgentGate) -> AgentConnectionState {
    AgentConnectionState {
        available: channel::AVAILABLE,
        allowed: gate.is_allowed(),
        user: std::env::var("USER")
            .or_else(|_| std::env::var("USERNAME"))
            .ok()
            .filter(|user| !user.trim().is_empty()),
        requests: gate.connections().requests(),
        sessions: gate.connections().sessions(),
        removals: gate.connections().removals(),
        changes: gate.connections().changes(),
        replacements: gate.connections().replacements(),
        archivings: gate.connections().archivings(),
    }
}

/// AGT-036 — the setting, who asks to connect and who is connected. Infallible: it reads
/// what the application holds in memory.
#[tauri::command]
#[specta::specta]
pub(crate) fn get_agent_connection_state(gate: State<'_, Arc<AgentGate>>) -> AgentConnectionState {
    state_of(&gate)
}

/// #865 — what an AI agent client is told to reach this application.
#[derive(Debug, Serialize, Type)]
pub(crate) struct AgentProgram {
    /// The file it starts with `--mcp`, for the settings to write in what the owner copies.
    path: String,
    /// #1555 — the address of the file that connects Claude Desktop, for an installation it serves.
    claude_desktop_file: Option<String>,
}

/// #865 — this application's program, as the settings tell an AI agent client of it.
#[tauri::command]
#[specta::specta]
pub(crate) fn get_agent_program(app: AppHandle) -> Result<AgentProgram, AgentConnectionError> {
    let path = path_text(program_path())?;
    let package = app.package_info();
    let claude_desktop_file = claude_desktop_file::address(
        &path,
        dirs::home_dir().as_deref(),
        &package.name,
        &package.version.to_string(),
    );
    Ok(AgentProgram {
        path,
        claude_desktop_file,
    })
}

/// The path as text: one the system does not say, or that is no text, is refused.
fn path_text(path: anyhow::Result<PathBuf>) -> Result<String, AgentConnectionError> {
    path.and_then(|path| {
        path.into_os_string()
            .into_string()
            .map_err(|_| anyhow::anyhow!("the program's path is no text"))
    })
    .map_err(|error| {
        tracing::error!(target: BACKEND, err = ?error, "the program's path could not be read");
        AgentConnectionError::ProgramPathUnknown
    })
}

/// AGT-022 — the owner allows or stops allowing agents to connect.
#[tauri::command]
#[specta::specta]
pub(crate) async fn set_agents_allowed(
    gate: State<'_, Arc<AgentGate>>,
    allowed: bool,
) -> Result<AgentConnectionState, AgentConnectionError> {
    gate.allow(allowed)?;
    Ok(state_of(&gate))
}

/// AGT-032 — the owner's answer to a connection request.
#[tauri::command]
#[specta::specta]
pub(crate) fn answer_agent_connection(
    gate: State<'_, Arc<AgentGate>>,
    request_id: u32,
    allow: bool,
) -> Result<(), AgentConnectionError> {
    if gate.connections().answer(request_id, allow) {
        Ok(())
    } else {
        Err(AgentConnectionError::ConnectionRequestGone)
    }
}

/// AGT-081 — the owner's answer to a removal request: removing the transaction through the
/// deletion of the window, or refusing. The agent that asked is told what became of it.
#[tauri::command]
#[specta::specta]
pub(crate) async fn answer_removal_request(
    gate: State<'_, Arc<AgentGate>>,
    correction: State<'_, CorrectionUseCase>,
    request_id: u32,
    remove: bool,
) -> Result<(), AgentConnectionError> {
    answer_removal(gate.connections(), &correction, request_id, remove)
        .await
        .map_err(AgentConnectionError::of_removal)
}

/// AGT-088 — the owner's answer to a change request: changing the transaction through the
/// correction of the window, or refusing. The agent that asked is told what became of it.
#[tauri::command]
#[specta::specta]
pub(crate) async fn answer_change_request(
    gate: State<'_, Arc<AgentGate>>,
    correction: State<'_, CorrectionUseCase>,
    request_id: u32,
    change: bool,
) -> Result<(), AgentConnectionError> {
    answer_change(gate.connections(), &correction, request_id, change)
        .await
        .map_err(AgentConnectionError::of_change)
}

/// AGT-091 — the owner's answer to a replacement request: removing the four transactions and
/// recording the transfer in one write, or refusing. The agent that asked is told what
/// became of it.
#[tauri::command]
#[specta::specta]
pub(crate) async fn answer_replacement_request(
    gate: State<'_, Arc<AgentGate>>,
    transfers: State<'_, TransferUseCase>,
    request_id: u32,
    replace: bool,
) -> Result<(), AgentConnectionError> {
    answer_replacement(gate.connections(), &transfers, request_id, replace)
        .await
        .map_err(AgentConnectionError::of_replacement)
}

/// AGT-111 — the owner's answer to an archiving request: archiving or unarchiving the account
/// through the window's rules, or refusing. The agent that asked is told what became of it.
#[tauri::command]
#[specta::specta]
pub(crate) async fn answer_archiving_request(
    gate: State<'_, Arc<AgentGate>>,
    state: State<'_, AppState>,
    request_id: u32,
    accept: bool,
) -> Result<(), AgentConnectionError> {
    answer_archiving(
        gate.connections(),
        &state.account_service,
        request_id,
        accept,
    )
    .await
    .map_err(AgentConnectionError::of_archiving)
}

/// AGT-034 — the owner disconnects an agent client.
#[tauri::command]
#[specta::specta]
pub(crate) fn disconnect_agent(
    gate: State<'_, Arc<AgentGate>>,
    session_id: u32,
) -> Result<(), AgentConnectionError> {
    if gate.connections().end(session_id) {
        Ok(())
    } else {
        Err(AgentConnectionError::SessionAlreadyEnded)
    }
}

/// AGT-053 — the owner removes everything a connected agent's session recorded, and
/// nothing else. A recording a later transaction depends on is kept and counted.
#[tauri::command]
#[specta::specta]
pub(crate) async fn remove_agent_recordings(
    gate: State<'_, Arc<AgentGate>>,
    correction: State<'_, CorrectionUseCase>,
    session_id: u32,
) -> Result<SessionRemoval, AgentConnectionError> {
    let session = gate
        .connections()
        .key_of(session_id)
        .ok_or(AgentConnectionError::SessionAlreadyEnded)?;
    let removal = remove_session_recordings(&correction, &session).await;
    // Whatever became of the removal, the window is told what is left.
    match session_recordings(&correction, &session).await {
        Ok(left) => gate.connections().recordings_are(
            session_id,
            left.count,
            left.last.map(super::tools::last_recording),
        ),
        Err(error) => {
            tracing::error!(target: BACKEND, session = session_id, err = ?error, "remove_agent_recordings: what is left could not be counted");
        }
    }
    removal.map_err(|error| {
        tracing::error!(target: BACKEND, session = session_id, err = ?error, "remove_agent_recordings: the removal failed");
        AgentConnectionError::DatabaseError
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // The wire shape of the errors is `{ "code": … }`, as the error model asks.
    #[test]
    fn the_errors_serialise_with_a_code() {
        for (error, code) in [
            (
                AgentConnectionError::from(GateError::Unavailable),
                "NoAgentChannel",
            ),
            (
                AgentConnectionError::from(GateError::Failed),
                "AgentChannelFailed",
            ),
            (
                AgentConnectionError::ConnectionRequestGone,
                "ConnectionRequestGone",
            ),
            (
                AgentConnectionError::SessionAlreadyEnded,
                "SessionAlreadyEnded",
            ),
            (
                AgentConnectionError::RemovalRequestGone,
                "RemovalRequestGone",
            ),
            (AgentConnectionError::ChangeRequestGone, "ChangeRequestGone"),
        ] {
            assert_eq!(
                serde_json::to_value(&error).expect("json"),
                json!({ "code": code })
            );
        }
        // AGT-081 — a deletion that refused carries its own code.
        assert_eq!(
            serde_json::to_value(AgentConnectionError::TransactionNotRemoved {
                reason: "CascadingOversell".to_string()
            })
            .expect("json"),
            json!({ "code": "TransactionNotRemoved", "reason": "CascadingOversell" })
        );
        // AGT-088 — a correction that refused carries its own code.
        assert_eq!(
            serde_json::to_value(AgentConnectionError::TransactionNotChanged {
                reason: "TransactionChanged".to_string()
            })
            .expect("json"),
            json!({ "code": "TransactionNotChanged", "reason": "TransactionChanged" })
        );
    }

    // #865 — the path is given as it is; one that cannot be written as text, or that the
    // system does not say, is refused rather than altered.
    #[test]
    fn the_program_path_is_given_whole_or_refused() {
        assert_eq!(
            path_text(Ok(PathBuf::from("/opt/My apps/Folioneer.AppImage"))),
            Ok("/opt/My apps/Folioneer.AppImage".to_string())
        );
        assert_eq!(
            path_text(Err(anyhow::anyhow!("no such process"))),
            Err(AgentConnectionError::ProgramPathUnknown)
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_program_path_that_is_no_text_is_refused() {
        use std::os::unix::ffi::OsStringExt;
        let path = std::ffi::OsString::from_vec(b"/opt/\xff/folioneer".to_vec());

        assert_eq!(
            path_text(Ok(PathBuf::from(path))),
            Err(AgentConnectionError::ProgramPathUnknown)
        );
    }
}
