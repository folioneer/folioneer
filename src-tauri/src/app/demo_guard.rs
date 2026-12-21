//! The invoke guard of the demo: which of the window's commands is refused while the demo
//! is open (DEM-020 to DEM-023A).

use crate::demo::guard::allowed_while_open;
use crate::demo::PortfolioSwitch;
use std::sync::Arc;
use tauri::Manager;

/// DEM-020 to DEM-023A — whether the demo is open and `message`'s command may not run in it.
pub(super) fn refused_in_the_demo(message: &tauri::ipc::InvokeMessage) -> bool {
    let open = message
        .webview()
        .try_state::<Arc<PortfolioSwitch>>()
        .is_some_and(|switch| switch.is_open());
    if !open {
        return false;
    }
    let arguments = match message.payload() {
        tauri::ipc::InvokeBody::Json(value) => value.clone(),
        _ => serde_json::Value::Null,
    };
    !allowed_while_open(message.command(), &arguments)
}
