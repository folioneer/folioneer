// Allow unreachable lint as tauri::command and specta::specta macros generate false positives
#![allow(clippy::unreachable)]

use super::error::ReturnOfCapitalError;
use super::orchestrator::ReturnOfCapitalUseCase;
use crate::context::account::{AmountPaid, TransactionView};
use crate::use_cases::shared::entered_today::entered_today;
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::State;

/// What recording a return of capital takes (ROC-010).
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct ReturnOfCapitalDTO {
    /// The account credited.
    pub account_id: String,
    /// The asset that paid it back; not a Cash Asset.
    pub asset_id: String,
    /// The day it was paid (YYYY-MM-DD).
    pub date: String,
    /// The total received (micro-units, strictly positive).
    pub amount_micros: i64,
    /// The currency it is in, the asset's or the account's; said when they differ (ROC-010).
    pub currency: Option<String>,
    /// The rate to the account's currency (micro-units), for a total in the asset's when it
    /// is another; none in the account's.
    pub exchange_rate: Option<i64>,
    /// Optional note.
    pub note: Option<String>,
}

/// Records a return of capital: the cash credited, the holding's cost lowered (ROC-020).
#[tauri::command]
#[specta::specta]
pub async fn record_return_of_capital(
    uc: State<'_, ReturnOfCapitalUseCase>,
    dto: ReturnOfCapitalDTO,
) -> Result<TransactionView, ReturnOfCapitalError> {
    uc.record_return_of_capital(
        &dto.account_id,
        dto.asset_id,
        entered_today(&dto.date)?,
        AmountPaid::new(dto.amount_micros, dto.currency, dto.exchange_rate),
        dto.note,
    )
    .await
    .map(|transaction| TransactionView::from(&transaction))
}

/// What correcting a return of capital takes (ROC-030).
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct CorrectReturnOfCapitalDTO {
    /// The account it is recorded in.
    pub account_id: String,
    /// The return of capital corrected.
    pub transaction_id: String,
    /// The day it was paid (YYYY-MM-DD).
    pub date: String,
    /// The total received (micro-units, strictly positive).
    pub amount_micros: i64,
    /// The currency it is in; the recorded one is kept when none is said (DIV-040).
    pub currency: Option<String>,
    /// The rate to the account's currency (micro-units); the recorded one is kept with its
    /// currency when none is given (DIV-040).
    pub exchange_rate: Option<i64>,
    /// Optional note.
    pub note: Option<String>,
}

/// Corrects a return of capital's date, total received, its currency, rate and note (ROC-030).
#[tauri::command]
#[specta::specta]
pub async fn correct_return_of_capital(
    uc: State<'_, ReturnOfCapitalUseCase>,
    dto: CorrectReturnOfCapitalDTO,
) -> Result<TransactionView, ReturnOfCapitalError> {
    uc.correct_return_of_capital(
        &dto.account_id,
        &dto.transaction_id,
        entered_today(&dto.date)?,
        AmountPaid::new(dto.amount_micros, dto.currency, dto.exchange_rate),
        dto.note,
    )
    .await
    .map(|transaction| TransactionView::from(&transaction))
}
