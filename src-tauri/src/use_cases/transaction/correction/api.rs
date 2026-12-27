// Allow unreachable lint as tauri::command and specta::specta macros generate false positives
#![allow(clippy::unreachable)]

use super::{CorrectionFields, CorrectionUseCase};
use crate::context::account::{AccountError, TransactionView, WriteOffReason};
use crate::shared::domain::quantity::stored_non_cash_quantity;
use crate::use_cases::shared::entered_today::entered_today;
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::State;

/// Parameters for correcting an existing transaction.
/// `asset_id` is immutable — taken from the existing transaction.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct CorrectTransactionDTO {
    /// Account that owns the transaction being corrected.
    pub account_id: String,
    /// Identifier of the transaction being corrected.
    pub transaction_id: String,
    /// Corrected transaction date (YYYY-MM-DD).
    pub date: String,
    /// Corrected quantity, as decimal text (TRX-024B).
    pub quantity: String,
    /// Corrected unit price in asset currency (micro-units).
    pub unit_price: i64,
    /// The currency a dividend's or a return of capital's amount is in; the recorded one is
    /// kept when none is said (DIV-040), and it is ignored on every other transaction type.
    #[serde(default)]
    pub currency: Option<String>,
    /// Corrected exchange rate asset→account currency (micro-units); the recorded one is kept
    /// when none is given (TRX-014, TRX-051), but for an amount whose currency changes
    /// (DIV-040).
    pub exchange_rate: Option<i64>,
    /// Corrected fees in account currency (micro-units).
    pub fees: i64,
    /// All-in total typed by the user in account currency (micro-units) —
    /// TRX-061 / SEL-051 / TRX-051. When provided on a Purchase, Sell or
    /// OpeningBalance correction it is stored verbatim and `unit_price` is derived
    /// from it; ignored on every other transaction type.
    pub total_amount: Option<i64>,
    /// Optional user note.
    pub note: Option<String>,
}

/// Parameters for cancelling an existing transaction.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct CancelTransactionDTO {
    /// Account that owns the transaction being cancelled.
    pub account_id: String,
    /// Identifier of the transaction being cancelled.
    pub transaction_id: String,
}

/// Parameters for correcting a write-off (WOF-030, WOF-058); the asset is fixed.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct CorrectWriteOffDTO {
    /// Account owning the write-off.
    pub account_id: String,
    /// The write-off corrected.
    pub transaction_id: String,
    /// Corrected business date (YYYY-MM-DD, WOF-011).
    pub date: String,
    /// Corrected quantity (decimal text, strictly positive, WOF-011).
    pub quantity: String,
    /// Corrected reason (WOF entity).
    pub reason: WriteOffReason,
    /// Corrected note.
    pub note: Option<String>,
}

// =============================================================================
// Commands
// =============================================================================

/// Corrects an existing transaction and recalculates the affected holding
/// (TRX-031, TRX-061, SEL-051).
#[tauri::command]
#[specta::specta]
pub async fn correct_transaction(
    uc: State<'_, CorrectionUseCase>,
    dto: CorrectTransactionDTO,
) -> Result<TransactionView, AccountError> {
    let quantity = uc
        .stored_correction_quantity(&dto.transaction_id, &dto.quantity)
        .await?;
    uc.correct_transaction(
        &dto.account_id,
        &dto.transaction_id,
        CorrectionFields {
            date: entered_today(&dto.date)?,
            quantity,
            unit_price: dto.unit_price,
            currency: dto.currency,
            exchange_rate: dto.exchange_rate,
            fees: dto.fees,
            total: dto.total_amount,
            note: dto.note,
        },
    )
    .await
    .map(|transaction| TransactionView::from(&transaction))
}

/// Cancels a transaction and recalculates (or removes) the associated holding (TRX-034).
#[tauri::command]
#[specta::specta]
pub async fn cancel_transaction(
    uc: State<'_, CorrectionUseCase>,
    dto: CancelTransactionDTO,
) -> Result<(), AccountError> {
    uc.cancel_transaction(&dto.account_id, &dto.transaction_id)
        .await
}

/// Corrects a write-off's date, quantity, reason and note, the holding replayed (WOF-030).
#[tauri::command]
#[specta::specta]
pub async fn correct_write_off(
    uc: State<'_, CorrectionUseCase>,
    dto: CorrectWriteOffDTO,
) -> Result<TransactionView, AccountError> {
    uc.correct_write_off(
        &dto.account_id,
        &dto.transaction_id,
        entered_today(&dto.date)?,
        stored_non_cash_quantity(&dto.quantity).map_err(AccountError::from)?,
        dto.reason,
        dto.note,
    )
    .await
    .map(|transaction| TransactionView::from(&transaction))
}
