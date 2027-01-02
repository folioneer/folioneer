//! First steps (FST): which steps of a new portfolio are done, read from the portfolio as it
//! stands.
//!
//! Exercises the full stack: the use case, the services as the application builds them, a real
//! in-memory database; the backup file is the one stand-in. The portfolio is invented data.

mod common;
#[path = "common/portfolio.rs"]
mod portfolio;

use common::micro;
use folioneer_lib::use_cases::portfolio::first_steps::{
    BackupsKept, FirstSteps, FirstStepsUseCase,
};
use folioneer_lib::use_cases::transaction::cash::CashUseCase;
use portfolio::Portfolio;
use std::sync::Arc;

/// Whether a backup was saved; `None` when that cannot be read.
struct Backups(Option<bool>);

#[async_trait::async_trait]
impl BackupsKept for Backups {
    async fn was_backed_up(&self) -> anyhow::Result<bool> {
        self.0.ok_or_else(|| anyhow::anyhow!("unreadable"))
    }
}

const NOTHING_DONE: FirstSteps = FirstSteps {
    account: false,
    holdings: false,
    prices: false,
    backup: false,
};

/// The steps read with a price source chosen or not, and a backup saved or not.
async fn steps(p: &Portfolio, chosen: bool, saved: Option<bool>) -> FirstSteps {
    FirstStepsUseCase::new(
        Arc::clone(&p.services.account_service),
        Arc::clone(&p.services.asset_service) as _,
        Arc::new(move || chosen),
        Arc::new(Backups(saved)),
    )
    .read()
    .await
}

/// 500 paid into the account.
async fn deposited(p: &Portfolio, account: &str) {
    CashUseCase::new(
        Arc::clone(&p.services.account_service),
        Arc::clone(&p.services.asset_service) as _,
    )
    .record_deposit(
        account,
        folioneer_lib::context::account::EntryDate::on_the_day("2026-12-01".parse().expect("date")),
        micro(500),
        None,
    )
    .await
    .expect("deposit");
}

// FST-014, FST-022 — done once the portfolio says a backup was saved; not done when that
// cannot be read.
#[tokio::test]
async fn fst_014_a_saved_backup_is_done() {
    let p = Portfolio::new().await;
    for (saved, done) in [(Some(true), true), (Some(false), false), (None, false)] {
        assert_eq!(steps(&p, false, saved).await.backup, done, "{saved:?}");
    }
}

// FST-011-E1 — a new portfolio: nothing done.
#[tokio::test]
async fn fst_011_e1_a_new_portfolio_has_no_step_done() {
    let p = Portfolio::new().await;
    assert_eq!(steps(&p, false, Some(false)).await, NOTHING_DONE);
}

// FST-011, FST-012-E1, FST-012-E2 — an account, then a deposit: the holdings wait for a position.
#[tokio::test]
async fn fst_012_e2_cash_alone_does_not_bring_the_holdings_in() {
    let p = Portfolio::new().await;
    p.account("PEA", "EUR").await;
    let empty = steps(&p, false, Some(false)).await;
    assert_eq!((empty.account, empty.holdings), (true, false));

    let funded = p.account("CTO", "EUR").await;
    deposited(&p, &funded).await;
    let with_cash = steps(&p, false, Some(false)).await;
    assert_eq!((with_cash.account, with_cash.holdings), (true, false));

    let stock = p.stock("ACM", "EUR").await;
    p.opened(&funded, &stock, "2026-12-02", 10, 50).await;
    assert!(steps(&p, false, Some(false)).await.holdings);
}

// FST-013-E1 — a price source chosen, no price yet: done. FST-013-E2 — the source off, a price
// recorded: done; none recorded: not done.
#[tokio::test]
async fn fst_013_a_source_or_a_recorded_price_gets_prices() {
    let p = Portfolio::new().await;
    p.stock("ETF", "EUR").await;
    let bond = p.stock("BOND", "EUR").await;
    assert!(steps(&p, true, Some(false)).await.prices);
    assert!(!steps(&p, false, Some(false)).await.prices);
    p.priced(&bond, "2026-12-01", 42.0).await;
    assert!(steps(&p, false, Some(false)).await.prices);
}

// FST-013-E4 — the source off, a purchase whose price is not recorded: not done. FST-013-E3 —
// its price recorded: done.
#[tokio::test]
async fn fst_013_e3_e4_a_purchase_gets_prices_only_when_its_price_is_recorded() {
    let p = Portfolio::new().await;
    let account = p.account("PEA", "EUR").await;
    let stock = p.stock("ACM", "EUR").await;
    deposited(&p, &account).await;
    p.bought(&account, &stock, "2026-12-01", 10, 42).await;
    assert!(!steps(&p, false, Some(false)).await.prices);
    p.priced(&stock, "2026-12-01", 42.0).await;
    assert!(steps(&p, false, Some(false)).await.prices);
}

// FST-022, FST-022-E1 — what cannot be read is not met; what can is reported as it is.
#[tokio::test]
async fn fst_022_a_part_that_cannot_be_read_is_not_met() {
    let p = Portfolio::new().await;
    let account = p.account("PEA", "EUR").await;
    let stock = p.stock("ACM", "EUR").await;
    p.opened(&account, &stock, "2024-01-02", 10, 50).await;
    p.priced(&stock, "2026-12-01", 42.0).await;
    let all_but_the_backup = FirstSteps {
        account: true,
        holdings: true,
        prices: true,
        backup: false,
    };
    assert_eq!(steps(&p, false, None).await, all_but_the_backup);

    // One account unreadable, the first read: the other still brings the holdings in.
    let other = p.account("CTO", "EUR").await;
    p.opened(&other, &stock, "2024-01-02", 10, 50).await;
    let accounts = &p.services.account_service;
    let first = accounts.accounts_in_use().await.expect("accounts")[0]
        .id
        .clone();
    p.garbled(&first).await;
    let unreadable = accounts.get_all_transactions_for_account(&first).await;
    assert!(unreadable.is_err());
    assert_eq!(steps(&p, false, None).await, all_but_the_backup);

    p.damaged("asset_prices").await;
    p.damaged("transactions").await;
    let accounts_alone = FirstSteps {
        account: true,
        ..NOTHING_DONE
    };
    assert_eq!(steps(&p, false, Some(false)).await, accounts_alone);

    p.damaged("assets").await;
    p.damaged("accounts").await;
    assert_eq!(steps(&p, false, Some(false)).await, NOTHING_DONE);
}
