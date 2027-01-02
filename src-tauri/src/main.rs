// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use folioneer_lib::Start;

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    match Start::of(&arguments) {
        Start::AgentBridge => std::process::exit(folioneer_lib::run_agent_bridge()),
        Start::ScheduledFetch => std::process::exit(folioneer_lib::run_scheduled_fetch_headless()),
        Start::Window => folioneer_lib::run(),
    }
}
