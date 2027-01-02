//! The deletion of an account (ACC-018 to ACC-020): refused while it has a transfer with
//! another one, allowed once archived.

use super::*;
use folioneer_lib::context::account::TransferToDelete;
use folioneer_lib::use_cases::portfolio::account_deletion::AccountDeletionSummary;

impl Ctx {
    fn deletion(&self) -> AccountDeletionUseCase {
        AccountDeletionUseCase::new(
            Arc::clone(&self.accounts),
            Arc::clone(&self.services.transactions),
            Arc::clone(&self.services.fee_schedules),
        )
    }

    async fn delete(&self, account_id: &str) -> Result<(), AccountError> {
        self.deletion().delete_account(account_id).await
    }

    async fn what_goes(&self, account_id: &str) -> AccountDeletionSummary {
        let summary = self.deletion().get_summary(account_id).await;
        summary.expect("what a deletion would take")
    }

    async fn is_gone(&self, account_id: &str) -> bool {
        let found = self.accounts.get_by_id(account_id).await.expect("read");
        found.is_none()
    }

    /// The transfers the refusal to delete the account gives, nothing being deleted.
    async fn refused_for(&self, account_id: &str) -> Vec<TransferToDelete> {
        let before = self.written(&[account_id]).await;
        let refused = self.delete(account_id).await.expect_err("refused");
        assert_eq!(self.written(&[account_id]).await, before);
        let AccountError::AccountHasTransfers { transfers } = refused else {
            panic!("the transfers' refusal was expected, got {refused:?}");
        };
        assert_eq!(self.what_goes(account_id).await.transfers, transfers);
        transfers
    }

    async fn cash_of(&self, account_id: &str) -> i64 {
        let holdings = self.accounts.get_holdings_for_account(account_id).await;
        let holdings = holdings.expect("holdings");
        let cash = holdings.iter().find(|held| held.asset_id != self.share);
        cash.map_or(0, |held| held.quantity)
    }

    /// `amount` of cash moved from one account to the other: the transfer.
    async fn move_cash(&self, from: &str, to: &str, date: &str, amount: i64) -> String {
        let sides = self
            .transfer
            .record_cash_transfer(from, to, cash(date, amount))
            .await
            .expect("transfer");
        sides[0].transfer_id.clone().expect("a transfer")
    }

    async fn move_shares(&self, from: &str, to: &str, date: &str) -> String {
        let parts = self
            .transfer
            .record_transfer(from, to, self.share.clone(), sent(date))
            .await
            .expect("transfer");
        parts[0].transfer_id.clone().expect("a transfer")
    }
}

// ACC-S25 — an account that sent shares to another is not deleted.
#[tokio::test]
async fn acc_s25_an_account_that_sent_shares_to_another() {
    let ctx = ctx().await;
    let old = ctx.account("Old Broker").await;
    let bank = ctx.account("Bank").await;
    ctx.deposit(&old, "2024-01-02", micro(500)).await;
    ctx.buy(&old, "2024-01-03", 10, 50).await;
    let transfer_id = ctx.move_shares(&old, &bank, "2024-03-12").await;

    let named = TransferToDelete {
        transfer_id,
        date: day("2024-03-12"),
        asset_id: ctx.share.clone(),
        end: TransferEnd::Sending,
        account_archived: false,
        other_account_id: bank.clone(),
        other_account_name: "Bank".to_string(),
        other_account_archived: false,
    };
    assert_eq!(ctx.refused_for(&old).await, std::slice::from_ref(&named));
    // The account that received them is not deleted either.
    let from_bank = ctx.refused_for(&bank).await;
    assert_eq!(from_bank[0].end, TransferEnd::Receiving);
    assert_eq!(from_bank[0].other_account_name, "Old Broker");
}

// ACC-019B — the transfers to delete first are given the oldest first, one entry each.
#[tokio::test]
async fn acc_019b_the_transfers_to_delete_are_given_the_oldest_first() {
    let ctx = ctx().await;
    let old = ctx.account("Old Broker").await;
    let bank = ctx.account("Bank").await;
    let savings = ctx.account("Savings").await;
    ctx.deposit(&old, "2024-01-02", micro(1_000)).await;
    ctx.buy(&old, "2024-01-03", 10, 50).await;
    ctx.move_cash(&old, &savings, "2024-06-04", micro(100))
        .await;
    ctx.move_shares(&old, &bank, "2024-03-12").await;
    ctx.move_cash(&savings, &old, "2024-06-04", micro(20)).await;

    let transfers = ctx.refused_for(&old).await;
    let read: Vec<_> = transfers
        .iter()
        .map(|transfer| {
            (
                transfer.date,
                transfer.other_account_name.as_str(),
                transfer.end,
            )
        })
        .collect();
    assert_eq!(
        read,
        [
            (day("2024-03-12"), "Bank", TransferEnd::Sending),
            (day("2024-06-04"), "Savings", TransferEnd::Sending),
            (day("2024-06-04"), "Savings", TransferEnd::Receiving),
        ]
    );
}

