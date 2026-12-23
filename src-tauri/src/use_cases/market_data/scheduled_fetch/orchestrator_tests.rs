use super::super::repository::MockScheduledFetchRepository;
use super::*;
use crate::context::asset::NoDataProvider;
use crate::shared::infrastructure::container::AppContainer;
use crate::shared::infrastructure::scheduler::MockDailyFetchScheduler;
use mockall::Sequence;

// SPF-070 — a build without a provider removes the daily download a build that had
// one left behind, so nothing wakes up to fetch what cannot be fetched.
#[tokio::test]
async fn a_leftover_schedule_is_removed_when_there_is_no_provider() {
    let mut scheduler = MockDailyFetchScheduler::new();
    scheduler
        .expect_is_registered()
        .times(1)
        .returning(|| Ok(true));
    scheduler.expect_remove().times(1).returning(|| Ok(()));

    drop_schedule_without_provider(&scheduler).await;
}

// SPF-070 — nothing registered, nothing to remove: the start-up path stays quiet.
#[tokio::test]
async fn nothing_is_removed_when_no_schedule_is_registered() {
    let mut scheduler = MockDailyFetchScheduler::new();
    scheduler
        .expect_is_registered()
        .times(1)
        .returning(|| Ok(false));
    scheduler.expect_remove().never();

    drop_schedule_without_provider(&scheduler).await;
}

// SPF-070 — a scheduler that cannot be read or cannot remove is logged, never
// surfaced: the application starts, and the next start tries again.
#[tokio::test]
async fn a_scheduler_that_fails_does_not_break_the_start_up() {
    let mut unreadable = MockDailyFetchScheduler::new();
    unreadable
        .expect_is_registered()
        .returning(|| Err(anyhow::anyhow!("scheduler unavailable")));
    unreadable.expect_remove().never();
    drop_schedule_without_provider(&unreadable).await;

    let mut stubborn = MockDailyFetchScheduler::new();
    stubborn.expect_is_registered().returning(|| Ok(true));
    stubborn
        .expect_remove()
        .returning(|| Err(anyhow::anyhow!("removal refused")));
    drop_schedule_without_provider(&stubborn).await;
}

fn today() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 6, 10).expect("valid date")
}

/// The orchestrator over the given configuration and scheduler: the portfolio is empty, and the
/// configuration never reads it.
fn make_orchestrator(
    repository: MockScheduledFetchRepository,
    scheduler: MockDailyFetchScheduler,
) -> ScheduledFetchOrchestrator {
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .connect_lazy("sqlite::memory:")
        .expect("test pool");
    let services = AppContainer::build(pool, None, None, None);
    ScheduledFetchOrchestrator::new(
        services.account_service,
        services.asset_service,
        Arc::new(NoDataProvider),
        services.currency_service,
        Arc::new(repository),
        Arc::new(scheduler),
        Arc::new(|| today().and_hms_opt(23, 0, 0).expect("valid time")),
    )
}

// -------------------------------------------------------------------------
// backfill_window — SPF-031/036
// -------------------------------------------------------------------------

// SPF-031 — no prior successful run → the window starts 30 days back.
#[test]
fn backfill_window_defaults_to_30_days_back_when_no_prior_success() {
    let (from, to) = backfill_window(None, today());
    assert_eq!(from, today() - chrono::Duration::days(30));
    assert_eq!(to, today());
}

// SPF-031/033 (#729) — a recent prior success anchors the window to the day before its
// trigger day: a session still open at that trigger, even east of its market, is written
// by this run.
#[test]
fn backfill_window_starts_the_day_before_the_last_success_trigger_day() {
    let last_success = today() - chrono::Duration::days(5);
    let (from, to) = backfill_window(Some(last_success), today());
    assert_eq!(from, last_success - chrono::Duration::days(1));
    assert_eq!(to, today());
}

// SPF-031 — a prior success older than 30 days is capped, never reaching
// further back than the 30-day window.
#[test]
fn backfill_window_caps_at_30_days_when_last_success_is_older() {
    let last_success = today() - chrono::Duration::days(40);
    let (from, _to) = backfill_window(Some(last_success), today());
    assert_eq!(from, today() - chrono::Duration::days(30));
}

// -------------------------------------------------------------------------
// configure — SPF-011/012/013/019
// -------------------------------------------------------------------------

// SPF-019 — an invalid trigger time is rejected before any scheduler/repo call.
#[tokio::test]
async fn configure_rejects_invalid_trigger_time_without_side_effects() {
    let mut scheduler = MockDailyFetchScheduler::new();
    scheduler.expect_register().times(0);
    scheduler.expect_remove().times(0);
    let mut repository = MockScheduledFetchRepository::new();
    repository.expect_save_configuration().times(0);

    let orchestrator = make_orchestrator(repository, scheduler);

    let err = orchestrator
        .configure(true, "24:00".to_string())
        .await
        .unwrap_err();
    assert!(
        matches!(err, ScheduledFetchError::InvalidTriggerTime),
        "got: {err:?}"
    );
}

