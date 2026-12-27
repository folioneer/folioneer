use crate::context::currency::domain::{CurrencyRate, CurrencyRateRepository, CurrencyRateSource};
use crate::core::logger::BACKEND;
use crate::shared::domain::iso_date::{iso_text, stored_date};
use crate::shared::infrastructure::uow::begin_write;
use anyhow::{Context, Result};
use async_trait::async_trait;
use jiff::civil::Date;
use sqlx::{Sqlite, SqliteConnection, SqlitePool};
use std::str::FromStr;

/// SQLite-backed implementation of `CurrencyRateRepository`.
pub struct SqliteCurrencyRateRepository {
    pool: SqlitePool,
}

impl SqliteCurrencyRateRepository {
    /// Creates a new repository backed by the given connection pool.
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }
}

/// Writes `rate` on `executor`: insert or overwrite of its `(from, to, date)` key.
async fn write_rate<'e>(
    executor: impl sqlx::Executor<'e, Database = Sqlite>,
    rate: &CurrencyRate,
) -> Result<()> {
    let source = rate.source.to_string();
    let date = iso_text(rate.date);
    sqlx::query!(
        "INSERT INTO currency_rates (from_currency, to_currency, date, rate, source)
         VALUES (?, ?, ?, ?, ?)
         ON CONFLICT(from_currency, to_currency, date)
         DO UPDATE SET rate = excluded.rate, source = excluded.source",
        rate.from_currency,
        rate.to_currency,
        date,
        rate.rate,
        source,
    )
    .execute(executor)
    .await
    .context("Failed to upsert currency rate")?;
    Ok(())
}

/// Deletes the pair's row of that day on `connection`.
async fn delete_row(
    connection: &mut SqliteConnection,
    from_currency: &str,
    to_currency: &str,
    date: Date,
) -> Result<()> {
    let Some(key) = stored_key(&mut *connection, from_currency, to_currency, date).await? else {
        return Ok(());
    };
    sqlx::query!(
        "DELETE FROM currency_rates
         WHERE from_currency = ? AND to_currency = ? AND date = ?",
        from_currency,
        to_currency,
        key,
    )
    .execute(connection)
    .await
    .context("Failed to delete currency rate")?;
    Ok(())
}

/// The text the pair's row of that day is stored under, when it has one. Until 0.28 a date
/// typed `2026-4-6` was stored as typed and is its row's key: the row is found by the day it
/// names, after the one written `YYYY-MM-DD`.
async fn stored_key<'e>(
    executor: impl sqlx::Executor<'e, Database = Sqlite>,
    from_currency: &str,
    to_currency: &str,
    date: Date,
) -> Result<Option<String>> {
    let written = iso_text(date);
    let keys = sqlx::query_scalar!(
        "SELECT date FROM currency_rates
         WHERE from_currency = ? AND to_currency = ? AND (date = ? OR length(date) < 10)
         ORDER BY length(date) DESC",
        from_currency,
        to_currency,
        written,
    )
    .fetch_all(executor)
    .await
    .context("Failed to look for the rate of a day")?;
    Ok(keys.into_iter().find(|key| stored_date(key) == Some(date)))
}

#[derive(sqlx::FromRow)]
struct RateRow {
    from_currency: String,
    to_currency: String,
    date: String,
    rate: i64,
    source: String,
}

impl TryFrom<RateRow> for CurrencyRate {
    type Error = anyhow::Error;

    fn try_from(row: RateRow) -> Result<Self> {
        let date = stored_date(&row.date)
            .with_context(|| format!("unreadable date in DB: '{}'", row.date))?;
        let source = CurrencyRateSource::from_str(&row.source).unwrap_or_else(|_| {
            tracing::warn!(
                target: BACKEND,
                value = %row.source,
                "unknown currency_rates.source value, falling back to Manual"
            );
            CurrencyRateSource::Manual
        });
        Ok(CurrencyRate::from_storage(
            row.from_currency,
            row.to_currency,
            date,
            row.rate,
            source,
        ))
    }
}

