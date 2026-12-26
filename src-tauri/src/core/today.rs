//! The date a read takes as today: this computer's, or the demo's while a read of the demo
//! runs (DEM-017).

use std::future::Future;

use chrono::NaiveDate;

tokio::task_local! {
    static READ_AT: NaiveDate;
}

/// Today for the current work: the date it is scoped to by [`reading_at`], else this
/// computer's.
pub fn today() -> NaiveDate {
    READ_AT
        .try_with(|date| *date)
        .unwrap_or_else(|_| chrono::Local::now().date_naive())
}

/// Today as `today` gives it, in the type a transaction's date has.
pub fn civil_today() -> jiff::civil::Date {
    crate::shared::domain::iso_date::from_chrono(today())
}

/// DEM-017 — runs `work` with `date` as its today, so a read of the demo stops at the demo's
/// date. Nothing outside `work` sees it.
pub async fn reading_at<F: Future>(date: NaiveDate, work: F) -> F::Output {
    READ_AT.scope(date, work).await
}

#[cfg(test)]
mod tests {
    use super::*;

    // DEM-017 — the date holds inside the work, and today is this computer's outside it.
    #[tokio::test]
    async fn dem_017_today_is_the_scoped_date_inside_the_work_only() {
        let demo = NaiveDate::from_ymd_opt(2026, 6, 30).unwrap();
        assert_eq!(reading_at(demo, async { today() }).await, demo);
        assert_eq!(today(), chrono::Local::now().date_naive());
    }
}
