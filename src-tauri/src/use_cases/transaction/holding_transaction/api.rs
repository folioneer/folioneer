// Allow unreachable lint as tauri::command and specta::specta macros generate false positives
#![allow(clippy::unreachable)]

use super::HoldingTransactionUseCase;
use crate::context::account::{date_entered, AccountError, TransactionView};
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
    /// Corrected exchange rate asset→account currency (micro-units); the recorded one is kept
    /// when none is given (TRX-014, TRX-051).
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
pub struct CancelTransactionDTO {
    /// Account that owns the transaction being cancelled.
    pub account_id: String,
    /// Identifier of the transaction being cancelled.
    pub transaction_id: String,
}

// =============================================================================
// Commands
// =============================================================================

/// Corrects an existing transaction and recalculates the affected holding
/// (TRX-031, TRX-061, SEL-051).
#[tauri::command]
#[specta::specta]
pub async fn correct_transaction(
    uc: State<'_, HoldingTransactionUseCase>,
    dto: CorrectTransactionDTO,
) -> Result<TransactionView, AccountError> {
    let quantity = uc
        .stored_correction_quantity(&dto.transaction_id, &dto.quantity)
        .await?;
    uc.correct_transaction(
        &dto.account_id,
        &dto.transaction_id,
        date_entered(&dto.date)?,
        quantity,
        dto.unit_price,
        dto.exchange_rate,
        dto.fees,
        dto.total_amount,
        dto.note,
    )
    .await
    .map(|transaction| TransactionView::from(&transaction))
}

/// Cancels a transaction and recalculates (or removes) the associated holding (TRX-034).
#[tauri::command]
#[specta::specta]
pub async fn cancel_transaction(
    uc: State<'_, HoldingTransactionUseCase>,
    dto: CancelTransactionDTO,
) -> Result<(), AccountError> {
    uc.cancel_transaction(&dto.account_id, &dto.transaction_id)
        .await
}
