// Allow unreachable lint as tauri::command and specta::specta macros generate false positives
#![allow(clippy::unreachable)]

use super::error::WriteOffError;
use super::orchestrator::WriteOffUseCase;
use crate::context::account::{date_entered, AccountError, TransactionView, WriteOffReason};
use crate::shared::domain::quantity::{stored_non_cash_quantity, stored_quantity};
use tauri::State;

/// Parameters for recording a write-off: a quantity that leaves a holding without
/// proceeds (WOF-056). No amount, no unit price, no exchange rate, no fees.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, specta::Type)]
pub struct WriteOffDTO {
    /// Account whose holding the quantity leaves.
    pub account_id: String,
    /// The asset written off — held on the date, not a Cash Asset, not archived (WOF-010).
    pub asset_id: String,
    /// Business date the quantity left (YYYY-MM-DD, WOF-011).
    pub date: String,
    /// Quantity written off (decimal text, strictly positive, WOF-011).
    pub quantity: String,
    /// Why it left (WOF entity).
    pub reason: WriteOffReason,
    /// Optional user note.
    pub note: Option<String>,
}

/// Records a write-off through the use case the agent connection uses (WOF-056, AGT-065).
#[tauri::command]
#[specta::specta]
pub async fn record_write_off(
    uc: State<'_, WriteOffUseCase>,
    dto: WriteOffDTO,
) -> Result<TransactionView, WriteOffError> {
    let quantity = stored_quantity(&dto.asset_id, &dto.quantity).map_err(AccountError::from)?;
    uc.record_write_off(
        &dto.account_id,
        dto.asset_id,
        date_entered(&dto.date)?,
        quantity,
        dto.reason,
        dto.note,
    )
    .await
    .map(|transaction| TransactionView::from(&transaction))
}

/// Parameters for correcting a write-off (WOF-030, WOF-058); the asset is fixed.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, specta::Type)]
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

/// Corrects a write-off's date, quantity, reason and note, the holding replayed (WOF-030).
#[tauri::command]
#[specta::specta]
pub async fn correct_write_off(
    uc: State<'_, WriteOffUseCase>,
    dto: CorrectWriteOffDTO,
) -> Result<TransactionView, AccountError> {
    uc.correct_write_off(
        &dto.account_id,
        &dto.transaction_id,
        date_entered(&dto.date)?,
        stored_non_cash_quantity(&dto.quantity).map_err(AccountError::from)?,
        dto.reason,
        dto.note,
    )
    .await
    .map(|transaction| TransactionView::from(&transaction))
}
