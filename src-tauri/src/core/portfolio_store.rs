//! The portfolio as a whole: saved to a backup (BAK-010, BAK-011), replaced by another
//! (BAK-023 to BAK-025), and the copies of it this computer keeps (BAK-030 to BAK-032).

use std::path::{Path, PathBuf};

use anyhow::Context;
use sqlx::{
    sqlite::{SqliteConnectOptions, SqliteConnection},
    ConnectOptions, Connection, Pool, Sqlite,
};

pub use super::portfolio_candidate::{Candidate, CandidateRefused, PortfolioSummary};
use super::portfolio_copy::{delete_leftover, keep_opened_by, last_opened_by};
use super::portfolio_folder::PortfolioFolder;
pub use super::portfolio_folder::{CopyOrigin, KeptFile};
use crate::core::logger::BACKEND;

/// BAK-011 — what is this computer's, not the portfolio's: left out of a backup, and left as it
/// is by a restore. Every other table is the portfolio's.
const THIS_COMPUTERS_TABLES: [&str; 6] = [
    "import_mapper_choices",
    "price_fetch_failures",
    "price_fetch_log",
    "profile_in_use",
    "scheduled_fetch_configuration",
    "scheduled_fetch_runs",
];

/// FST-014, FST-020 — the row of `portfolio_settings` that says the portfolio was saved to a
/// backup, or restored from one.
const BACKED_UP: &str = "backed_up";

