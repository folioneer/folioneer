//! Unit of work (ADR-006, B26): one database transaction several bounded contexts write
//! through, committed once by the use case that opened it. The use case holds it as an
//! opaque handle and passes it to the services; only repositories reach its connection.

use anyhow::{Context, Result};
use async_trait::async_trait;
use sqlx::{Pool, Sqlite, SqliteConnection, Transaction};

/// One open transaction across bounded contexts. Committed by `commit`; dropped without
/// it, everything written through it is rolled back.
pub struct UnitOfWork {
    transaction: Transaction<'static, Sqlite>,
}

impl UnitOfWork {
    /// The connection a repository writes on — for repositories only, never a use case.
    pub fn connection(&mut self) -> &mut SqliteConnection {
        &mut self.transaction
    }

    /// Makes every write of the unit permanent, together.
    pub async fn commit(self) -> Result<()> {
        self.transaction
            .commit()
            .await
            .context("Failed to commit the unit of work")
    }
}

/// Opens a write transaction on `pool` holding the write lock from its start (SYN-064):
/// `BEGIN IMMEDIATE`, so a transaction that reads before it writes waits for a write in
/// progress — a sync's apply among them — instead of failing on one committed after its
/// read. Every write transaction opens through it; `clippy.toml` refuses `Pool::begin`.
pub async fn begin_write(pool: &Pool<Sqlite>) -> sqlx::Result<Transaction<'static, Sqlite>> {
    pool.begin_with("BEGIN IMMEDIATE").await
}

/// Opens units of work; injected into the use cases that write across bounded contexts.
#[async_trait]
pub trait TransactionManager: Send + Sync {
    /// A new unit of work, nothing written yet.
    async fn begin(&self) -> Result<UnitOfWork>;
}

/// `TransactionManager` over the application's SQLite pool.
pub struct SqliteTransactionManager {
    pool: Pool<Sqlite>,
}

impl SqliteTransactionManager {
    /// A transaction manager over `pool`.
    pub fn new(pool: Pool<Sqlite>) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl TransactionManager for SqliteTransactionManager {
    async fn begin(&self) -> Result<UnitOfWork> {
        let transaction = begin_write(&self.pool)
            .await
            .context("Failed to begin a unit of work")?;
        Ok(UnitOfWork { transaction })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::sqlite::SqlitePoolOptions;

    async fn pool_with_table() -> Pool<Sqlite> {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .expect("pool");
        sqlx::query("CREATE TABLE t (v INTEGER)")
            .execute(&pool)
            .await
            .expect("table");
        pool
    }

    async fn rows(pool: &Pool<Sqlite>) -> i64 {
        sqlx::query_scalar("SELECT COUNT(*) FROM t")
            .fetch_one(pool)
            .await
            .expect("count")
    }

    // SYN-064, #926 — two write transactions that each read before they write, one of them a
    // sync's apply: the second waits for the first instead of failing, and both land.
    #[tokio::test]
    async fn syn_064_two_write_transactions_reading_first_both_land() {
        let folder = tempfile::tempdir().expect("data folder");
        let database = crate::core::Database::new(folder.path().to_path_buf())
            .await
            .expect("database");
        let pool = database.pool.clone();
        sqlx::query("CREATE TABLE t (v INTEGER)")
            .execute(&pool)
            .await
            .expect("table");

        let mut apply = begin_write(&pool).await.expect("the apply begins");
        let _: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM t")
            .fetch_one(&mut *apply)
            .await
            .expect("the apply reads first");
        let local_write = tokio::spawn({
            let pool = pool.clone();
            async move {
                let mut local = begin_write(&pool).await?;
                let _: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM t")
                    .fetch_one(&mut *local)
                    .await?;
                sqlx::query("INSERT INTO t VALUES (2)")
                    .execute(&mut *local)
                    .await?;
                local.commit().await
            }
        });
        // A bounded ordering assumption: 300 ms lets the local write reach the database.
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        assert!(
            !local_write.is_finished(),
            "the local write waits for the apply"
        );
        sqlx::query("INSERT INTO t VALUES (1)")
            .execute(&mut *apply)
            .await
            .expect("the apply's first write");
        apply.commit().await.expect("the apply commits");
        local_write
            .await
            .expect("joined")
            .expect("the local write lands");

        assert_eq!(rows(&pool).await, 2, "both writes land");
    }

    // ADR-006 — what a committed unit wrote stays.
    #[tokio::test]
    async fn a_committed_unit_keeps_its_writes() {
        let pool = pool_with_table().await;
        let manager = SqliteTransactionManager::new(pool.clone());

        let mut unit = manager.begin().await.expect("begin");
        sqlx::query("INSERT INTO t VALUES (1)")
            .execute(unit.connection())
            .await
            .expect("insert");
        unit.commit().await.expect("commit");

        assert_eq!(rows(&pool).await, 1);
    }

    // ADR-006 — a unit dropped without its commit leaves nothing.
    #[tokio::test]
    async fn a_unit_dropped_without_commit_writes_nothing() {
        let pool = pool_with_table().await;
        let manager = SqliteTransactionManager::new(pool.clone());

        let mut unit = manager.begin().await.expect("begin");
        sqlx::query("INSERT INTO t VALUES (1)")
            .execute(unit.connection())
            .await
            .expect("insert");
        drop(unit);

        assert_eq!(rows(&pool).await, 0);
    }
}
