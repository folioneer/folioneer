//! A position a management fee empties is a closed one, at the date of that fee: today, at a
//! past date, and when it was recorded before this was so (ACD-043A to ACD-043C, ACD-S7 to
//! ACD-S11).

#[path = "common/portfolio.rs"]
mod portfolio;

use folioneer_lib::context::account::EntryDate;
use std::sync::Arc;

use folioneer_lib::core::today::reading_at;
use folioneer_lib::shared::domain::quantity::from_surface;
use folioneer_lib::use_cases::portfolio::account_details::{
    AccountDetailsResponse, AccountDetailsUseCase,
};
use folioneer_lib::use_cases::transaction::management_fee::ManagementFeeUseCase;
use portfolio::Portfolio;

const TODAY: &str = "2026-08-15";
const EURO: i64 = 1_000_000;

/// An account whose management fees are entered, holding units of Ardent since 2023.
struct Held {
    p: Portfolio,
    account: String,
    ardent: String,
}

impl Held {
    async fn units(units: i64) -> Self {
        let p = Portfolio::new().await;
        let account = p.account("Life insurance", "EUR").await;
        p.services
            .account_service
            .update(
                account.clone(),
                "Life insurance".into(),
                String::new(),
                "EUR".into(),
                true,
            )
            .await
            .expect("management fees on");
        let ardent = p.stock("ARDENT", "EUR").await;
        p.opened(&account, &ardent, "2023-05-02", units, 10).await;
        Self { p, account, ardent }
    }

    /// A management fee that leaves `left` units.
    async fn fee_leaving(&self, date: &str, left: i64) {
        ManagementFeeUseCase::new(
            Arc::clone(&self.p.services.account_service),
            Arc::clone(&self.p.services.asset_service) as _,
            Arc::clone(&self.p.services.fee_schedules),
        )
        .record_management_fee_entry(
            &self.account,
            self.ardent.clone(),
            EntryDate::on_the_day(date.parse().expect("a date")),
            None,
            Some(from_surface(left * EURO)),
            None,
        )
        .await
        .expect("fee");
    }

    async fn page(&self, as_of: Option<&str>) -> AccountDetailsResponse {
        let details = AccountDetailsUseCase::new(
            Arc::clone(&self.p.services.account_service),
            Arc::clone(&self.p.services.asset_service) as _,
            Arc::clone(&self.p.services.currency_service),
        );
        reading_at(
            TODAY.parse().expect("a date"),
            details.get_account_details(
                &self.account,
                as_of.map(|date| date.parse().expect("a date")),
            ),
        )
        .await
        .expect("details")
    }

    /// Ardent's closing date and realized gain among the closed positions.
    async fn closed(&self, as_of: Option<&str>) -> Option<(String, i64)> {
        let page = self.page(as_of).await;
        let row = page.closed_holdings.into_iter().next()?;
        assert_eq!(row.asset_id, self.ardent);
        Some((row.last_sold_date.to_string(), row.realized_pnl))
    }

    /// The units of Ardent among the positions held, as decimal text.
    async fn held(&self, as_of: Option<&str>) -> Option<String> {
        let page = self.page(as_of).await;
        let line = page
            .holdings
            .into_iter()
            .find(|h| h.asset_id == self.ardent);
        line.map(|line| line.quantity)
    }

    async fn stored_date(&self) -> Option<String> {
        sqlx::query_scalar("SELECT last_sold_date FROM holdings WHERE asset_id = ?")
            .bind(&self.ardent)
            .fetch_one(&self.p.pool)
            .await
            .expect("the holding")
    }
}

#[tokio::test]
async fn acd_s7_fees_that_use_up_what_is_left_close_the_position_at_their_date() {
    let held = Held::units(100).await;
    held.p
        .sold(&held.account, &held.ardent, "2024-03-04", 75, 12)
        .await;
    held.fee_leaving("2026-06-30", 0).await;
    let closed = ("2026-06-30".to_string(), 150 * EURO);
    assert_eq!(held.closed(None).await, Some(closed));
    assert_eq!(held.held(None).await, None);
}

