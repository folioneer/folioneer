// Allow unreachable lint as tauri::command and specta::specta macros generate false positives
#![allow(clippy::unreachable)]

use super::{UpdateAssetError, UpdateAssetUseCase};
use crate::context::asset::{Asset, UpdateAssetDTO};
use tauri::State;

/// Edits an asset; its currency stays once it has a transaction (AST-042).
#[tauri::command]
#[specta::specta]
pub async fn update_asset(
    uc: State<'_, UpdateAssetUseCase>,
    dto: UpdateAssetDTO,
) -> Result<Asset, UpdateAssetError> {
    uc.update_asset(dto).await
}
