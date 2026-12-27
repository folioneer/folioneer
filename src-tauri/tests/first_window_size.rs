//! The size of the window at a first start, read from the configuration Tauri builds it from.

#![allow(clippy::unwrap_used)]

use serde_json::Value;

/// What stands beside the accounts table with the menu open: 800 − 464 pixels.
const MENU_AND_MARGINS: u64 = 336;
/// The width the accounts table needs to show its last column.
const ACCOUNTS_TABLE: u64 = 1009;

fn main_window() -> Value {
    let conf: Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
    conf["app"]["windows"][0].clone()
}

#[test]
fn a_first_start_shows_the_accounts_table_whole_beside_the_open_menu() {
    let width = main_window()["width"].as_u64().unwrap();
    assert!(width >= MENU_AND_MARGINS + ACCOUNTS_TABLE);
}

#[test]
fn a_first_start_on_a_smaller_screen_fits_the_screen() {
    assert_eq!(main_window()["preventOverflow"], Value::Bool(true));
}
