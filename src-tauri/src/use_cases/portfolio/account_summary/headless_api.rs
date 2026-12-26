//! The accounts' summaries for the AI agent (AGT-040): what `api.rs` is to the window.

use super::{AccountSummaries, AccountSummaryUseCase};
use crate::context::account::AccountError;

/// AGT-040 — every account in use with its figures.
pub async fn read_account_summaries(
    uc: &AccountSummaryUseCase,
) -> Result<AccountSummaries, AccountError> {
    uc.get_account_summaries().await
}
