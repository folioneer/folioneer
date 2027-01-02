use anyhow::{Context, Result};
use async_trait::async_trait;
use sqlx::{Pool, Sqlite};
use std::str::FromStr;

use super::StoredDate;
use crate::context::fee_schedule::domain::{FeeFrequency, FeeSchedule, FeeScheduleRepository};
use crate::shared::domain::iso_date::iso_text;
use crate::shared::infrastructure::uow::UnitOfWork;

#[derive(sqlx::FromRow)]
struct FeeScheduleRow {
    id: String,
    account_id: String,
    asset_id: String,
    annual_rate_micros: i64,
    frequency: String,
    start_date: StoredDate,
    end_date: Option<StoredDate>,
    active: i64,
    last_applied_period: Option<StoredDate>,
}

impl TryFrom<FeeScheduleRow> for FeeSchedule {
    type Error = anyhow::Error;

    fn try_from(row: FeeScheduleRow) -> Result<Self> {
        let frequency = FeeFrequency::from_str(&row.frequency)
            .map_err(|_| anyhow::anyhow!("unknown fee frequency in DB: '{}'", row.frequency))?;
        Ok(FeeSchedule::restore(
            row.id,
            row.account_id,
            row.asset_id,
            row.annual_rate_micros,
            frequency,
            row.start_date.day()?,
            row.end_date.as_ref().map(StoredDate::day).transpose()?,
            row.active != 0,
            row.last_applied_period
                .as_ref()
                .map(StoredDate::day)
                .transpose()?,
        ))
    }
}

/// SQLite-backed implementation of `FeeScheduleRepository`. `last_applied_period` is read
/// from the schedule's `fee_catch_up_positions` row; the schedule's own columns
/// never carry it.
pub struct SqliteFeeScheduleRepository {
    pool: Pool<Sqlite>,
}

