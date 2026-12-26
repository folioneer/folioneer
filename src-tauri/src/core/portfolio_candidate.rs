//! A portfolio that may replace the one in place: a backup file or a kept copy, copied apart,
//! checked whole and brought up to date (BAK-020 to BAK-022, BAK-025).

use std::path::{Path, PathBuf};

use anyhow::Context;
use sqlx::{
    migrate::Migrator,
    sqlite::{SqliteConnectOptions, SqliteConnection},
    ConnectOptions, Connection,
};

use super::cash::is_cash_asset;
use super::portfolio_copy::last_opened_by;

/// What the first bytes of every SQLite database say.
const SQLITE_HEADER: &[u8] = b"SQLite format 3\0";

/// The code of a database that has no room left.
const SQLITE_FULL: &str = "13";

/// BAK — what tells two portfolios apart before one replaces the other.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortfolioSummary {
    /// The version of the application that last opened it (UPD-037), when known.
    pub app_version: Option<String>,
    /// How many accounts it holds, over every profile.
    pub accounts: u32,
    /// How many transactions they hold.
    pub transactions: u32,
    /// The date of the latest one.
    pub latest_transaction: Option<String>,
    /// Whether it holds neither an account nor an asset (BAK-023).
    pub empty: bool,
}

impl PortfolioSummary {
    pub(super) async fn read(conn: &mut SqliteConnection) -> anyhow::Result<Self> {
        let app_version = last_opened_by(conn).await?;
        let accounts: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM accounts")
            .fetch_one(&mut *conn)
            .await
            .context("Failed to count the accounts")?;
        let (transactions, latest_transaction): (i64, Option<String>) =
            sqlx::query_as("SELECT COUNT(*), MAX(date) FROM transactions")
                .fetch_one(&mut *conn)
                .await
                .context("Failed to count the transactions")?;
        let assets: Vec<String> = sqlx::query_scalar("SELECT id FROM assets")
            .fetch_all(&mut *conn)
            .await
            .context("Failed to list the assets")?;
        Ok(Self {
            app_version,
            accounts: u32::try_from(accounts).unwrap_or(u32::MAX),
            transactions: u32::try_from(transactions).unwrap_or(u32::MAX),
            latest_transaction,
            empty: accounts == 0 && assets.iter().all(|id| is_cash_asset(id)),
        })
    }
}

