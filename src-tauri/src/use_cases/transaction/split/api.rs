// Allow unreachable lint as tauri::command and specta::specta macros generate false positives
#![allow(clippy::unreachable)]

use super::error::{FreeSharesError, SplitError};
use super::orchestrator::{SplitUseCase, StockSplitDraft, StockSplitPreview};
use crate::context::account::{AccountError, FractionView, Transaction, TransactionView};
use crate::core::logger::BACKEND;
use crate::shared::domain::quantity::stored_quantity;
use crate::use_cases::shared::entered_today::entered_today;
use crate::use_cases::transaction::shared::fraction_part::FractionPartDTO;
use crate::use_cases::transaction::shared::TransactionDraftError;
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::State;

// =============================================================================
// Free Shares — DTO + command (FSD-020/022)
// =============================================================================

/// Parameters for recording a zero-cost free-share distribution from a held
/// distributing asset (FSD-020). No amount, no unit price, no exchange rate,
/// no fees — no money changes hands.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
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
    uc: State<'_, SplitUseCase>,
    dto: FreeSharesDTO,
) -> Result<TransactionView, FreeSharesError> {
    let quantity = stored_quantity(&dto.asset_id, &dto.quantity).map_err(AccountError::from)?;
    let date = entered_today(&dto.date)?;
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
            entered_today(&dto.date)?,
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
    uc: State<'_, SplitUseCase>,
    dto: FreeSharesDTO,
) -> Result<Option<FractionView>, FreeSharesError> {
    let Some(fraction) = &dto.fraction else {
        return Ok(None);
    };
    let quantity = stored_quantity(&dto.asset_id, &dto.quantity).map_err(AccountError::from)?;
    let fraction = fraction.read(&dto.asset_id)?;
    uc.preview_free_shares_with_fraction(
        &dto.account_id,
        dto.asset_id,
        entered_today(&dto.date)?,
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
#[derive(Deserialize, Type)]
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
    uc: State<'_, SplitUseCase>,
    dto: RecordSplitDTO,
) -> Result<TransactionView, SplitError> {
    let Some(fraction) = &dto.fraction else {
        return uc
            .record_split(
                &dto.account_id,
                dto.asset_id,
                entered_today(&dto.date)?,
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
            entered_today(&dto.date)?,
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
    uc: State<'_, SplitUseCase>,
    dto: RecordSplitDTO,
) -> Result<Option<FractionView>, SplitError> {
    let Some(fraction) = &dto.fraction else {
        return Ok(None);
    };
    let fraction = fraction.read(&dto.asset_id)?;
    uc.preview_split_with_fraction(
        &dto.account_id,
        dto.asset_id,
        entered_today(&dto.date)?,
        dto.factor,
        fraction,
    )
    .await
    .map(Some)
}

/// Checks a split draft without writing anything (SPL-062): the factor recording would
/// store, the position before and after, the price to carry across the split — or the
/// first problem as a code.
#[tauri::command]
#[specta::specta]
pub async fn validate_stock_split_draft(
    uc: State<'_, SplitUseCase>,
    draft: StockSplitDraft,
) -> Result<StockSplitPreview, TransactionDraftError> {
    uc.validate_stock_split_draft(draft).await
}

/// The operation's line of a group recorded with its Fraction (FRA-024).
fn first_line(lines: &[Transaction]) -> Result<TransactionView, AccountError> {
    lines.first().map(TransactionView::from).ok_or_else(|| {
        tracing::error!(target: BACKEND, "BUG: a group recorded without its operation's line");
        AccountError::DatabaseError
    })
}