// SPF-012 — enabling registers the OS schedule BEFORE persisting the configuration.
#[tokio::test]
async fn configure_enabling_registers_before_persisting() {
    let mut sequence = Sequence::new();
    let mut scheduler = MockDailyFetchScheduler::new();
    scheduler
        .expect_register()
        .times(1)
        .withf(|t| t == "19:00")
        .in_sequence(&mut sequence)
        .returning(|_| Ok(()));
    let mut repository = MockScheduledFetchRepository::new();
    repository
        .expect_save_configuration()
        .times(1)
        .withf(|enabled, trigger_time| *enabled && trigger_time == "19:00")
        .in_sequence(&mut sequence)
        .returning(|_, _| Ok(()));

    let orchestrator = make_orchestrator(repository, scheduler);

    let result = orchestrator.configure(true, "19:00".to_string()).await;
    assert!(result.is_ok(), "got: {result:?}");
}

// SPF-012 — disabling removes the OS schedule before persisting.
#[tokio::test]
async fn configure_disabling_removes_schedule_before_persisting() {
    let mut sequence = Sequence::new();
    let mut scheduler = MockDailyFetchScheduler::new();
    scheduler
        .expect_remove()
        .times(1)
        .in_sequence(&mut sequence)
        .returning(|| Ok(()));
    let mut repository = MockScheduledFetchRepository::new();
    repository
        .expect_save_configuration()
        .times(1)
        .withf(|enabled, _| !*enabled)
        .in_sequence(&mut sequence)
        .returning(|_, _| Ok(()));

    let orchestrator = make_orchestrator(repository, scheduler);

    let result = orchestrator.configure(false, "22:15".to_string()).await;
    assert!(result.is_ok(), "got: {result:?}");
}

// SPF-012 — changing the trigger time while enabled re-registers (not just
// persists) the OS schedule at the new time.
#[tokio::test]
async fn configure_changing_time_reregisters_schedule() {
    let mut scheduler = MockDailyFetchScheduler::new();
    scheduler
        .expect_register()
        .times(1)
        .withf(|t| t == "06:30")
        .returning(|_| Ok(()));
    let mut repository = MockScheduledFetchRepository::new();
    repository
        .expect_save_configuration()
        .times(1)
        .returning(|_, _| Ok(()));

    let orchestrator = make_orchestrator(repository, scheduler);

    let result = orchestrator.configure(true, "06:30".to_string()).await;
    assert!(result.is_ok(), "got: {result:?}");
}

// SPF-013 — a registration failure is surfaced and the configuration is
// left unchanged (save_configuration is never called).
#[tokio::test]
async fn configure_registration_failure_leaves_configuration_unchanged() {
    let mut scheduler = MockDailyFetchScheduler::new();
    scheduler
        .expect_register()
        .times(1)
        .returning(|_| Err(anyhow::anyhow!("systemctl unavailable")));
    let mut repository = MockScheduledFetchRepository::new();
    repository.expect_save_configuration().times(0);

    let orchestrator = make_orchestrator(repository, scheduler);

    let err = orchestrator
        .configure(true, "19:00".to_string())
        .await
        .unwrap_err();
    assert!(
        matches!(err, ScheduledFetchError::ScheduleRegistrationFailed),
        "got: {err:?}"
    );
}

// SPF-013 — a removal failure is surfaced and the configuration is left unchanged.
#[tokio::test]
async fn configure_removal_failure_leaves_configuration_unchanged() {
    let mut scheduler = MockDailyFetchScheduler::new();
    scheduler
        .expect_remove()
        .times(1)
        .returning(|| Err(anyhow::anyhow!("systemctl unavailable")));
    let mut repository = MockScheduledFetchRepository::new();
    repository.expect_save_configuration().times(0);

    let orchestrator = make_orchestrator(repository, scheduler);

    let err = orchestrator
        .configure(false, "19:00".to_string())
        .await
        .unwrap_err();
    assert!(
        matches!(err, ScheduledFetchError::ScheduleRemovalFailed),
        "got: {err:?}"
    );
}

// -------------------------------------------------------------------------
// self_heal — SPF-015
// -------------------------------------------------------------------------

// SPF-015 — an enabled configuration re-registers the OS schedule on app
// start (repairs a missing/stale entry, e.g. after the app binary moved).
#[tokio::test]
async fn self_heal_reregisters_when_enabled() {
    let mut repository = MockScheduledFetchRepository::new();
    repository
        .expect_get_configuration()
        .times(1)
        .returning(|| {
            Ok(ScheduledFetchConfiguration::restore(
                true,
                "19:00".to_string(),
            ))
        });
    let mut scheduler = MockDailyFetchScheduler::new();
    scheduler
        .expect_register()
        .times(1)
        .withf(|trigger_time| trigger_time == "19:00")
        .returning(|_| Ok(()));

    let orchestrator = make_orchestrator(repository, scheduler);

    orchestrator.self_heal().await;
}