#[async_trait]
impl CurrencyRateRepository for SqliteCurrencyRateRepository {
    async fn upsert_rate(&self, rate: CurrencyRate) -> Result<CurrencyRate> {
        write_rate(&self.pool, &rate).await?;
        Ok(rate)
    }

    async fn delete_rate(&self, from_currency: &str, to_currency: &str, date: Date) -> Result<()> {
        let mut tx = begin_write(&self.pool)
            .await
            .context("Failed to begin transaction")?;
        delete_row(&mut tx, from_currency, to_currency, date).await?;
        tx.commit().await.context("Failed to commit rate deletion")
    }

    async fn replace_rate(&self, original_date: Date, rate: CurrencyRate) -> Result<()> {
        let mut tx = begin_write(&self.pool)
            .await
            .context("Failed to begin transaction")?;
        delete_row(
            &mut tx,
            &rate.from_currency,
            &rate.to_currency,
            original_date,
        )
        .await?;
        write_rate(&mut *tx, &rate).await?;
        tx.commit()
            .await
            .context("Failed to commit rate replacement")
    }

    async fn list_rates_for_pair(
        &self,
        from_currency: &str,
        to_currency: &str,
    ) -> Result<Vec<CurrencyRate>> {
        let rows = sqlx::query_as!(
            RateRow,
            "SELECT from_currency, to_currency, date, rate, source FROM currency_rates
             WHERE from_currency = ? AND to_currency = ?
             ORDER BY length(date) DESC, date DESC",
            from_currency,
            to_currency,
        )
        .fetch_all(&self.pool)
        .await
        .context("Failed to list currency rates for pair")?;

        let rates: Result<Vec<CurrencyRate>> =
            rows.into_iter().map(CurrencyRate::try_from).collect();
        let mut rates = rates?;
        // FXR-050 — the latest day first, by the day each row names: a date stored as typed
        // (`2026-4-6`) does not sort as text. Of a day's two rows, the one written in full first.
        rates.sort_by_key(|rate| std::cmp::Reverse(rate.date));
        Ok(rates)
    }

    async fn get_by_key(
        &self,
        from_currency: &str,
        to_currency: &str,
        date: Date,
    ) -> Result<Option<CurrencyRate>> {
        let Some(key) = stored_key(&self.pool, from_currency, to_currency, date).await? else {
            return Ok(None);
        };
        let row = sqlx::query_as!(
            RateRow,
            "SELECT from_currency, to_currency, date, rate, source FROM currency_rates
             WHERE from_currency = ? AND to_currency = ? AND date = ?",
            from_currency,
            to_currency,
            key,
        )
        .fetch_optional(&self.pool)
        .await
        .context("Failed to fetch currency rate by key")?;

        row.map(CurrencyRate::try_from).transpose()
    }

