// Allow unreachable lint as tauri::command and specta::specta macros generate false positives
#![allow(clippy::unreachable)]

//! Tauri command handlers for a one-off management fee (FEE-020, FEE-029).

use crate::use_cases::shared::entered_today::entered_today;
use tauri::State;

use super::error::ManagementFeeError;
use super::ManagementFeeUseCase;
use crate::context::account::{AccountError, ManagementFeeRemoval, TransactionView};
use crate::shared::domain::quantity::stored_quantity;

/// Parameters for recording a one-off management fee on a held asset (FEE-020).
/// The fee is either a percentage of the holding or the quantity the holding should
/// hold after it — exactly one of the two (FEE-021); no money changes hands.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, specta::Type)]
pub struct ManagementFeeDTO {
    /// Account whose holding the fee is taken from.
    pub account_id: String,
    /// The charged asset — must be actively held (quantity > 0) and not a Cash Asset (FEE-012).
    pub asset_id: String,
    /// Business date the fee was applied (YYYY-MM-DD, FEE-021).
    pub date: String,
    /// Percentage of the holding to remove, in micro-percent (1% = 1_000_000),
    /// strictly positive and at most 100_000_000; mutually exclusive with
    /// `resulting_quantity` (FEE-021).
    pub percent_micros: Option<i64>,
    /// Quantity the holding should hold after the fee, as of `date` (decimal text, zero
    /// or more and below the held quantity); mutually exclusive with `percent_micros`
    /// (FEE-021/028).
    pub resulting_quantity: Option<String>,
    /// Optional user note.
    pub note: Option<String>,
}

/// Records a one-off quantity-reducing management fee on a held asset (FEE-022/028).
#[tauri::command]
#[specta::specta]
pub async fn record_management_fee(
    uc: State<'_, ManagementFeeUseCase>,
    dto: ManagementFeeDTO,
) -> Result<TransactionView, ManagementFeeError> {
    let resulting = dto
        .resulting_quantity
        .as_deref()
        .map(|text| stored_quantity(&dto.asset_id, text).map_err(AccountError::from))
        .transpose()?;
    uc.record_management_fee_entry(
        &dto.account_id,
        dto.asset_id,
        entered_today(&dto.date)?,
        dto.percent_micros,
        resulting,
        dto.note,
    )
    .await
    .map(|transaction| TransactionView::from(&transaction))
}

/// What a one-off management fee entered by its resulting quantity would remove
/// (FEE-029): the quantity held as of `date`, the removal and the percentage it represents.
#[tauri::command]
#[specta::specta]
pub async fn preview_management_fee(
    uc: State<'_, ManagementFeeUseCase>,
    account_id: String,
    asset_id: String,
    date: String,
    resulting_quantity: String,
) -> Result<ManagementFeeRemoval, ManagementFeeError> {
    let resulting = stored_quantity(&asset_id, &resulting_quantity).map_err(AccountError::from)?;
    uc.preview_management_fee(&account_id, asset_id, entered_today(&date)?, resulting)
        .await
}
