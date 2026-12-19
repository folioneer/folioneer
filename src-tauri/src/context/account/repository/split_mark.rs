//! MKT-235 to MKT-238 — the split marks, kept in `split_marks`; the date in its written form,
//! `YYYY-MM-DD`, only here (ADR-028).

use anyhow::{Context, Result};
use async_trait::async_trait;
use jiff::civil::Date;
use sqlx::{Pool, Sqlite};

use crate::context::account::domain::{SplitMark, SplitMarkRepository};
use crate::shared::infrastructure::uow::UnitOfWork;

/// SQLite-backed implementation of `SplitMarkRepository`.
pub struct SqliteSplitMarkRepository {
    pool: Pool<Sqlite>,
}

impl SqliteSplitMarkRepository {
    /// Creates a new repository backed by the given connection pool.
    pub fn new(pool: Pool<Sqlite>) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl SplitMarkRepository for SqliteSplitMarkRepository {
    async fn get_for_account(&self, account_id: &str) -> Result<Vec<SplitMark>> {
        let rows = sqlx::query!(
            r#"SELECT account_id, asset_id, date FROM split_marks WHERE account_id = ?"#,
            account_id
        )
        .fetch_all(&self.pool)
        .await
        .context("get_for_account split marks")?;
        rows.into_iter()
            .map(|row| {
                let date: Date = row
                    .date
                    .parse()
                    .with_context(|| format!("unreadable split mark date in DB: '{}'", row.date))?;
                Ok(SplitMark::new(row.account_id, row.asset_id, date))
            })
            .collect()
    }

    async fn keep(&self, mark: &SplitMark) -> Result<()> {
        let (account_id, asset_id) = (mark.account_id(), mark.asset_id());
        let date = mark.date().to_string();
        sqlx::query!(
            r#"INSERT INTO split_marks (account_id, asset_id, date) VALUES (?, ?, ?)
               ON CONFLICT(account_id, asset_id, date) DO NOTHING"#,
            account_id,
            asset_id,
            date
        )
        .execute(&self.pool)
        .await
        .context("keep a split mark")?;
        Ok(())
    }

    async fn remove(&self, mark: &SplitMark) -> Result<bool> {
        let (account_id, asset_id) = (mark.account_id(), mark.asset_id());
        let date = mark.date().to_string();
        let removed = sqlx::query!(
            "DELETE FROM split_marks WHERE account_id = ? AND asset_id = ? AND date = ?",
            account_id,
            asset_id,
            date
        )
        .execute(&self.pool)
        .await
        .context("remove a split mark")?;
        Ok(removed.rows_affected() > 0)
    }

    async fn delete_all_of_account_in(
        &self,
        unit: &mut UnitOfWork,
        account_id: &str,
    ) -> Result<()> {
        sqlx::query!("DELETE FROM split_marks WHERE account_id = ?", account_id)
            .execute(unit.connection())
            .await
            .context("delete the account's split marks")?;
        Ok(())
    }
}

#[cfg(test)]
#[path = "split_mark_tests.rs"]
mod tests;