impl SqliteFeeScheduleRepository {
    /// Creates a new repository backed by the given connection pool.
    pub fn new(pool: Pool<Sqlite>) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl FeeScheduleRepository for SqliteFeeScheduleRepository {
    async fn get_by_account_asset(
        &self,
        account_id: &str,
        asset_id: &str,
    ) -> Result<Option<FeeSchedule>> {
        let row = sqlx::query_as!(
            FeeScheduleRow,
            r#"SELECT s.id, s.account_id, s.asset_id, s.annual_rate_micros, s.frequency,
                      s.start_date AS "start_date: StoredDate", s.end_date AS "end_date: StoredDate", s.active,
                      p.last_applied_period AS "last_applied_period?: StoredDate"
               FROM fee_schedules s
               LEFT JOIN fee_catch_up_positions p ON p.account_id = s.account_id AND p.asset_id = s.asset_id
               WHERE s.account_id = ? AND s.asset_id = ?"#,
            account_id,
            asset_id
        )
        .fetch_optional(&self.pool)
        .await
        .context("get_by_account_asset fee schedule")?;
        row.map(FeeSchedule::try_from).transpose()
    }

    async fn get_all_active(&self) -> Result<Vec<FeeSchedule>> {
        let rows = sqlx::query_as!(
            FeeScheduleRow,
            r#"SELECT s.id, s.account_id, s.asset_id, s.annual_rate_micros, s.frequency,
                      s.start_date AS "start_date: StoredDate", s.end_date AS "end_date: StoredDate", s.active,
                      p.last_applied_period AS "last_applied_period?: StoredDate"
               FROM fee_schedules s
               LEFT JOIN fee_catch_up_positions p ON p.account_id = s.account_id AND p.asset_id = s.asset_id
               WHERE s.active = 1"#
        )
        .fetch_all(&self.pool)
        .await
        .context("get_all_active fee schedules")?;
        rows.into_iter().map(FeeSchedule::try_from).collect()
    }

    async fn get_active_by_account(&self, account_id: &str) -> Result<Vec<FeeSchedule>> {
        let rows = sqlx::query_as!(
            FeeScheduleRow,
            r#"SELECT s.id, s.account_id, s.asset_id, s.annual_rate_micros, s.frequency,
                      s.start_date AS "start_date: StoredDate", s.end_date AS "end_date: StoredDate", s.active,
                      p.last_applied_period AS "last_applied_period?: StoredDate"
               FROM fee_schedules s
               LEFT JOIN fee_catch_up_positions p ON p.account_id = s.account_id AND p.asset_id = s.asset_id
               WHERE s.active = 1 AND s.account_id = ?"#,
            account_id
        )
        .fetch_all(&self.pool)
        .await
        .context("get_active_by_account fee schedules")?;
        rows.into_iter().map(FeeSchedule::try_from).collect()
    }

    async fn count_by_account(&self, account_id: &str) -> Result<u32> {
        let count = sqlx::query_scalar!(
            r#"SELECT COUNT(*) AS "count!: i64" FROM fee_schedules WHERE account_id = ?"#,
            account_id
        )
        .fetch_one(&self.pool)
        .await
        .context("count_by_account fee schedules")?;
        u32::try_from(count).context("count_by_account fee schedules")
    }

    async fn insert(&self, schedule: &FeeSchedule) -> Result<()> {
        let frequency = schedule.frequency.to_string();
        let active = schedule.active as i64;
        let (start_date, end_date) = (
            iso_text(schedule.start_date),
            schedule.end_date.map(iso_text),
        );
        sqlx::query!(
            r#"INSERT INTO fee_schedules (id, account_id, asset_id, annual_rate_micros, frequency, start_date, end_date, active)
               VALUES (?, ?, ?, ?, ?, ?, ?, ?)"#,
            schedule.id,
            schedule.account_id,
            schedule.asset_id,
            schedule.annual_rate_percent_micros,
            frequency,
            start_date,
            end_date,
            active
        )
        .execute(&self.pool)
        .await
        .context("insert fee schedule")?;
        Ok(())
    }

    async fn update(&self, schedule: &FeeSchedule) -> Result<()> {
        let frequency = schedule.frequency.to_string();
        let active = schedule.active as i64;
        let (start_date, end_date) = (
            iso_text(schedule.start_date),
            schedule.end_date.map(iso_text),
        );
        sqlx::query!(
            r#"UPDATE fee_schedules
               SET annual_rate_micros = ?, frequency = ?, start_date = ?, end_date = ?, active = ?
               WHERE id = ?"#,
            schedule.annual_rate_percent_micros,
            frequency,
            start_date,
            end_date,
            active,
            schedule.id
        )
        .execute(&self.pool)
        .await
        .context("update fee schedule")?;
        Ok(())
    }

    async fn delete_by_account_asset(&self, account_id: &str, asset_id: &str) -> Result<()> {
        sqlx::query!(
            "DELETE FROM fee_schedules WHERE account_id = ? AND asset_id = ?",
            account_id,
            asset_id
        )
        .execute(&self.pool)
        .await
        .context("delete fee schedule")?;
        Ok(())
    }

    async fn delete_all_of_account_in(
        &self,
        unit: &mut UnitOfWork,
        account_id: &str,
    ) -> Result<()> {
        sqlx::query!("DELETE FROM fee_schedules WHERE account_id = ?", account_id)
            .execute(unit.connection())
            .await
            .context("delete the account's fee schedules")?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::domain::iso_date::day;
    use sqlx::sqlite::SqlitePoolOptions;

    async fn make_pool() -> Pool<Sqlite> {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .expect("test pool");
        sqlx::migrate!("./migrations")
            .run(&pool)
            .await
            .expect("migrations");
        pool
    }

    async fn seed_account_and_asset(pool: &Pool<Sqlite>) {
        sqlx::query!(
            "INSERT INTO accounts (id, name, bank_name, currency, management_fees_enabled)
             VALUES ('acc-1', 'Test Account', '', 'EUR', 1),
                    ('acc-2', 'Other Account', '', 'EUR', 1)"
        )
        .execute(pool)
        .await
        .expect("seed account");
        sqlx::query!(
            "INSERT INTO assets (id, name, reference, asset_class, currency, risk_level, is_archived)
             VALUES ('asset-1', 'Test Asset', 'REF', 'Stocks', 'EUR', 3, 0)"
        )
        .execute(pool)
        .await
        .expect("seed asset");
    }

    fn schedule(account_id: &str) -> FeeSchedule {
        FeeSchedule::new(
            account_id.to_string(),
            "asset-1".to_string(),
            1_000_000,
            FeeFrequency::Monthly,
            day("2026-01-01"),
            None,
        )
        .unwrap()
    }

    // ACC-006A — every fee schedule of the account, and no other's, is removed inside
    // the unit.
    #[tokio::test]
    async fn delete_all_of_account_in_removes_each_schedule() {
        let pool = make_pool().await;
        seed_account_and_asset(&pool).await;
        let repo = SqliteFeeScheduleRepository::new(pool.clone());
        for account in ["acc-1", "acc-2"] {
            repo.insert(&schedule(account)).await.unwrap();
        }
        use crate::shared::infrastructure::uow::{SqliteTransactionManager, TransactionManager};
        let mut unit = SqliteTransactionManager::new(pool.clone())
            .begin()
            .await
            .unwrap();

        repo.delete_all_of_account_in(&mut unit, "acc-1")
            .await
            .unwrap();
        unit.commit().await.unwrap();

        let left = sqlx::query_scalar!("SELECT account_id FROM fee_schedules")
            .fetch_all(&pool)
            .await
            .unwrap();
        assert_eq!(left, ["acc-2"]);
    }

    // ACC-020 — every schedule of the account, active or not, and no other account's.
    #[tokio::test]
    async fn acc_020_counts_the_schedules_of_one_account() {
        let pool = make_pool().await;
        seed_account_and_asset(&pool).await;
        let repo = SqliteFeeScheduleRepository::new(pool.clone());
        let none = repo.count_by_account("acc-1").await.unwrap();
        assert_eq!(none, 0);
        for account_id in ["acc-1", "acc-2"] {
            repo.insert(&schedule(account_id)).await.unwrap();
        }
        let counted = repo.count_by_account("acc-1").await.unwrap();
        assert_eq!(counted, 1);
        sqlx::query("UPDATE fee_schedules SET active = 0")
            .execute(&pool)
            .await
            .unwrap();
        let counted = repo.count_by_account("acc-1").await.unwrap();
        assert_eq!(counted, 1);
    }
}
