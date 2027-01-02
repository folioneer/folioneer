//! The first steps of a portfolio an agent starts, from end to end, over a real portfolio.

use std::sync::Arc;

use serde_json::json;

use super::end_to_end_tests::{session, workbench};
use crate::use_cases::portfolio::account_deletion::AccountDeletionUseCase;
use crate::use_cases::portfolio::first_steps::FirstStepsUseCase;

// FST-S1 — with no account, an agent creates one and records the holdings: the first two steps
// are done.
#[tokio::test]
async fn fst_s1_a_portfolio_started_by_an_ai_agent() {
    let data_dir = tempfile::tempdir().expect("tempdir");
    let bench = workbench(data_dir.path()).await;
    // The bench comes with an account; this portfolio starts with none.
    let removal = AccountDeletionUseCase::new(
        Arc::clone(&bench.accounts),
        Arc::clone(&bench.transactions),
        Arc::clone(&bench.fee_schedules),
    );
    for account in bench.accounts.get_all().await.expect("accounts") {
        removal.delete_account(&account.id).await.expect("deleted");
    }
    let first_steps = FirstStepsUseCase::new(
        Arc::clone(&bench.accounts) as _,
        Arc::clone(&bench.assets) as _,
        Arc::new(|| false),
        Arc::new(crate::core::PortfolioStore::new(
            bench.pool.clone(),
            data_dir.path().to_path_buf(),
            "0.33.0",
        )),
    );
    let before = first_steps.read().await;
    assert_eq!((before.account, before.holdings), (false, false));

    let granted = session(&bench.connections).await;
    for (tool, arguments) in [
        ("add_account", json!({ "name": "PEA", "currency": "EUR" })),
        (
            "add_asset",
            json!({ "name": "Ardent", "reference": "ARD", "currency": "EUR", "kind": "Custom" }),
        ),
        (
            "record_opening_balance",
            json!({ "account": "PEA", "asset": "Ardent", "quantity": "10", "total_cost": "420", "date": "2026-01-05" }),
        ),
    ] {
        bench
            .tools
            .call(&granted, tool, &arguments)
            .await
            .unwrap_or_else(|refusal| panic!("{tool}: {refusal:?}"));
    }

    let holdings = bench
        .tools
        .call(&granted, "list_holdings", &json!({ "account": "PEA" }))
        .await
        .expect("read");
    let held = holdings.to_string();
    assert!(held.contains("Ardent") && held.contains("\"10\""), "{held}");
    let after = first_steps.read().await;
    assert_eq!((after.account, after.holdings), (true, true));
}
