// Allow unreachable lint as tauri::command and specta::specta macros generate false positives
#![allow(clippy::unreachable)]

use super::orchestrator::FractionUseCase;
use crate::context::account::{AccountError, FractionEntry, FractionView, TransactionView};
use crate::demo::PortfolioSwitch;
use crate::shared::domain::quantity::stored_quantity;
use crate::use_cases::shared::entered_today::entered_today;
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

impl FractionDTO {
    /// The Fraction as the core takes it, its quantity read from its decimal text.
    fn read(self) -> Result<(String, FractionEntry), AccountError> {
        let quantity = stored_quantity(&self.asset_id, &self.quantity)?;
        Ok((
            self.account_id,
            FractionEntry {
                asset_id: self.asset_id,
                date: entered_today(&self.date)?,
                quantity,
                cash: self.cash,
                operation_group_id: self.operation_group_id,
                operation_id: self.operation_id,
                note: self.note,
            },
        ))
    }
}

/// Records a Fraction: the fraction sold for its cash, as a sale's quantity leaves (FRA-020).
#[tauri::command]
#[specta::specta]
pub async fn record_fraction(
    uc: State<'_, FractionUseCase>,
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
    uc: State<'_, FractionUseCase>,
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
    uc: State<'_, FractionUseCase>,
    switch: State<'_, Arc<PortfolioSwitch>>,
    account_id: String,
    asset_id: String,
) -> Result<Vec<TransactionView>, AccountError> {
    crate::in_portfolio!(switch, uc, fraction, |uc| {
        uc.fraction_operations(&account_id, &asset_id)
            .await
            .map(|operations| operations.iter().map(TransactionView::from).collect())
    })
}

/// Removes every line of an account's operation group, in one write (FRA-041).
#[tauri::command]
#[specta::specta]
pub async fn remove_operation_group(
    uc: State<'_, FractionUseCase>,
    account_id: String,
    operation_group_id: String,
) -> Result<(), AccountError> {
    uc.remove_operation_group(&account_id, &operation_group_id)
        .await
}
