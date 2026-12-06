// Allow unreachable lint as tauri::command and specta::specta macros generate false positives
#![allow(clippy::unreachable)]

use super::error::TransferError;
use super::orchestrator::{
    CashTransferEntry, CashTransferPreview, TransferFigures, TransferUseCase,
};
use crate::context::account::{AccountError, TransactionView, TransferView};
use crate::shared::domain::quantity::stored_non_cash_quantity;
use crate::use_cases::demo_portfolio::PortfolioSwitch;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::sync::Arc;
use tauri::State;

/// Parameters for recording a transfer (TRF-011).
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct TransferDTO {
    /// The account the holding leaves.
    pub from_account_id: String,
    /// The account the holding reaches — another one (TRF-010).
    pub to_account_id: String,
    /// The asset moved — not a Cash Asset, not archived (TRF-010).
    pub asset_id: String,
    /// Business date (YYYY-MM-DD, TRF-011).
    pub date: String,
    /// Quantity leaving the sending account (decimal text, strictly positive).
    pub quantity_sent: String,
    /// Quantity reaching the receiving account (decimal text, strictly positive, not above
    /// the quantity sent); the difference is the fee in kind (TRF-021).
    pub quantity_received: String,
    /// Rate from the sending account's currency to the receiving one's (micros); `null`
    /// takes the stored rate of the date (TRF-022).
    pub exchange_rate: Option<i64>,
    /// Optional note, carried by every part.
    pub note: Option<String>,
}

/// Parameters for correcting a transfer (TRF-030); its accounts and asset are fixed.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct CorrectTransferDTO {
    /// The transfer corrected.
    pub transfer_id: String,
    /// Corrected business date (YYYY-MM-DD).
    pub date: String,
    /// Corrected quantity sent (decimal text).
    pub quantity_sent: String,
    /// Corrected quantity received (decimal text).
    pub quantity_received: String,
    /// Corrected rate (micros); `null` takes the stored rate of the date again (TRF-030).
    pub exchange_rate: Option<i64>,
    /// Corrected note.
    pub note: Option<String>,
}

/// Parameters for recording a cash transfer (TRF-071).
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct CashTransferDTO {
    /// The account the cash leaves.
    pub from_account_id: String,
    /// The account the cash reaches — another one of the same profile.
    pub to_account_id: String,
    /// Business date (YYYY-MM-DD).
    pub date: String,
    /// The amount sent, in the sending account's currency (micros, strictly positive).
    pub amount_micros: i64,
    /// Rate from the sending account's currency to the receiving one's (micros); `null`
    /// takes the stored rate of the date (TRF-072).
    pub exchange_rate: Option<i64>,
    /// Optional note, carried by both sides.
    pub note: Option<String>,
}

/// Parameters for correcting a cash transfer (TRF-074); its accounts are fixed.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct CorrectCashTransferDTO {
    /// The cash transfer corrected.
    pub transfer_id: String,
    /// Corrected business date (YYYY-MM-DD).
    pub date: String,
    /// Corrected amount sent (micros).
    pub amount_micros: i64,
    /// Corrected rate (micros); `null` takes the stored rate of the date again (TRF-074).
    pub exchange_rate: Option<i64>,
    /// Corrected note.
    pub note: Option<String>,
}

/// TRX-024B — a quantity the window sent as decimal text, as stored at the scale of a
/// non-cash asset: cash is moved by a cash transfer, in micro-units.
fn read_quantity(text: &str) -> Result<i64, TransferError> {
    stored_non_cash_quantity(text).map_err(|error| AccountError::from(error).into())
}

/// Records a transfer between two accounts at its cost (TRF-020); returns its parts.
#[tauri::command]
#[specta::specta]
pub async fn record_transfer(
    uc: State<'_, TransferUseCase>,
    dto: TransferDTO,
) -> Result<Vec<TransactionView>, TransferError> {
    uc.record_transfer(
        &dto.from_account_id,
        &dto.to_account_id,
        dto.asset_id,
        TransferFigures {
            date: dto.date,
            quantity_sent: read_quantity(&dto.quantity_sent)?,
            quantity_received: read_quantity(&dto.quantity_received)?,
            exchange_rate: dto.exchange_rate,
            note: dto.note,
        },
    )
    .await
    .map(|parts| parts.iter().map(TransactionView::from).collect())
}

