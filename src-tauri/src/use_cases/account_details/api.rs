// Allow unreachable lint as tauri::command and specta::specta macros generate false positives
#![allow(clippy::unreachable)]

use super::orchestrator::{AccountDetailsResponse, AccountDetailsUseCase};
use crate::context::account::AccountError;
use crate::demo::PortfolioSwitch;
use std::sync::Arc;
use tauri::State;

/// Returns the full account details view for the given account (ACD-012 to ACD-041).
///
/// `as_of_date` selects the valuation date: `None` is the live view (today),
/// `Some("YYYY-MM-DD")` reconstructs the account read-only as it stood on a past date.
#[tauri::command]
#[specta::specta]
pub async fn get_account_details(
    state: State<'_, AccountDetailsUseCase>,
    switch: State<'_, Arc<PortfolioSwitch>>,
    account_id: String,
    as_of_date: Option<String>,
) -> Result<AccountDetailsResponse, AccountError> {
    crate::in_portfolio!(switch, state, account_details, |state| {
        state
            .get_account_details(&account_id, as_of_date.as_deref())
            .await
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
    let date: jiff::civil::Date = date.parse().map_err(|_| AccountError::InvalidDate)?;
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
    let date: jiff::civil::Date = date.parse().map_err(|_| AccountError::InvalidDate)?;
    crate::in_portfolio!(switch, state, account_details, |state| {
        state.remove_split_mark(&account_id, &asset_id, date).await
    })
}
