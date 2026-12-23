use super::*;
use crate::context::fee_schedule::domain::{MockFeeCatchUpRepository, MockFeeScheduleRepository};
use crate::shared::domain::iso_date::day;

// FEE-043 — advance_cursor writes the FeeCatchUpRepository (a record of its
// own) and leaves the FeeSchedule row as it is.
#[tokio::test]
async fn advance_cursor_writes_the_fee_catch_up_repository() {
    let mut mock_catch_up = MockFeeCatchUpRepository::new();
    mock_catch_up
        .expect_upsert()
        .withf(|position: &FeeCatchUpPosition| {
            position.account_id == "acc-1"
                && position.asset_id == "asset-1"
                && position.last_applied_period == day("2026-08-31")
        })
        .once()
        .returning(Ok);

    // The schedules' storage expects nothing: a write there fails the test.
    let svc = FeeScheduleService::new(
        Box::new(MockFeeScheduleRepository::new()),
        Box::new(mock_catch_up),
    );

    svc.advance_cursor("acc-1", "asset-1", day("2026-08-31"))
        .await
        .unwrap();
}