/// Why a replacement did not take place; the portfolio in place is untouched.
#[derive(Debug, thiserror::Error)]
pub enum ReplaceRefused {
    /// BAK-023 — the portfolio in place could not be put aside.
    #[error("the portfolio in place could not be put aside")]
    NotPutAside(#[source] anyhow::Error),
    /// The replacement itself failed, and was undone whole (BAK-024).
    #[error("the portfolio could not be replaced")]
    Failed(#[source] anyhow::Error),
}

/// The portfolio in place, its folder, and the version running.
pub struct PortfolioStore {
    pool: Pool<Sqlite>,
    folder: PortfolioFolder,
    version: &'static str,
}

impl PortfolioStore {
    /// The portfolio open on `pool`, whose copies are in `folder`, as `version` runs.
    pub fn new(pool: Pool<Sqlite>, folder: PathBuf, version: &'static str) -> Self {
        Self {
            pool,
            folder: PortfolioFolder::new(folder),
            version,
        }
    }

    /// The version running.
    pub fn version(&self) -> &'static str {
        self.version
    }

    /// Deletes what a backup or a restore the computer stopped in left half-done.
    pub fn sweep_leftovers(&self) {
        self.folder.sweep_leftovers();
    }

    /// BAK-020 — what the portfolio in place holds.
    pub async fn summary(&self) -> anyhow::Result<PortfolioSummary> {
        let mut conn = self.pool.acquire().await.context("No connection")?;
        PortfolioSummary::read(&mut conn).await
    }

    /// BAK-010, BAK-011 — the portfolio as one database, what is this computer's left out. It
    /// says that it was saved, so the portfolio restored from it does too (FST-014).
    pub async fn backup(&self) -> anyhow::Result<Vec<u8>> {
        let folder = self.folder.working_folder()?;
        let file = folder.file();
        sqlx::query("VACUUM INTO ?")
            .bind(file.to_string_lossy().into_owned())
            .execute(&self.pool)
            .await
            .context("Failed to copy the portfolio")?;
        let mut conn = SqliteConnectOptions::new()
            .filename(&file)
            .foreign_keys(true)
            .disable_statement_logging()
            .connect()
            .await
            .context("Failed to open the backup")?;
        for table in THIS_COMPUTERS_TABLES {
            execute(&mut conn, format!("DELETE FROM {table}")).await?;
        }
        keep_backed_up(&mut conn).await?;
        // What was deleted leaves the file too.
        execute(&mut conn, "VACUUM".to_string()).await?;
        conn.close().await.context("Failed to close the backup")?;
        tokio::fs::read(&file)
            .await
            .context("Failed to read the backup")
    }

    /// FST-014 — keeps that the portfolio was saved to a backup.
    pub async fn keep_backed_up(&self) -> anyhow::Result<()> {
        let mut conn = self.pool.acquire().await.context("No connection")?;
        keep_backed_up(&mut conn).await
    }

    /// FST-014 — whether the portfolio was saved to a backup, or restored from one.
    pub async fn was_backed_up(&self) -> anyhow::Result<bool> {
        let kept: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM portfolio_settings WHERE name = ?")
                .bind(BACKED_UP)
                .fetch_one(&self.pool)
                .await
                .context("Failed to read whether the portfolio was saved")?;
        Ok(kept > 0)
    }

    /// BAK-021, BAK-022, BAK-025 — reads what is at `path` as a portfolio that could take the
    /// place of this one.
    pub async fn candidate(&self, path: &Path) -> Result<Candidate, CandidateRefused> {
        self.folder.candidate(path).await
    }

    /// BAK-030 — the copies kept: the portfolios put aside, then the updates' copies, each
    /// latest first.
    pub fn kept_copies(&self) -> anyhow::Result<Vec<KeptFile>> {
        self.folder.kept_copies()
    }

    /// BAK-023 to BAK-025 — puts the portfolio in place aside, then replaces it with
    /// `candidate`, whole or not at all. Whether a portfolio was put aside: an empty one is
    /// not.
    pub async fn replace(&self, candidate: &Candidate) -> Result<bool, ReplaceRefused> {
        // The tables are replaced one by one: what links them holds again at the end only. The
        // connection is closed after, and never goes back to the pool without the check.
        let mut conn = self
            .pool
            .connect_options()
            .as_ref()
            .clone()
            .foreign_keys(false)
            .connect()
            .await
            .map_err(|e| ReplaceRefused::Failed(e.into()))?;
        let replaced = self.replace_on(&mut conn, candidate).await;
        // Closing it undoes a replacement that was not committed.
        if let Err(e) = conn.close().await {
            tracing::warn!(target: BACKEND, err = %e, "the restore's connection was not closed cleanly");
        }
        let put_aside = replaced?;
        if let Some(current) = &put_aside {
            self.folder.keep_three_put_aside(current);
        }
        Ok(put_aside.is_some())
    }

    async fn replace_on(
        &self,
        conn: &mut SqliteConnection,
        candidate: &Candidate,
    ) -> Result<Option<PathBuf>, ReplaceRefused> {
        let failed = ReplaceRefused::Failed;
        sqlx::query("ATTACH DATABASE ? AS restored")
            .bind(candidate.file().to_string_lossy().into_owned())
            .execute(&mut *conn)
            .await
            .map_err(|e| failed(e.into()))?;
        // From here nothing else writes: what is put aside is exactly what is replaced.
        execute(conn, "BEGIN IMMEDIATE".to_string())
            .await
            .map_err(failed)?;
        let put_aside = self
            .put_aside()
            .await
            .map_err(ReplaceRefused::NotPutAside)?;
        let replaced = self.replace_tables(conn).await;
        if let Err(e) = replaced {
            // Nothing was replaced: the portfolio put aside is still the one in place.
            if let Some(copy) = &put_aside {
                delete_leftover(copy);
            }
            return Err(failed(e));
        }
        Ok(put_aside)
    }

    /// BAK-023 — copies the portfolio in place; none when it is empty.
    async fn put_aside(&self) -> anyhow::Result<Option<PathBuf>> {
        let mut conn = self.pool.acquire().await.context("No connection")?;
        if PortfolioSummary::read(&mut conn).await?.empty {
            return Ok(None);
        }
        let last = last_opened_by(&mut conn).await?;
        self.folder
            .put_aside(&mut conn, last.as_deref())
            .await
            .map(Some)
    }

    /// BAK-024 — every table of the portfolio takes the rows of the restored one.
    async fn replace_tables(&self, conn: &mut SqliteConnection) -> anyhow::Result<()> {
        let tables: Vec<String> = sqlx::query_scalar(
            "SELECT name FROM main.sqlite_master WHERE type = 'table'
             AND name NOT LIKE 'sqlite_%' AND name <> '_sqlx_migrations'",
        )
        .fetch_all(&mut *conn)
        .await
        .context("Failed to list the tables")?;
        for table in tables
            .iter()
            .filter(|table| !THIS_COMPUTERS_TABLES.contains(&table.as_str()))
        {
            let columns: Vec<String> =
                sqlx::query_scalar("SELECT name FROM pragma_table_info(?, 'main')")
                    .bind(table)
                    .fetch_all(&mut *conn)
                    .await
                    .with_context(|| format!("Failed to read the columns of {table}"))?;
            let columns = format!("\"{}\"", columns.join("\", \""));
            execute(conn, format!("DELETE FROM main.\"{table}\"")).await?;
            execute(
                conn,
                format!("INSERT INTO main.\"{table}\" ({columns}) SELECT {columns} FROM restored.\"{table}\""),
            )
            .await?;
        }
        // This computer's record of a fetch, for an asset that is no longer there.
        execute(
            conn,
            "DELETE FROM main.price_fetch_failures WHERE asset_id NOT IN (SELECT id FROM main.assets)"
                .to_string(),
        )
        .await?;
        keep_opened_by(conn, self.version).await?;
        execute(conn, "COMMIT".to_string()).await
    }
}

/// Runs a statement made of the portfolio's own table and column names.
async fn execute(conn: &mut SqliteConnection, statement: String) -> anyhow::Result<()> {
    let what = statement.chars().take(60).collect::<String>();
    sqlx::query(sqlx::AssertSqlSafe(statement))
        .execute(&mut *conn)
        .await
        .with_context(|| format!("Failed on {what:?}"))?;
    Ok(())
}

async fn keep_backed_up(conn: &mut SqliteConnection) -> anyhow::Result<()> {
    sqlx::query(
        "INSERT INTO portfolio_settings (name, value) VALUES (?, 'true')
         ON CONFLICT (name) DO UPDATE SET value = excluded.value",
    )
    .bind(BACKED_UP)
    .execute(&mut *conn)
    .await
    .context("Failed to keep that the portfolio was saved")?;
    Ok(())
}