// ACC-S26 — once its transfer is deleted, the account is too.
#[tokio::test]
async fn acc_s26_once_its_transfer_is_deleted() {
    let ctx = ctx().await;
    let old = ctx.account("Old Broker").await;
    let bank = ctx.account("Bank").await;
    ctx.deposit(&old, "2024-01-02", micro(500)).await;
    let transfer_id = ctx.move_cash(&old, &bank, "2024-01-03", micro(500)).await;
    assert_eq!(ctx.refused_for(&old).await.len(), 1);

    let cancelled = ctx.accounts.cancel_transfer(&transfer_id).await;
    cancelled.expect("cancelled");
    ctx.delete(&old).await.expect("deleted");

    assert!(ctx.is_gone(&old).await);
    assert_eq!(ctx.cash_of(&bank).await, 0);
}

// ACC-S27 — a transfer with an archived account waits for it to be unarchived.
#[tokio::test]
async fn acc_s27_a_transfer_with_an_archived_account_waits_for_it() {
    let ctx = ctx().await;
    let old = ctx.account("Old Broker").await;
    let bank = ctx.account("Bank").await;
    ctx.deposit(&old, "2019-01-02", micro(300)).await;
    let transfer_id = ctx.move_cash(&old, &bank, "2019-01-03", micro(300)).await;
    ctx.archive(&old).await;

    let to_delete = ctx.refused_for(&bank).await;
    assert!(to_delete[0].other_account_archived);
    assert!(!to_delete[0].account_archived);
    let waits = ctx.accounts.cancel_transfer(&transfer_id).await;
    assert!(
        matches!(waits, Err(AccountError::ArchivedAccount { .. })),
        "{waits:?}"
    );

    ctx.accounts.unarchive(&old).await.expect("unarchived");
    let cancelled = ctx.accounts.cancel_transfer(&transfer_id).await;
    cancelled.expect("cancelled");
    ctx.delete(&bank).await.expect("deleted");

    assert!(ctx.is_gone(&bank).await);
    assert_eq!(ctx.cash_of(&old).await, micro(300));
}

// ACC-S28 — the past figures of the portfolio no longer count the account deleted.
#[tokio::test]
async fn acc_s28_the_past_figures_no_longer_count_the_account() {
    let ctx = ctx().await;
    let old = ctx.account("Old Broker").await;
    let bank = ctx.account("Bank").await;
    for (account, price) in [(&old, 90), (&bank, 130)] {
        ctx.deposit(account, "2018-01-02", micro(500)).await;
        ctx.buy(account, "2018-01-03", 10, 50).await;
        ctx.sell(account, "2018-11-01", 10, price).await;
    }
    let gained = || async {
        let years = ctx.performance(None, None).await.yearly;
        let of_2018 = years.iter().find(|year| year.year == 2018);
        of_2018.expect("2018").pnl
    };
    assert_eq!(gained().await, micro(1_200));

    ctx.delete(&old).await.expect("deleted");

    assert!(ctx.is_gone(&old).await);
    assert_eq!(gained().await, micro(800));
}

// ACC-S29 — an archived account is deleted without being unarchived.
#[tokio::test]
async fn acc_s29_an_archived_account_is_deleted() {
    let ctx = ctx().await;
    let old = ctx.account("Old Broker").await;
    for day_of_month in ["02", "03", "04", "05", "06", "07"] {
        let date = format!("2019-01-{day_of_month}");
        ctx.deposit(&old, &date, micro(50)).await;
        ctx.withdraw(&old, &date, micro(50)).await;
    }
    ctx.archive(&old).await;
    let what_goes = ctx.what_goes(&old).await;
    assert_eq!(
        (what_goes.holding_count, what_goes.transaction_count),
        (0, 12)
    );

    ctx.delete(&old).await.expect("deleted");

    assert!(ctx.is_gone(&old).await);
    let left: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM transactions")
        .fetch_one(&ctx.pool)
        .await
        .expect("counted");
    assert_eq!(left, 0);
}

