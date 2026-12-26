// Allow unreachable lint as tauri::command and specta::specta macros generate false positives
#![allow(clippy::unreachable)]

use super::orchestrator::AccountFeeUseCase;
use crate::context::account::{AccountError, TransactionView};
use crate::use_cases::shared::entered_today::entered_today;
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::State;

/// Parameters for recording an Account Fee (AFE-010).
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct AccountFeeDTO {
    /// The account charged.
    pub account_id: String,
    /// The day the bank debited it (YYYY-MM-DD).
    pub date: String,
    /// What was debited, in the account's currency (micro-units); strictly positive.
    pub amount_micros: i64,
    /// Which fee it is; optional.
    pub note: Option<String>,
}

/// Records an Account Fee, debited from the account's cash (AFE-020).
#[tauri::command]
#[specta::specta]
pub async fn record_account_fee(
    uc: State<'_, AccountFeeUseCase>,
    dto: AccountFeeDTO,
) -> Result<TransactionView, AccountError> {
    let date = entered_today(&dto.date)?;
    uc.record_account_fee(&dto.account_id, date, dto.amount_micros, dto.note)
        .await
        .map(|transaction| TransactionView::from(&transaction))
}
