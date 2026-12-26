// Allow unreachable lint as tauri::command and specta::specta macros generate false positives
#![allow(clippy::unreachable)]

//! Tauri command handlers for the account's cash: a deposit and a withdrawal (CSH-022,
//! CSH-032).

use crate::use_cases::shared::entered_today::entered_today;
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::State;

use super::CashUseCase;
use crate::context::account::{AccountError, TransactionView};

/// Parameters for recording a cash deposit (CSH-020).
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct DepositDTO {
    /// Account receiving the cash.
    pub account_id: String,
    /// Transaction date (YYYY-MM-DD).
    pub date: String,
    /// Deposited amount in account currency (micro-units); strictly positive (CSH-021).
    pub amount_micros: i64,
    /// Optional user note.
    pub note: Option<String>,
}

/// Parameters for recording a cash withdrawal (CSH-030).
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct WithdrawalDTO {
    /// Account from which to withdraw cash.
    pub account_id: String,
    /// Transaction date (YYYY-MM-DD).
    pub date: String,
    /// Withdrawn amount in account currency (micro-units); strictly positive (CSH-031).
    pub amount_micros: i64,
    /// Optional user note.
    pub note: Option<String>,
}

/// Records a cash deposit into an account (CSH-022).
#[tauri::command]
#[specta::specta]
pub async fn record_deposit(
    uc: State<'_, CashUseCase>,
    dto: DepositDTO,
) -> Result<TransactionView, AccountError> {
    let date = entered_today(&dto.date)?;
    uc.record_deposit(&dto.account_id, date, dto.amount_micros, dto.note)
        .await
        .map(|transaction| TransactionView::from(&transaction))
}

/// Records a cash withdrawal from an account (CSH-032).
#[tauri::command]
#[specta::specta]
pub async fn record_withdrawal(
    uc: State<'_, CashUseCase>,
    dto: WithdrawalDTO,
) -> Result<TransactionView, AccountError> {
    let date = entered_today(&dto.date)?;
    uc.record_withdrawal(&dto.account_id, date, dto.amount_micros, dto.note)
        .await
        .map(|transaction| TransactionView::from(&transaction))
}
