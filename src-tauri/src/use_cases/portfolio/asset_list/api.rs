// Allow unreachable lint as tauri::command and specta::specta macros generate false positives
#![allow(clippy::unreachable)]

use super::orchestrator::{AssetListLine, AssetListUseCase};
use crate::context::asset::AssetError;
use crate::demo::PortfolioSwitch;
use std::sync::Arc;
use tauri::State;

/// The last price and the quantity held of every asset, archived or not (AST-045).
#[tauri::command]
#[specta::specta]
pub async fn get_asset_list(
    state: State<'_, AssetListUseCase>,
    switch: State<'_, Arc<PortfolioSwitch>>,
) -> Result<Vec<AssetListLine>, AssetError> {
    crate::in_portfolio!(switch, state, asset_list, |state| {
        state.get_asset_list().await
    })
}