/// BAK-022, BAK-034 — why something cannot take the portfolio's place.
#[derive(Debug, thiserror::Error)]
pub enum CandidateRefused {
    /// It cannot be read, is not a whole portfolio, or cannot be brought up to date.
    #[error("it cannot be read as a whole portfolio")]
    Unreadable(#[source] anyhow::Error),
    /// BAK-034 — this computer could not write the copy it is read through, or had no room left
    /// to bring it up to date.
    #[error("it could not be copied apart on this computer")]
    NotCopied(#[source] anyhow::Error),
    /// It holds data a newer version wrote that this one does not know.
    #[error("a newer version wrote it")]
    Newer {
        /// That version, when the portfolio kept it.
        version: Option<String>,
    },
}

impl CandidateRefused {
    /// BAK-034 — a disk that filled is this computer's, not what is wrong with the source.
    fn unless_the_disk_is_full(self) -> Self {
        match self {
            Self::Unreadable(e) if is_disk_full(&e) => Self::NotCopied(e),
            refused => refused,
        }
    }
}

/// Whether the database stopped for want of room.
fn is_disk_full(error: &anyhow::Error) -> bool {
    error
        .chain()
        .filter_map(|cause| cause.downcast_ref::<sqlx::Error>()?.as_database_error())
        .any(|cause| cause.code().as_deref() == Some(SQLITE_FULL))
}

/// A folder of this computer's data folder, removed with what it holds once let go.
#[derive(Debug)]
pub(super) struct WorkingFolder(PathBuf);

impl WorkingFolder {
    pub(super) fn new(parent: &Path) -> anyhow::Result<Self> {
        let folder = parent.join(uuid::Uuid::new_v4().to_string());
        std::fs::create_dir_all(&folder).with_context(|| format!("Failed to create {folder:?}"))?;
        Ok(Self(folder))
    }

    pub(super) fn file(&self) -> PathBuf {
        self.0.join("portfolio")
    }
}

impl Drop for WorkingFolder {
    fn drop(&mut self) {
        if let Err(error) = std::fs::remove_dir_all(&self.0) {
            tracing::warn!(target: crate::core::BACKEND, folder = %self.0.display(), err = %error, "a working folder was not removed");
        }
    }
}

/// A whole portfolio in the form this version keeps its data in, apart from the file or the
/// copy it comes from, which stays as it was (BAK-025).
#[derive(Debug)]
pub struct Candidate {
    /// What it holds, the version being the one that wrote it.
    pub summary: PortfolioSummary,
    folder: WorkingFolder,
}

impl Candidate {
    pub(super) fn file(&self) -> PathBuf {
        self.folder.file()
    }

    /// Reads `source`, through a copy of it in `folder`.
    pub(super) async fn read(
        source: &Path,
        folder: WorkingFolder,
        migrator: &Migrator,
    ) -> Result<Self, CandidateRefused> {
        let file = folder.file();
        copy_database(source, &file).await?;
        let mut conn = SqliteConnectOptions::new()
            .filename(&file)
            .foreign_keys(true)
            .disable_statement_logging()
            .connect()
            .await
            .map_err(|e| CandidateRefused::Unreadable(e.into()))?;
        let read = Self::bring_up_to_date(&mut conn, migrator).await;
        let closed = conn.close().await;
        let summary = read.map_err(CandidateRefused::unless_the_disk_is_full)?;
        closed.map_err(|e| CandidateRefused::Unreadable(e.into()).unless_the_disk_is_full())?;
        Ok(Self { summary, folder })
    }

    async fn bring_up_to_date(
        conn: &mut SqliteConnection,
        migrator: &Migrator,
    ) -> Result<PortfolioSummary, CandidateRefused> {
        undamaged(conn)
            .await
            .map_err(CandidateRefused::Unreadable)?;
        let applied: Vec<i64> = sqlx::query_scalar("SELECT version FROM _sqlx_migrations")
            .fetch_all(&mut *conn)
            .await
            .map_err(|e| CandidateRefused::Unreadable(e.into()))?;
        if applied
            .iter()
            .any(|applied| !migrator.version_exists(*applied))
        {
            // Whatever its tables are: this version may not know them.
            let version = last_opened_by(conn)
                .await
                .map_err(CandidateRefused::Unreadable)?;
            return Err(CandidateRefused::Newer { version });
        }
        holds_a_portfolio(conn)
            .await
            .map_err(CandidateRefused::Unreadable)?;
        migrator
            .run_direct(None, conn, false)
            .await
            .map_err(|e| CandidateRefused::Unreadable(e.into()))?;
        PortfolioSummary::read(conn)
            .await
            .map_err(CandidateRefused::Unreadable)
    }
}

/// Copies `source` to `file`, a new one, when it starts as a database does. What cannot be read
/// of `source` is told apart from what this computer cannot write.
async fn copy_database(source: &Path, file: &Path) -> Result<(), CandidateRefused> {
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
    let unreadable = |e: std::io::Error| {
        CandidateRefused::Unreadable(
            anyhow::Error::new(e).context(format!("Failed to read {source:?}")),
        )
    };
    let not_copied = |e: std::io::Error| {
        CandidateRefused::NotCopied(anyhow::Error::new(e).context("Failed to write the copy"))
    };
    let mut from = BufReader::new(tokio::fs::File::open(source).await.map_err(unreadable)?);
    let mut header = [0_u8; SQLITE_HEADER.len()];
    from.read_exact(&mut header).await.map_err(unreadable)?;
    if header != SQLITE_HEADER {
        return Err(CandidateRefused::Unreadable(anyhow::anyhow!(
            "{source:?} is no database"
        )));
    }
    let mut to = tokio::fs::File::create(file).await.map_err(not_copied)?;
    to.write_all(&header).await.map_err(not_copied)?;
    loop {
        let read = from.fill_buf().await.map_err(unreadable)?;
        if read.is_empty() {
            break;
        }
        to.write_all(read).await.map_err(not_copied)?;
        let written = read.len();
        from.consume(written);
    }
    to.flush().await.map_err(not_copied)
}

async fn undamaged(conn: &mut SqliteConnection) -> anyhow::Result<()> {
    let damage: String = sqlx::query_scalar("PRAGMA integrity_check(1)")
        .fetch_one(&mut *conn)
        .await
        .context("Failed to check the database")?;
    anyhow::ensure!(damage == "ok", "the database is damaged: {damage}");
    Ok(())
}

async fn holds_a_portfolio(conn: &mut SqliteConnection) -> anyhow::Result<()> {
    let tables: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table'
         AND name IN ('accounts', 'assets', 'transactions')",
    )
    .fetch_one(&mut *conn)
    .await
    .context("Failed to list the tables")?;
    anyhow::ensure!(tables == 3, "the database is no portfolio");
    Ok(())
}

#[cfg(test)]
#[path = "portfolio_candidate_tests.rs"]
mod tests;
