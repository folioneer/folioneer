// Allow unreachable lint as tauri::command and specta::specta macros generate false positives
#![allow(clippy::unreachable)]

use super::dto_reading::{first_line, read_quantity};
use super::{HoldingTransactionUseCase, StockSplitDraft, StockSplitPreview};
use crate::context::account::{date_entered, AccountError, FractionView, TransactionView};
use crate::demo::PortfolioSwitch;
pub use crate::use_cases::transaction::shared::fraction_part::FractionPartDTO;
use crate::use_cases::transaction::shared::TransactionDraftError;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::sync::Arc;
use tauri::State;

/// Parameters for recording or previewing a Fraction alone (FRA-010, FRA-025A).
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct FractionDTO {
    /// Account where the fraction was sold.
    pub account_id: String,
    /// The asset whose fraction was sold.
    pub asset_id: String,
    /// The day it was paid (YYYY-MM-DD).
    pub date: String,
    /// The fraction, below one share, as decimal text.
    pub quantity: String,
    /// The cash credited, in the account's currency (micro-units).
    pub cash: i64,
    /// The operation group it was recorded with, if any (FRA-012).
    pub operation_group_id: Option<String>,
    /// The operation it names instead of a group, if any: that transaction's id (FRA-013A).
    pub operation_id: Option<String>,
    /// Optional user note.
    pub note: Option<String>,
}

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

/// Records a Fraction: the fraction sold for its cash, as a sale's quantity leaves (FRA-020).
#[tauri::command]
#[specta::specta]
pub async fn record_fraction(
    uc: State<'_, HoldingTransactionUseCase>,
    dto: FractionDTO,
) -> Result<TransactionView, AccountError> {
    let (account_id, entry) = dto.read()?;
    uc.record_fraction(&account_id, entry)
        .await
        .map(|transaction| TransactionView::from(&transaction))
}

/// FRA-025A — the Fraction recording `dto` alone would make, nothing written.
#[tauri::command]
#[specta::specta]
pub async fn preview_fraction(
    uc: State<'_, HoldingTransactionUseCase>,
    dto: FractionDTO,
) -> Result<FractionView, AccountError> {
    let (account_id, entry) = dto.read()?;
    uc.preview_fraction(&account_id, entry).await
}

/// FRA-013A — the operations a Fraction of the asset recorded alone may name in the account,
/// newest first.
#[tauri::command]
#[specta::specta]
pub async fn get_fraction_operations(
    uc: State<'_, HoldingTransactionUseCase>,
    switch: State<'_, Arc<PortfolioSwitch>>,
    account_id: String,
    asset_id: String,
) -> Result<Vec<TransactionView>, AccountError> {
    crate::in_portfolio!(switch, uc, holding_transaction, |uc| {
        uc.fraction_operations(&account_id, &asset_id)
            .await
            .map(|operations| operations.iter().map(TransactionView::from).collect())
    })
}

/// Removes every line of an account's operation group, in one write (FRA-041).
#[tauri::command]
#[specta::specta]
pub async fn remove_operation_group(
    uc: State<'_, HoldingTransactionUseCase>,
    account_id: String,
    operation_group_id: String,
) -> Result<(), AccountError> {
    uc.remove_operation_group(&account_id, &operation_group_id)
        .await
}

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

// =============================================================================
// Free Shares — DTO + command (FSD-020/022)
// =============================================================================

/// Parameters for recording a zero-cost free-share distribution from a held
/// distributing asset (FSD-020). No amount, no unit price, no exchange rate,
/// no fees — no money changes hands.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, specta::Type)]
pub struct FreeSharesDTO {
    /// Account whose holding receives the free shares.
    pub account_id: String,
    /// The distributing asset — must be actively held (quantity > 0) and not a Cash Asset (FSD-011).
    pub asset_id: String,
    /// Business date the shares were received (YYYY-MM-DD, FSD-021).
    pub date: String,
    /// Number of free shares received (decimal text, strictly positive, FSD-021); with a
    /// fraction, those delivered (FRA-024A).
    pub quantity: String,
    /// Optional user note.
    pub note: Option<String>,
    /// FRA-024 — the fraction sold for cash, recorded with them; `null` without.
    pub fraction: Option<FractionPartDTO>,
}

