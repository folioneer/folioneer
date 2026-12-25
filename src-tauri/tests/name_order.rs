//! #1384 — the accounts come in one order by name, whoever lists them.

#[path = "common/portfolio.rs"]
mod portfolio;

use std::sync::Arc;

use folioneer_lib::use_cases::portfolio::account_summary::AccountSummaryUseCase;
use portfolio::Portfolio;

/// Names in their order: the case ignored, an accented letter with its plain one.
const IN_ORDER: [&str; 6] = ["Assurance", "Épargne", "Nord", "Œuvres", "Paris", "zurich"];

/// The same, recorded in another order.
const RECORDED: [&str; 6] = ["zurich", "Œuvres", "Nord", "Épargne", "Paris", "Assurance"];

// CLI-018 — the accounts listed to the command line and to an AI agent.
#[tokio::test]
async fn cli_018_the_accounts_come_by_name() {
    let p = Portfolio::new().await;
    for name in RECORDED {
        p.account(name, "EUR").await;
    }
    let accounts = p.services.account_service.get_all_by_name().await;
    let accounts = accounts.expect("accounts");
    let names: Vec<&str> = accounts.iter().map(|a| a.name.as_str()).collect();
    assert_eq!(names, IN_ORDER);
}

// ACC-051 — the holders, each named on one account.
#[tokio::test]
async fn acc_051_the_holders_come_in_the_same_order() {
    let p = Portfolio::new().await;
    for name in RECORDED {
        let account = p.account(&format!("CTO {name}"), "EUR").await;
        let service = &p.services.account_service;
        let named = service.set_holder(&account, Some(name.to_string())).await;
        named.expect("named");
    }
    let summaries = AccountSummaryUseCase::new(
        Arc::clone(&p.services.account_service),
        Arc::clone(&p.services.asset_service) as _,
        Arc::clone(&p.services.currency_service),
    );
    let read = summaries.get_account_summaries().await.expect("read");
    assert_eq!(read.holders, IN_ORDER);
}