/// Corrects a transfer as one operation (TRF-030); returns its parts.
#[tauri::command]
#[specta::specta]
pub async fn correct_transfer(
    uc: State<'_, TransferUseCase>,
    dto: CorrectTransferDTO,
) -> Result<Vec<TransactionView>, TransferError> {
    uc.correct_transfer(
        &dto.transfer_id,
        TransferFigures {
            date: dto.date,
            quantity_sent: read_quantity(&dto.quantity_sent)?,
            quantity_received: read_quantity(&dto.quantity_received)?,
            exchange_rate: dto.exchange_rate,
            note: dto.note,
        },
    )
    .await
    .map(|parts| parts.iter().map(TransactionView::from).collect())
}

/// Records a cash transfer between two accounts (TRF-070 to TRF-072); returns its two sides.
#[tauri::command]
#[specta::specta]
pub async fn record_cash_transfer(
    uc: State<'_, TransferUseCase>,
    dto: CashTransferDTO,
) -> Result<Vec<TransactionView>, TransferError> {
    uc.record_cash_transfer(
        &dto.from_account_id,
        &dto.to_account_id,
        CashTransferEntry {
            date: dto.date,
            amount: dto.amount_micros,
            exchange_rate: dto.exchange_rate,
            note: dto.note,
        },
    )
    .await
    .map(|sides| sides.iter().map(TransactionView::from).collect())
}

/// Corrects a cash transfer as one operation (TRF-074); returns its two sides.
#[tauri::command]
#[specta::specta]
pub async fn correct_cash_transfer(
    uc: State<'_, TransferUseCase>,
    dto: CorrectCashTransferDTO,
) -> Result<Vec<TransactionView>, TransferError> {
    uc.correct_cash_transfer(
        &dto.transfer_id,
        CashTransferEntry {
            date: dto.date,
            amount: dto.amount_micros,
            exchange_rate: dto.exchange_rate,
            note: dto.note,
        },
    )
    .await
    .map(|sides| sides.iter().map(TransactionView::from).collect())
}

/// What recording a cash transfer would give the receiving account, nothing written
/// (TRF-072B).
#[tauri::command]
#[specta::specta]
pub async fn preview_cash_transfer(
    uc: State<'_, TransferUseCase>,
    dto: CashTransferDTO,
) -> Result<CashTransferPreview, TransferError> {
    uc.preview_cash_transfer(
        &dto.from_account_id,
        &dto.to_account_id,
        CashTransferEntry {
            date: dto.date,
            amount: dto.amount_micros,
            exchange_rate: dto.exchange_rate,
            note: dto.note,
        },
    )
    .await
}

/// What correcting a cash transfer would give the receiving account, nothing written
/// (TRF-072B).
#[tauri::command]
#[specta::specta]
pub async fn preview_cash_transfer_correction(
    uc: State<'_, TransferUseCase>,
    dto: CorrectCashTransferDTO,
) -> Result<CashTransferPreview, TransferError> {
    uc.preview_cash_transfer_correction(
        &dto.transfer_id,
        CashTransferEntry {
            date: dto.date,
            amount: dto.amount_micros,
            exchange_rate: dto.exchange_rate,
            note: dto.note,
        },
    )
    .await
}

/// Removes every part of a transfer together (TRF-040).
#[tauri::command]
#[specta::specta]
pub async fn cancel_transfer(
    uc: State<'_, TransferUseCase>,
    transfer_id: String,
) -> Result<(), TransferError> {
    uc.cancel_transfer(&transfer_id).await
}

/// A transfer read as one from its parts (TRF-060).
#[tauri::command]
#[specta::specta]
pub async fn get_transfer(
    uc: State<'_, TransferUseCase>,
    switch: State<'_, Arc<PortfolioSwitch>>,
    transfer_id: String,
) -> Result<TransferView, TransferError> {
    crate::in_portfolio!(switch, uc, transfer, |uc| {
        uc.get_transfer(&transfer_id).await
    })
}

/// The rate a transfer between two accounts on a date takes when none is given (TRF-061);
/// `null` when none is stored.
#[tauri::command]
#[specta::specta]
pub async fn get_transfer_rate(
    uc: State<'_, TransferUseCase>,
    switch: State<'_, Arc<PortfolioSwitch>>,
    from_account_id: String,
    to_account_id: String,
    date: String,
) -> Result<Option<i64>, TransferError> {
    crate::in_portfolio!(switch, uc, transfer, |uc| {
        uc.transfer_rate(&from_account_id, &to_account_id, &date)
            .await
    })
}
