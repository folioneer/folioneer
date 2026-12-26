//! The performance for the AI agent (AGT-106): what `api.rs` is to the window.

use super::GlobalPerformanceUseCase;
use crate::context::account::AccountError;
use crate::use_cases::shared::performance::AccountPerformanceResponse;

/// AGT-106 — the performance of the portfolio, or of one account, one asset, or both.
pub async fn read_performance(
    uc: &GlobalPerformanceUseCase,
    account_id: Option<&str>,
    asset_id: Option<&str>,
) -> Result<AccountPerformanceResponse, AccountError> {
    uc.get_global_performance(account_id, asset_id).await
}
