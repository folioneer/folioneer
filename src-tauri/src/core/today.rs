//! The date a read takes as today: this computer's, or the demo's while a read of the demo
//! runs (DEM-017).

use std::future::Future;

use jiff::civil::Date;

tokio::task_local! {
    static READ_AT: Date;
}

/// Today for the current work: the date it is scoped to by [`reading_at`], else this
/// computer's.
pub fn today() -> Date {
    READ_AT
        .try_with(|date| *date)
        .unwrap_or_else(|_| this_computers_day())
}

/// The day this computer's clock gives, where it stands.
pub(crate) fn this_computers_day() -> Date {
    this_computers_moment().date()
}

/// The moment this computer's clock gives, where it stands.
pub(crate) fn this_computers_moment() -> jiff::civil::DateTime {
    jiff::ZonedDateTime::now().datetime()
}

/// DEM-017 — runs `work` with `date` as its today, so a read of the demo stops at the demo's
/// date. Nothing outside `work` sees it.
pub async fn reading_at<F: Future>(date: Date, work: F) -> F::Output {
    READ_AT.scope(date, work).await
}

#[cfg(test)]
mod tests {
    use super::*;

    // DEM-017 — the date holds inside the work, and today is this computer's outside it.
    #[tokio::test]
    async fn dem_017_today_is_the_scoped_date_inside_the_work_only() {
        let demo = jiff::civil::date(2026, 6, 30);
        assert_eq!(reading_at(demo, async { today() }).await, demo);
        assert_eq!(today(), this_computers_day());
    }
}