// ACC-S30 — an account never used takes nothing with it.
#[tokio::test]
async fn acc_s30_an_account_created_by_mistake_is_deleted() {
    let ctx = ctx().await;
    let bnak = ctx.account("Bnak").await;
    let bank = ctx.account("Bank").await;
    ctx.deposit(&bank, "2024-01-02", micro(500)).await;
    let what_goes = ctx.what_goes(&bnak).await;
    assert_eq!(what_goes.transaction_count, 0);
    assert_eq!(what_goes.fee_schedule_count, 0);

    ctx.delete(&bnak).await.expect("deleted");

    assert!(ctx.is_gone(&bnak).await);
    assert_eq!(ctx.cash_of(&bank).await, micro(500));
}

// ACC-S31 — the money transferred is spent: the transfer stays, and so does the account, which
// can be archived.
#[tokio::test]
async fn acc_s31_the_money_transferred_is_spent_the_account_stays() {
    let ctx = ctx().await;
    let old = ctx.account("Old Broker").await;
    let bank = ctx.account("Bank").await;
    ctx.deposit(&old, "2024-01-02", micro(500)).await;
    let transfer_id = ctx.move_cash(&old, &bank, "2024-01-03", micro(500)).await;
    ctx.buy(&bank, "2024-01-04", 10, 50).await;
    assert_eq!(ctx.refused_for(&old).await.len(), 1);

    let refused = ctx.accounts.cancel_transfer(&transfer_id).await;
    assert!(
        matches!(refused, Err(AccountError::InsufficientCash { .. })),
        "{refused:?}"
    );

    assert_eq!(ctx.refused_for(&old).await.len(), 1);
    ctx.archive(&old).await;
}

// ACC-S32 — a part an account already gone left alone keeps nothing from being deleted.
#[tokio::test]
async fn acc_s32_shares_left_by_an_account_gone_keep_nothing() {
    let ctx = ctx().await;
    let old = ctx.account("Old Broker").await;
    let bank = ctx.account("Bank").await;
    ctx.deposit(&old, "2024-01-02", micro(500)).await;
    ctx.buy(&old, "2024-01-03", 10, 50).await;
    ctx.move_shares(&old, &bank, "2024-03-12").await;
    // As an earlier version did, which asked nothing.
    let mut unit = ctx.services.transactions.begin().await.expect("begun");
    let removed = ctx.accounts.delete_in(&mut unit, &old).await;
    removed.expect("removed");
    unit.commit().await.expect("committed");
    assert_eq!(ctx.what_goes(&bank).await.transfers, []);

    ctx.delete(&bank).await.expect("deleted");
    assert!(ctx.is_gone(&bank).await);
}

// ACC-S33 — an archived account that has a transfer is told to be unarchived first.
#[tokio::test]
async fn acc_s33_an_archived_account_that_has_a_transfer_stays() {
    let ctx = ctx().await;
    let old = ctx.account("Old Broker").await;
    let bank = ctx.account("Bank").await;
    ctx.deposit(&old, "2024-01-02", micro(500)).await;
    ctx.buy(&old, "2024-01-03", 10, 50).await;
    ctx.move_shares(&old, &bank, "2024-03-12").await;
    ctx.archive(&old).await;

    let to_delete = ctx.refused_for(&old).await;
    assert!(to_delete[0].account_archived);
    assert!(!to_delete[0].other_account_archived);
}

// ACC-020 — a fee schedule that is not active goes with the account: it is counted too.
#[tokio::test]
async fn acc_020_every_fee_schedule_is_counted() {
    let ctx = ctx().await;
    let old = ctx.account("Old Broker").await;
    ctx.deposit(&old, "2024-01-02", micro(500)).await;
    ctx.buy(&old, "2024-01-03", 10, 50).await;
    let (rate, start) = (12_000_000, day("2024-01-01"));
    let schedules = ctx.schedules();
    schedules
        .create_fee_schedule(
            &old,
            ctx.share.clone(),
            rate,
            FeeFrequency::Monthly,
            start,
            None,
        )
        .await
        .expect("schedule");
    schedules
        .update_fee_schedule(&old, &ctx.share, rate, None, false, start)
        .await
        .expect("no longer active");
    assert_eq!(ctx.what_goes(&old).await.fee_schedule_count, 1);
}
