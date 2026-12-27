//! What the window may still call while the demo is open; every other command is refused
//! with [`DemoRefusal::DemoOpen`](super::DemoRefusal) before it runs (DEM-020 to DEM-023A).

use serde_json::Value;

/// DEM-016 — the reads, each answered from the demo.
const READS_OF_THE_DEMO: &[&str] = &[
    "get_accounts",
    "get_implied_cost_basis",
    "get_holding_lots",
    "get_asset_ids_for_account",
    "get_transactions",
    "get_holding_snapshot_as_of",
    "get_account_journal",
    "get_fee_schedule",
    "list_profiles",
    "get_assets",
    "get_non_cash_assets",
    "get_assets_with_archived",
    "get_assets_to_settle",
    "get_other_listings",
    "get_categories",
    "get_asset_prices",
    "get_currency_pairs",
    "get_currency_rates",
    "get_reference_currency",
    "get_wrapper_lists",
    "get_account_details",
    "get_account_performance",
    "get_account_summaries",
    "get_global_performance",
    "get_price_freshness",
    "get_price_fetch_failures",
    "get_profile_overview",
    "get_fraction_operations",
    "get_share_exchange",
    "get_transfer",
    "get_transfer_rate",
];

/// What reads no portfolio, or acts on this computer and the user's portfolio only: the
/// demo's own commands, this build and its update, the log, and this computer's settings
/// (DEM-023) — the External provider, the scheduled fetch, AI agents allowed.
const OUTSIDE_THE_DEMO: &[&str] = &[
    "get_demo_state",
    // FST-021 — the first steps are always the user's portfolio's.
    "get_first_steps",
    // DEM-016 — the copies kept are the computer's; none is restored from the demo (DEM-022).
    "get_kept_copies",
    "open_demo",
    "leave_demo",
    "get_supported_exchanges",
    // FEE-035 — a computation on what the form holds: it reads no portfolio.
    "get_period_fee_rate",
    "get_capabilities",
    "get_startup_failure",
    // UPD-047 — a restore made before the portfolio was open, told once.
    "get_restored_at_start",
    "forget_restored_at_start",
    // UPD-047 — so is an update that failed.
    "get_failed_update",
    "forget_failed_update",
    // A start refused has no demo: these two are the computer's.
    "install_last_version",
    "open_download_page",
    "log_frontend",
    // REP-011 — a problem met in the demo is reported from it.
    "get_problem_report",
    "get_problem_report_message",
    "send_problem_report",
    "open_guide",
    "check_for_update",
    "download_update",
    "install_update",
    "get_price_provider_choice",
    "set_price_provider_choice",
    "get_scheduled_fetch_status",
    "configure_scheduled_fetch",
    "get_agent_connection_state",
    "set_agents_allowed",
    "get_agent_program_path",
];

/// Whether `command`, called with `arguments`, runs while the demo is open.
pub(crate) fn allowed_while_open(command: &str, arguments: &Value) -> bool {
    if READS_OF_THE_DEMO.contains(&command) || OUTSIDE_THE_DEMO.contains(&command) {
        return true;
    }
    // DEM-023, DEM-031 — a fetch under the launch's trigger, which a provider just chosen
    // starts (MKT-218), fetches for the user's portfolio; a refresh asked in the demo does
    // not (DEM-021).
    command == "fetch_all_asset_prices"
        && arguments.get("trigger").and_then(Value::as_str) == Some("Launch")
}

#[cfg(test)]
#[path = "guard_tests.rs"]
mod tests;