// SPF-070 — turned off, the schedule goes; the configuration is neither read nor written
// (the repository mock has no expectation).
#[tokio::test]
async fn with_no_provider_the_schedule_goes_and_the_configuration_stays() {
    let mut scheduler = MockDailyFetchScheduler::new();
    scheduler
        .expect_is_registered()
        .times(1)
        .returning(|| Ok(true));
    scheduler.expect_remove().times(1).returning(|| Ok(()));
    let orchestrator = make_orchestrator(MockScheduledFetchRepository::new(), scheduler);

    orchestrator.follow_provider(false).await;
}

// SPF-015, SPF-070 — chosen again, the stored configuration comes back, unwritten.
#[tokio::test]
async fn with_a_provider_the_schedule_comes_back_as_configured() {
    let mut repository = MockScheduledFetchRepository::new();
    repository
        .expect_get_configuration()
        .times(1)
        .returning(|| {
            Ok(ScheduledFetchConfiguration::restore(
                true,
                "19:00".to_string(),
            ))
        });
    let mut scheduler = MockDailyFetchScheduler::new();
    scheduler
        .expect_register()
        .times(1)
        .withf(|trigger_time| trigger_time == "19:00")
        .returning(|_| Ok(()));
    let orchestrator = make_orchestrator(repository, scheduler);

    orchestrator.follow_provider(true).await;
}

// SPF-015 — a disabled configuration silently removes a leftover schedule.
#[tokio::test]
async fn self_heal_removes_leftover_schedule_when_disabled() {
    let mut repository = MockScheduledFetchRepository::new();
    repository
        .expect_get_configuration()
        .times(1)
        .returning(|| {
            Ok(ScheduledFetchConfiguration::restore(
                false,
                "22:15".to_string(),
            ))
        });
    let mut scheduler = MockDailyFetchScheduler::new();
    scheduler
        .expect_is_registered()
        .times(1)
        .returning(|| Ok(true));
    scheduler.expect_remove().times(1).returning(|| Ok(()));

    let orchestrator = make_orchestrator(repository, scheduler);

    orchestrator.self_heal().await;
}

// SPF-015 — disabled with nothing registered touches nothing.
#[tokio::test]
async fn self_heal_does_nothing_when_disabled_and_not_registered() {
    let mut repository = MockScheduledFetchRepository::new();
    repository
        .expect_get_configuration()
        .times(1)
        .returning(|| {
            Ok(ScheduledFetchConfiguration::restore(
                false,
                "22:15".to_string(),
            ))
        });
    let mut scheduler = MockDailyFetchScheduler::new();
    scheduler
        .expect_is_registered()
        .times(1)
        .returning(|| Ok(false));
    scheduler.expect_remove().times(0);

    let orchestrator = make_orchestrator(repository, scheduler);

    orchestrator.self_heal().await;
}

// -------------------------------------------------------------------------
// status — SPF-052
// -------------------------------------------------------------------------

// SPF-052 — status returns the configuration and last_run = None on a fresh install.
#[tokio::test]
async fn status_returns_configuration_with_none_last_run_on_fresh_install() {
    let mut repository = MockScheduledFetchRepository::new();
    repository
        .expect_get_configuration()
        .times(1)
        .returning(|| {
            Ok(ScheduledFetchConfiguration::restore(
                false,
                "22:15".to_string(),
            ))
        });
    repository.expect_last_run().times(1).returning(|| Ok(None));

    let orchestrator = make_orchestrator(repository, MockDailyFetchScheduler::new());

    let status = orchestrator.status().await.unwrap();
    assert!(!status.configuration.enabled);
    assert_eq!(status.configuration.trigger_time, "22:15");
    assert!(status.last_run.is_none());
}

// SPF-052 — status surfaces the most recent run when one exists.
#[tokio::test]
async fn status_returns_the_most_recent_run_when_one_exists() {
    let run = ScheduledFetchRun::new(
        "2026-06-09T22:15:00".to_string(),
        "2026-06-09".to_string(),
        ScheduledFetchOutcome::Succeeded,
        12,
        2,
    );
    let expected = run.clone();
    let mut repository = MockScheduledFetchRepository::new();
    repository
        .expect_get_configuration()
        .times(1)
        .returning(|| {
            Ok(ScheduledFetchConfiguration::restore(
                true,
                "22:15".to_string(),
            ))
        });
    repository
        .expect_last_run()
        .times(1)
        .returning(move || Ok(Some(run.clone())));

    let orchestrator = make_orchestrator(repository, MockDailyFetchScheduler::new());

    let status = orchestrator.status().await.unwrap();
    assert_eq!(status.last_run, Some(expected));
}
