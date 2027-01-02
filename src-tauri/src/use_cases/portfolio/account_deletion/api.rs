// Allow unreachable lint as tauri::command and specta::specta macros generate false positives
#![allow(clippy::unreachable)]

use super::{AccountDeletionSummary, AccountDeletionUseCase};
use crate::context::account::AccountError;
use tauri::State;

/// What deleting the account would take, and the transfers to delete first (ACC-020).
#[tauri::command]
#[specta::specta]
pub async fn get_account_deletion_summary(
    uc: State<'_, AccountDeletionUseCase>,
    account_id: String,
) -> Result<AccountDeletionSummary, AccountError> {
    uc.get_summary(&account_id).await
}

/// Permanently deletes an account and everything it holds, all of it or none (ACC-006A,
/// ACC-006); refused while it has a transfer with another account (ACC-019B).
#[tauri::command]
#[specta::specta]
pub async fn delete_account(
    uc: State<'_, AccountDeletionUseCase>,
    id: String,
) -> Result<(), AccountError> {
    uc.delete_account(&id).await
}
