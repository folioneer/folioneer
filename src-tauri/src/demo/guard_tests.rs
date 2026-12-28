use super::*;
use serde_json::json;

// DEM-016 — a read of the portfolio runs, answered from the demo.
#[test]
fn dem_016_a_read_runs() {
    assert!(allowed_while_open("get_account_summaries", &json!({})));
    assert!(allowed_while_open("get_account_details", &json!({})));
}

// FST-021 — the first steps run while the demo is open, read from the user's portfolio.
#[test]
fn fst_021_the_first_steps_run_while_the_demo_is_open() {
    assert!(allowed_while_open("get_first_steps", &json!({})));
}

// FEE-035 — what a rate takes each period reads no portfolio: it runs in the demo too.
#[test]
fn fee_035_the_rate_of_a_period_is_read_while_the_demo_is_open() {
    assert!(allowed_while_open("get_period_fee_rate", &json!({})));
}

// REP-S8, REP-011 — a problem met in the demo is reported without leaving it.
#[test]
fn rep_s8_a_problem_is_reported_from_the_demo() {
    for command in [
        "get_problem_report",
        "get_problem_report_message",
        "send_problem_report",
        "open_guide",
    ] {
        assert!(allowed_while_open(command, &json!({})), "{command}");
    }
}

// DEM-020 — a recording, a correction or a removal is refused.
#[test]
fn dem_020_a_write_is_refused() {
    for command in [
        "buy_holding",
        "correct_transaction",
        "delete_account",
        "confirm_import",
        "set_reference_currency",
        "set_portfolio_country",
    ] {
        assert!(!allowed_while_open(command, &json!({})), "{command}");
    }
}

// DEM-021 — a refresh or a backfill asked in the demo is refused.
#[test]
fn dem_021_a_refresh_asked_in_the_demo_is_refused() {
    assert!(!allowed_while_open(
        "fetch_all_asset_prices",
        &json!({ "trigger": "Manual" })
    ));
    assert!(!allowed_while_open(
        "fetch_account_asset_prices",
        &json!({})
    ));
    assert!(!allowed_while_open(
        "backfill_holding_price_history",
        &json!({})
    ));
}

// DEM-022 — an export is refused.
#[test]
fn dem_022_an_export_is_refused() {
    assert!(!allowed_while_open("export_portfolio", &json!({})));
    for command in [
        "pick_export_folder",
        "pick_backup_file",
        "save_backup",
        "compare_restore",
        "restore_portfolio",
    ] {
        assert!(!allowed_while_open(command, &json!({})), "{command}");
    }
    // DEM-016 — the copies kept on this computer are listed all the same.
    assert!(allowed_while_open("get_kept_copies", &json!({})));
}

// DEM-023-E1 — a provider chosen in the demo fetches for the user's portfolio.
#[test]
fn dem_023_e1_a_provider_chosen_fetches_for_the_user() {
    assert!(allowed_while_open("set_price_provider_choice", &json!({})));
    assert!(allowed_while_open(
        "fetch_all_asset_prices",
        &json!({ "trigger": "Launch" })
    ));
}

// DEM-023 — the connection of AI agents belongs to the installation, not to the portfolio.
#[test]
fn dem_023_the_agents_settings_run_while_the_demo_is_open() {
    assert!(allowed_while_open("get_agent_program", &json!({})));
    assert!(allowed_while_open("set_agents_allowed", &json!({})));
}

// DEM-023A — choosing the profile in use is refused.
#[test]
fn dem_023a_choosing_the_profile_in_use_is_refused() {
    assert!(!allowed_while_open("set_profile_in_use", &json!({})));
}