    async fn latest_rate_on_or_before(
        &self,
        from_currency: &str,
        to_currency: &str,
        as_of: Date,
    ) -> Result<Option<CurrencyRate>> {
        let as_of = iso_text(as_of);
        let row = sqlx::query_as!(
            RateRow,
            "SELECT from_currency, to_currency, date, rate, source FROM currency_rates
             WHERE from_currency = ? AND to_currency = ? AND date <= ?
             ORDER BY date DESC
             LIMIT 1",
            from_currency,
            to_currency,
            as_of,
        )
        .fetch_optional(&self.pool)
        .await
        .context("Failed to fetch latest currency rate on or before date")?;

        row.map(CurrencyRate::try_from).transpose()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::domain::iso_date::day;
    use sqlx::sqlite::SqlitePoolOptions;

    async fn setup_pool() -> SqlitePool {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .expect("test pool");
        sqlx::migrate!("./migrations")
            .run(&pool)
            .await
            .expect("migrations");
        // Seed the parent pair so the currency_rates FK is satisfied.
        sqlx::query!(
            "INSERT INTO currency_pairs (from_currency, to_currency) VALUES ('USD', 'EUR')"
        )
        .execute(&pool)
        .await
        .expect("seed pair");
        pool
    }

    fn rate(date: &str, micros: i64, source: CurrencyRateSource) -> CurrencyRate {
        CurrencyRate::from_storage("USD".into(), "EUR".into(), day(date), micros, source)
    }

    // FXR-025 — upsert_rate inserts a new row, read back via get_by_key
    #[tokio::test]
    async fn upsert_rate_inserts_and_reads_back() {
        let repo = SqliteCurrencyRateRepository::new(setup_pool().await);
        repo.upsert_rate(rate("2026-01-01", 920_000, CurrencyRateSource::Manual))
            .await
            .unwrap();

        let got = repo
            .get_by_key("USD", "EUR", day("2026-01-01"))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(got.rate, 920_000);
        assert_eq!(got.source, CurrencyRateSource::Manual);
    }

    // FXR-025, ADR-012 — the last rate written for a pair and a day is the one kept, whether
    // a typed one follows a fetched one or the reverse.
    #[tokio::test]
    async fn adr_012_the_latest_rate_wins_whatever_the_source() {
        use CurrencyRateSource::{Frankfurter, Manual};
        for (first, second) in [(Frankfurter, Manual), (Manual, Frankfurter)] {
            let repo = SqliteCurrencyRateRepository::new(setup_pool().await);
            repo.upsert_rate(rate("2026-01-01", 920_000, first.clone()))
                .await
                .unwrap();
            repo.upsert_rate(rate("2026-01-01", 950_000, second.clone()))
                .await
                .unwrap();

            let all = repo.list_rates_for_pair("USD", "EUR").await.unwrap();
            assert_eq!(all.len(), 1, "overwrite, not append");
            assert_eq!(all[0].rate, 950_000, "{second:?} after {first:?}");
            assert_eq!(all[0].source, second);
        }
    }

    // FXR-053 — delete_rate removes the row
    #[tokio::test]
    async fn delete_rate_removes_row() {
        let repo = SqliteCurrencyRateRepository::new(setup_pool().await);
        repo.upsert_rate(rate("2026-01-01", 920_000, CurrencyRateSource::Manual))
            .await
            .unwrap();
        repo.delete_rate("USD", "EUR", day("2026-01-01"))
            .await
            .unwrap();

        assert!(repo
            .get_by_key("USD", "EUR", day("2026-01-01"))
            .await
            .unwrap()
            .is_none());
    }

    // delete_rate is a no-op (no error) when the row is absent
    #[tokio::test]
    async fn delete_rate_noop_when_absent() {
        let repo = SqliteCurrencyRateRepository::new(setup_pool().await);
        assert!(repo
            .delete_rate("USD", "EUR", day("2026-01-01"))
            .await
            .is_ok());
    }

    // FXR-050 — list_rates_for_pair returns rows ordered by date descending
    #[tokio::test]
    async fn list_rates_for_pair_orders_date_desc() {
        let repo = SqliteCurrencyRateRepository::new(setup_pool().await);
        repo.upsert_rate(rate("2026-01-01", 910_000, CurrencyRateSource::Manual))
            .await
            .unwrap();
        repo.upsert_rate(rate("2026-01-03", 930_000, CurrencyRateSource::Manual))
            .await
            .unwrap();
        repo.upsert_rate(rate("2026-01-02", 920_000, CurrencyRateSource::Manual))
            .await
            .unwrap();

        let rows = repo.list_rates_for_pair("USD", "EUR").await.unwrap();
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].date, day("2026-01-03"));
        assert_eq!(rows[1].date, day("2026-01-02"));
        assert_eq!(rows[2].date, day("2026-01-01"));
    }

    // FXR-050 — list_rates_for_pair returns an empty list for an unknown pair
    #[tokio::test]
    async fn list_rates_for_pair_empty_for_unknown() {
        let repo = SqliteCurrencyRateRepository::new(setup_pool().await);
        let rows = repo.list_rates_for_pair("JPY", "EUR").await.unwrap();
        assert!(rows.is_empty());
    }

    // get_by_key returns None when the row does not exist
    #[tokio::test]
    async fn get_by_key_none_when_absent() {
        let repo = SqliteCurrencyRateRepository::new(setup_pool().await);
        assert!(repo
            .get_by_key("USD", "EUR", day("2026-01-01"))
            .await
            .unwrap()
            .is_none());
    }

    // -------------------------------------------------------------------------
    // latest_rate_on_or_before — FXR-035
    // -------------------------------------------------------------------------

    // FXR-035 — returns the most-recent rate whose date is ≤ as_of when multiple
    // rates exist across different dates
    #[tokio::test]
    async fn latest_rate_on_or_before_returns_most_recent_le_as_of() {
        let repo = SqliteCurrencyRateRepository::new(setup_pool().await);
        // Seed three rates: 2026-01-01, 2026-01-10, 2026-01-20
        repo.upsert_rate(rate("2026-01-01", 900_000, CurrencyRateSource::Manual))
            .await
            .unwrap();
        repo.upsert_rate(rate("2026-01-10", 920_000, CurrencyRateSource::Manual))
            .await
            .unwrap();
        repo.upsert_rate(rate("2026-01-20", 950_000, CurrencyRateSource::Manual))
            .await
            .unwrap();

        // as_of = 2026-01-15: the 2026-01-10 row is the latest ≤ 2026-01-15
        let got = repo
            .latest_rate_on_or_before("USD", "EUR", day("2026-01-15"))
            .await
            .unwrap()
            .expect("should find a rate");
        assert_eq!(got.date, day("2026-01-10"));
        assert_eq!(got.rate, 920_000);
    }

    // FXR-035 — returns None when all seeded rates are strictly AFTER as_of
    #[tokio::test]
    async fn latest_rate_on_or_before_returns_none_when_all_rates_are_future() {
        let repo = SqliteCurrencyRateRepository::new(setup_pool().await);
        // All rates dated after the query date
        repo.upsert_rate(rate("2026-06-01", 920_000, CurrencyRateSource::Manual))
            .await
            .unwrap();
        repo.upsert_rate(rate("2026-07-01", 930_000, CurrencyRateSource::Manual))
            .await
            .unwrap();

        let got = repo
            .latest_rate_on_or_before("USD", "EUR", day("2026-01-01"))
            .await
            .unwrap();
        assert!(
            got.is_none(),
            "expected None when all rates are after as_of"
        );
    }

    // FXR-035 — returns None when the pair has no rates at all
    #[tokio::test]
    async fn latest_rate_on_or_before_returns_none_when_pair_has_no_rates() {
        let repo = SqliteCurrencyRateRepository::new(setup_pool().await);
        // No rates inserted at all

        let got = repo
            .latest_rate_on_or_before("USD", "EUR", day("2026-06-01"))
            .await
            .unwrap();
        assert!(
            got.is_none(),
            "expected None when the pair has no rates at all"
        );
    }

    // FXR-035 — exact-date match: a rate dated exactly as_of is returned
    #[tokio::test]
    async fn latest_rate_on_or_before_returns_exact_date_match() {
        let repo = SqliteCurrencyRateRepository::new(setup_pool().await);
        repo.upsert_rate(rate("2026-05-15", 940_000, CurrencyRateSource::Manual))
            .await
            .unwrap();

        let got = repo
            .latest_rate_on_or_before("USD", "EUR", day("2026-05-15"))
            .await
            .unwrap()
            .expect("exact-date match should be returned");
        assert_eq!(got.date, day("2026-05-15"));
        assert_eq!(got.rate, 940_000);
    }

    /// A rate row as an older version stored it: its date kept as typed.
    async fn seed_rate_stored_as_typed(pool: &SqlitePool, date: &str, rate: i64) {
        sqlx::query(
            "INSERT INTO currency_rates (from_currency, to_currency, date, rate, source)
             VALUES ('USD', 'EUR', ?, ?, 'Agent')",
        )
        .bind(date)
        .bind(rate)
        .execute(pool)
        .await
        .expect("seed rate");
    }

    async fn rate_on(repo: &SqliteCurrencyRateRepository, date: &str) -> Option<i64> {
        let found = repo.get_by_key("USD", "EUR", day(date)).await;
        found.expect("a read").map(|rate| rate.rate)
    }

    // ADR-028, FXR-052, FXR-053 — a rate an older version stored under `2026-4-6` is read as
    // the day it names, and that day finds it, replaces it and deletes it.
    #[tokio::test]
    async fn adr_028_a_rate_stored_as_typed_is_found_replaced_and_deleted_by_its_day() {
        let pool = setup_pool().await;
        seed_rate_stored_as_typed(&pool, "2026-4-6", 900_000).await;
        seed_rate_stored_as_typed(&pool, "2026-4-7", 910_000).await;
        let repo = SqliteCurrencyRateRepository::new(pool);
        assert_eq!(rate_on(&repo, "2026-04-06").await, Some(900_000));

        let edited = rate("2026-04-06", 950_000, CurrencyRateSource::Manual);
        repo.replace_rate(day("2026-04-06"), edited)
            .await
            .expect("a replacement");
        repo.delete_rate("USD", "EUR", day("2026-04-07"))
            .await
            .expect("a deletion");

        let kept = repo.list_rates_for_pair("USD", "EUR").await.expect("rates");
        let kept: Vec<_> = kept.iter().map(|rate| (rate.date, rate.rate)).collect();
        assert_eq!(kept, vec![(day("2026-04-06"), 950_000)]);
    }

    // ADR-028 — where a day has both rows, the one written `YYYY-MM-DD` is the day's first.
    #[tokio::test]
    async fn adr_028_the_row_written_in_full_is_found_before_the_one_stored_as_typed() {
        let pool = setup_pool().await;
        seed_rate_stored_as_typed(&pool, "2026-4-6", 900_000).await;
        seed_rate_stored_as_typed(&pool, "2026-04-06", 950_000).await;
        let repo = SqliteCurrencyRateRepository::new(pool);

        let listed = repo.list_rates_for_pair("USD", "EUR").await.expect("rates");
        let listed: Vec<_> = listed.iter().map(|rate| rate.rate).collect();
        assert_eq!(listed, vec![950_000, 900_000]);
        assert_eq!(rate_on(&repo, "2026-04-06").await, Some(950_000));
        repo.delete_rate("USD", "EUR", day("2026-04-06"))
            .await
            .expect("a deletion");
        assert_eq!(rate_on(&repo, "2026-04-06").await, Some(900_000));
    }

    // FXR-050, FXR-035 — a rate stored as typed takes its place by the day it names among the
    // others, and the rate of a later day is found past it.
    #[tokio::test]
    async fn fxr_050_a_rate_stored_as_typed_is_listed_at_its_day() {
        use crate::context::currency::domain::currency_rate::latest_on_or_before;
        let pool = setup_pool().await;
        seed_rate_stored_as_typed(&pool, "2026-4-6", 900_000).await;
        seed_rate_stored_as_typed(&pool, "2026-05-01", 910_000).await;
        seed_rate_stored_as_typed(&pool, "2026-01-15", 890_000).await;
        let repo = SqliteCurrencyRateRepository::new(pool);

        let rates = repo.list_rates_for_pair("USD", "EUR").await.expect("rates");
        let days: Vec<_> = rates.iter().map(|rate| rate.date).collect();
        assert_eq!(
            days,
            vec![day("2026-05-01"), day("2026-04-06"), day("2026-01-15")]
        );
        assert_eq!(
            latest_on_or_before(&rates, day("2026-05-15")),
            Some(910_000)
        );
        assert_eq!(
            latest_on_or_before(&rates, day("2026-04-30")),
            Some(900_000)
        );
    }

    // ADR-028 — a stored date that names no day fails the read: it is never passed on as text.
    #[tokio::test]
    async fn adr_028_a_stored_date_that_names_no_day_fails_the_read() {
        let pool = setup_pool().await;
        seed_rate_stored_as_typed(&pool, "sometime", 900_000).await;
        let repo = SqliteCurrencyRateRepository::new(pool);

        let error = repo.list_rates_for_pair("USD", "EUR").await.unwrap_err();
        assert!(error.to_string().contains("unreadable date"), "{error}");
    }
}