#[tokio::test]
async fn acd_s8_an_account_whose_only_position_ended_so_has_closed_positions() {
    let held = Held::units(100).await;
    held.fee_leaving("2026-06-30", 0).await;
    assert_eq!(held.held(None).await, None);
    assert_eq!(held.closed(None).await, Some(("2026-06-30".to_string(), 0)));
}

#[tokio::test]
async fn acd_s9_the_account_read_at_a_past_date() {
    let held = Held::units(100).await;
    held.fee_leaving("2026-06-30", 0).await;
    assert_eq!(held.held(Some("2026-05-31")).await.as_deref(), Some("100"));
    assert_eq!(held.closed(Some("2026-05-31")).await, None);
    assert_eq!(held.held(Some("2026-07-31")).await, None);
    let closed = ("2026-06-30".to_string(), 0);
    assert_eq!(held.closed(Some("2026-07-31")).await, Some(closed));
}

#[tokio::test]
async fn acd_s10_a_fee_that_takes_only_a_part_leaves_the_position_open() {
    let held = Held::units(100).await;
    held.fee_leaving("2026-06-30", 98).await;
    assert_eq!(held.held(None).await.as_deref(), Some("98"));
    assert_eq!(held.closed(None).await, None);
    assert_eq!(held.stored_date().await, None);
}

/// ACD-043B — a sale's date stays under a later fee that leaves units.
#[tokio::test]
async fn acd_043b_a_fee_that_leaves_units_keeps_an_earlier_sales_date() {
    let held = Held::units(100).await;
    held.p
        .sold(&held.account, &held.ardent, "2024-03-04", 50, 12)
        .await;
    held.fee_leaving("2026-06-30", 40).await;
    assert_eq!(held.stored_date().await.as_deref(), Some("2024-03-04"));
}

const MIGRATION: &str = include_str!("../migrations/202612250001_positions_emptied_by_a_fee.sql");

/// The migration's own statement, run again on a position as it stood before the rule.
async fn updated(held: &Held, stored: Option<&str>) {
    sqlx::query("UPDATE holdings SET last_sold_date = ? WHERE asset_id = ?")
        .bind(stored)
        .bind(&held.ardent)
        .execute(&held.p.pool)
        .await
        .expect("as it stood");
    sqlx::raw_sql(MIGRATION)
        .execute(&held.p.pool)
        .await
        .expect("the migration");
}

#[tokio::test]
async fn acd_s11_a_position_emptied_before_the_update_is_closed_at_the_fees_date() {
    let held = Held::units(100).await;
    held.fee_leaving("2026-03-31", 0).await;
    updated(&held, None).await;
    assert_eq!(held.closed(None).await, Some(("2026-03-31".to_string(), 0)));
}

/// ACD-043C — an earlier sale's date gives way to the fee's.
#[tokio::test]
async fn acd_043c_the_update_replaces_an_earlier_sales_date() {
    let held = Held::units(100).await;
    held.p
        .sold(&held.account, &held.ardent, "2024-03-04", 50, 12)
        .await;
    held.fee_leaving("2026-03-31", 0).await;
    updated(&held, Some("2024-03-04")).await;
    assert_eq!(held.stored_date().await.as_deref(), Some("2026-03-31"));
}

/// ACD-043C — a position a sale closed after a fee, and one still held, stay as they are.
#[tokio::test]
async fn acd_043c_the_update_leaves_the_other_positions_alone() {
    let sold = Held::units(100).await;
    sold.fee_leaving("2026-03-31", 40).await;
    sold.p
        .sold(&sold.account, &sold.ardent, "2026-05-04", 40, 12)
        .await;
    updated(&sold, Some("2026-05-04")).await;
    assert_eq!(sold.stored_date().await.as_deref(), Some("2026-05-04"));

    let open = Held::units(100).await;
    open.fee_leaving("2026-03-31", 40).await;
    updated(&open, None).await;
    assert_eq!(open.stored_date().await, None);
}
