//! The correction and the removal for the AI agent, on what an agent recorded (AGT-050 to AGT-053)
//! and on what the owner typed (AGT-080, AGT-087): what `api.rs` is to the window.

use super::{
    AsShown, Change, ChangeAsked, CorrectionFields, CorrectionUseCase, SessionRecordings,
    SessionRemoval, TypedTransaction,
};
use crate::context::account::{AccountError, Transaction, WriteOffReason};
use crate::use_cases::transaction::shared::{Previewed, Refusal};

/// AGT-050 — the transaction an agent recorded, or why it is not one.
pub async fn agent_recording(
    uc: &CorrectionUseCase,
    transaction_id: &str,
) -> Result<Transaction, Refusal> {
    uc.recorded_by_an_agent(transaction_id).await
}

/// AGT-050 — removes a transaction an agent recorded.
pub async fn cancel_agent_recording(
    uc: &CorrectionUseCase,
    transaction_id: &str,
) -> Result<Transaction, Refusal> {
    uc.cancel_recorded_by_agent(transaction_id).await
}

/// AGT-050 — corrects a transaction an agent recorded: what `change` leaves out stays.
pub async fn correct_agent_recording(
    uc: &CorrectionUseCase,
    transaction_id: &str,
    change: Change,
    reason: Option<WriteOffReason>,
) -> Result<Transaction, Refusal> {
    uc.correct_recorded_by_agent(transaction_id, change, reason)
        .await
}

/// AGT-072 — what `correct_agent_recording` would do, nothing written.
pub async fn preview_agent_correction(
    uc: &CorrectionUseCase,
    transaction_id: &str,
    change: Change,
    reason: Option<WriteOffReason>,
) -> Result<Previewed, Refusal> {
    uc.preview_correction_by_agent(transaction_id, change, reason)
        .await
}

/// AGT-080 — the transaction the owner typed, or why it is not one.
pub async fn typed_transaction(
    uc: &CorrectionUseCase,
    transaction_id: &str,
) -> Result<TypedTransaction, Refusal> {
    uc.typed_by_owner(transaction_id).await
}

/// AGT-080 — the transaction the owner typed that an agent asks to remove, refused before the
/// owner is asked when the window's removal is.
pub async fn removable_transaction(
    uc: &CorrectionUseCase,
    transaction_id: &str,
) -> Result<TypedTransaction, Refusal> {
    uc.removable_by_owner(transaction_id).await
}

/// AGT-081 — removes, on the owner's yes, the transaction as it was `shown`.
pub async fn remove_as_shown(
    uc: &CorrectionUseCase,
    transaction_id: &str,
    shown: &AsShown,
) -> Result<Transaction, Refusal> {
    uc.remove_typed_by_owner(transaction_id, shown).await
}

/// AGT-087 — what a change an agent asks of the owner would make, checked, nothing written.
pub async fn change_to_ask(
    uc: &CorrectionUseCase,
    transaction_id: &str,
    change: Change,
) -> Result<ChangeAsked, Refusal> {
    uc.ask_change_of_typed(transaction_id, change).await
}

/// AGT-088 — changes, on the owner's yes, the transaction as it was `shown`.
pub async fn change_as_shown(
    uc: &CorrectionUseCase,
    transaction_id: &str,
    shown: &AsShown,
    fields: CorrectionFields,
) -> Result<Transaction, Refusal> {
    uc.change_typed_by_owner(transaction_id, shown, fields)
        .await
}

/// AGT-052 — how many transactions the session recorded, and the last one.
pub async fn session_recordings(
    uc: &CorrectionUseCase,
    session: &str,
) -> Result<SessionRecordings, AccountError> {
    uc.recorded_in_session(session).await
}

/// AGT-053 — removes what the session recorded; what a later transaction needs is kept.
pub async fn remove_session_recordings(
    uc: &CorrectionUseCase,
    session: &str,
) -> Result<SessionRemoval, AccountError> {
    uc.remove_recorded_in_session(session).await
}
