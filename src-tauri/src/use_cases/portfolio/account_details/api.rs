// Allow unreachable lint as tauri::command and specta::specta macros generate false positives
#![allow(clippy::unreachable)]

use super::orchestrator::{AccountDetailsResponse, AccountDetailsUseCase};
use crate::context::account::{date_entered, AccountError};
use crate::demo::PortfolioSwitch;
use std::sync::Arc;
use tauri::State;

/// Returns the full account details view for the given account, as it stands today (ACD-012 to
/// ACD-041).
#[tauri::command]
#[specta::specta]
pub async fn get_account_details(
    state: State<'_, AccountDetailsUseCase>,
    switch: State<'_, Arc<PortfolioSwitch>>,
    account_id: String,
) -> Result<AccountDetailsResponse, AccountError> {
    crate::in_portfolio!(switch, state, account_details, |state| {
        state.get_account_details(&account_id, None).await
    })
}

/// MKT-235 — marks the reported split of `asset_id` on `date` (`YYYY-MM-DD`) as handled in the
/// account, which leaves a split mark; MKT-237 — refused unless it is unrecorded there.
#[tauri::command]
#[specta::specta]
pub async fn add_split_mark(
    state: State<'_, AccountDetailsUseCase>,
    switch: State<'_, Arc<PortfolioSwitch>>,
    account_id: String,
    asset_id: String,
    date: String,
) -> Result<(), AccountError> {
    let date = date_entered(&date)?;
    crate::in_portfolio!(switch, state, account_details, |state| {
        state.add_split_mark(&account_id, &asset_id, date).await
    })
}

/// MKT-236 — removes the split mark of the reported split of `asset_id` on `date`
/// (`YYYY-MM-DD`) in the account; MKT-237 — refused when it carries none.
#[tauri::command]
#[specta::specta]
pub async fn remove_split_mark(
    state: State<'_, AccountDetailsUseCase>,
    switch: State<'_, Arc<PortfolioSwitch>>,
    account_id: String,
    asset_id: String,
    date: String,
) -> Result<(), AccountError> {
    let date = date_entered(&date)?;
    crate::in_portfolio!(switch, state, account_details, |state| {
        state.remove_split_mark(&account_id, &asset_id, date).await
    })
}