/// Records a zero-cost free-share distribution attributed to a held asset (FSD-022).
#[tauri::command]
#[specta::specta]
pub async fn record_free_shares(
    uc: State<'_, HoldingTransactionUseCase>,
    dto: FreeSharesDTO,
) -> Result<TransactionView, super::error::FreeSharesError> {
    let quantity = read_quantity(&dto.asset_id, &dto.quantity)?;
    let date = date_entered(&dto.date)?;
    let Some(fraction) = &dto.fraction else {
        return uc
            .record_free_shares(&dto.account_id, dto.asset_id, date, quantity, dto.note)
            .await
            .map(|transaction| TransactionView::from(&transaction));
    };
    let fraction = fraction.read(&dto.asset_id)?;
    let lines = uc
        .record_free_shares_with_fraction(
            &dto.account_id,
            dto.asset_id,
            date_entered(&dto.date)?,
            quantity,
            dto.note,
            fraction,
        )
        .await?;
    first_line(&lines).map_err(Into::into)
}

/// FRA-025 — the Fraction recording these free shares would make, nothing written; none
/// without a fraction.
#[tauri::command]
#[specta::specta]
pub async fn preview_free_shares_fraction(
    uc: State<'_, HoldingTransactionUseCase>,
    dto: FreeSharesDTO,
) -> Result<Option<FractionView>, super::error::FreeSharesError> {
    let Some(fraction) = &dto.fraction else {
        return Ok(None);
    };
    let quantity = read_quantity(&dto.asset_id, &dto.quantity)?;
    let fraction = fraction.read(&dto.asset_id)?;
    uc.preview_free_shares_with_fraction(
        &dto.account_id,
        dto.asset_id,
        date_entered(&dto.date)?,
        quantity,
        fraction,
    )
    .await
    .map(Some)
}

// =============================================================================
// Stock Split — DTO + command (SPL-010)
// =============================================================================

/// Parameters for recording a stock split on a held asset (SPL-010).
#[derive(serde::Deserialize, specta::Type)]
pub struct RecordSplitDTO {
    /// Account whose position is rescaled.
    pub account_id: String,
    /// The split asset — must be actively held (quantity > 0) and not a Cash Asset (SPL-012).
    pub asset_id: String,
    /// Effective date of the split (YYYY-MM-DD, not in the future).
    pub date: String,
    /// Micro-scaled split factor (20-for-1 → 20_000_000; 1-for-10 → 100_000), strictly positive and ≠ ×1 (SPL-011).
    pub factor: i64,
    /// Optional user note.
    pub note: Option<String>,
    /// FRA-024 — the fraction sold for cash, recorded with the split; `null` without.
    pub fraction: Option<FractionPartDTO>,
}

/// Records a stock split rescaling a held position at its date (SPL-010/020).
#[tauri::command]
#[specta::specta]
pub async fn record_split(
    uc: State<'_, HoldingTransactionUseCase>,
    dto: RecordSplitDTO,
) -> Result<TransactionView, super::error::SplitError> {
    let Some(fraction) = &dto.fraction else {
        return uc
            .record_split(
                &dto.account_id,
                dto.asset_id,
                date_entered(&dto.date)?,
                dto.factor,
                dto.note,
            )
            .await
            .map(|transaction| TransactionView::from(&transaction));
    };
    let fraction = fraction.read(&dto.asset_id)?;
    let lines = uc
        .record_split_with_fraction(
            &dto.account_id,
            dto.asset_id,
            date_entered(&dto.date)?,
            dto.factor,
            dto.note,
            fraction,
        )
        .await?;
    first_line(&lines).map_err(Into::into)
}

/// FRA-025 — the Fraction recording this split would make, nothing written; none without a
/// fraction.
#[tauri::command]
#[specta::specta]
pub async fn preview_split_fraction(
    uc: State<'_, HoldingTransactionUseCase>,
    dto: RecordSplitDTO,
) -> Result<Option<FractionView>, super::error::SplitError> {
    let Some(fraction) = &dto.fraction else {
        return Ok(None);
    };
    let fraction = fraction.read(&dto.asset_id)?;
    uc.preview_split_with_fraction(
        &dto.account_id,
        dto.asset_id,
        date_entered(&dto.date)?,
        dto.factor,
        fraction,
    )
    .await
    .map(Some)
}

// =============================================================================
// Management Fee — DTO + command (FEE-020/022)
// =============================================================================

// =============================================================================
// Interest — DTO + command (INT-020/021)
// =============================================================================

/// Checks a split draft without writing anything (SPL-062): the factor recording would
/// store, the position before and after, the price to carry across the split — or the
/// first problem as a code.
#[tauri::command]
#[specta::specta]
pub async fn validate_stock_split_draft(
    uc: State<'_, HoldingTransactionUseCase>,
    draft: StockSplitDraft,
) -> Result<StockSplitPreview, TransactionDraftError> {
    uc.validate_stock_split_draft(draft).await
}
