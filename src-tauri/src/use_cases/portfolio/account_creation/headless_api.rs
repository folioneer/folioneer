//! The creation of an account for the AI agent (AGT-068, AGT-069): what `api.rs` is to the window.

use super::AccountCreationUseCase;
use crate::context::account::{Account, AccountEntry, AccountError, AgentRecording};

/// AGT-068 — creates the account through the rules of the window, marked with the agent and its
/// session.
pub async fn create_account_by_agent(
    uc: &AccountCreationUseCase,
    asked: AccountEntry,
    mark: AgentRecording,
) -> Result<Account, AccountError> {
    uc.create_by_agent(asked, mark).await
}
