//! The portfolio a newer version changed, neither opened nor changed by this one (UPD-040): the
//! copy that may take its place (UPD-041), and its replacement before it is open (BAK-029).

use std::cmp::Reverse;
use std::path::{Path, PathBuf};

use anyhow::Context;
use sqlx::{
    sqlite::{SqliteConnectOptions, SqliteConnection},
    ConnectOptions, Connection,
};

use super::portfolio_candidate::{Candidate, CandidateRefused, PortfolioSummary};
use super::portfolio_copy::{delete_leftover, keep_opened_by, last_opened_by, restore};
use super::portfolio_folder::{KeptFile, PortfolioFolder};
use super::portfolio_store::ReplaceRefused;
use crate::core::logger::BACKEND;

/// The portfolio in place, which the version running cannot read.
pub struct UnopenedPortfolio {
    folder: PortfolioFolder,
    version: &'static str,
}

impl UnopenedPortfolio {
    /// The portfolio of `folder`, as `version` runs. What a restore the computer stopped in left
    /// half-done is deleted.
    pub fn new(folder: PathBuf, version: &'static str) -> Self {
        let folder = PortfolioFolder::new(folder);
        folder.sweep_leftovers();
        Self { folder, version }
    }

    /// BAK-030 — the copies kept on this computer.
    pub fn kept_copies(&self) -> anyhow::Result<Vec<KeptFile>> {
        self.folder.kept_copies()
    }

    /// UPD-041 — the latest copy the running version left and can read, else the latest one it
    /// can read, with what it holds.
    pub async fn copy_offered(
        &self,
    ) -> Result<Option<(KeptFile, PortfolioSummary)>, CandidateRefused> {
        let mut copies = self.kept_copies().map_err(CandidateRefused::Unreadable)?;
        copies.sort_by_key(|copy| {
            let ours = copy.app_version.as_deref() == Some(self.version);
            (!ours, Reverse(copy.made_at))
        });
        for copy in copies {
            match self.candidate(&copy.path).await {
                Ok(candidate) => return Ok(Some((copy, candidate.summary))),
                // Nothing is wrong with the copy: the next one may be read.
                Err(e @ CandidateRefused::NotCopied(_)) => return Err(e),
                Err(e) => {
                    tracing::info!(target: BACKEND, err = ?e, "a kept copy is not offered (UPD-041)");
                }
            }
        }
        Ok(None)
    }

    /// BAK-021, BAK-022, BAK-025 — reads what is at `path` as a portfolio that could take the
    /// place of this one.
    pub async fn candidate(&self, path: &Path) -> Result<Candidate, CandidateRefused> {
        self.folder.candidate(path).await
    }

    /// BAK-029, BAK-033 — puts the portfolio in place aside, then replaces its file with
    /// `candidate`'s, this computer's data included.
    pub async fn replace(&self, candidate: &Candidate) -> Result<(), ReplaceRefused> {
        let in_place = self.folder.portfolio();
        let mut conn = connect(&in_place)
            .await
            .map_err(ReplaceRefused::NotPutAside)?;
        let put_aside = self.put_aside(&mut conn).await;
        let closed = close_whole(conn).await;
        let put_aside = put_aside.map_err(ReplaceRefused::NotPutAside)?;
        let replaced = match closed {
            Ok(()) => self.put_in_place(candidate, &in_place).await,
            Err(e) => Err(e),
        };
        if let Err(e) = replaced {
            // Nothing was replaced: the portfolio put aside is still the one in place.
            delete_leftover(&put_aside);
            return Err(ReplaceRefused::Failed(e));
        }
        self.folder.keep_three_put_aside(&put_aside);
        Ok(())
    }

    async fn put_aside(&self, conn: &mut SqliteConnection) -> anyhow::Result<PathBuf> {
        let last = last_opened_by(conn).await?;
        self.folder.put_aside(conn, last.as_deref()).await
    }

    async fn put_in_place(&self, candidate: &Candidate, in_place: &Path) -> anyhow::Result<()> {
        let mut conn = connect(&candidate.file()).await?;
        keep_opened_by(&mut conn, self.version).await?;
        settings_anew(&mut conn).await?;
        conn.close()
            .await
            .context("Failed to close the candidate")?;
        restore(in_place, &candidate.file())
    }
}

/// BAK-033 — a backup holds no settings of the scheduled fetch (BAK-011): they start anew, off.
/// The ones a kept copy holds stay.
async fn settings_anew(conn: &mut SqliteConnection) -> anyhow::Result<()> {
    sqlx::query("INSERT OR IGNORE INTO scheduled_fetch_configuration (id) VALUES (1)")
        .execute(conn)
        .await
        .context("Failed to start the scheduled fetch's settings anew")?;
    Ok(())
}

async fn connect(file: &Path) -> anyhow::Result<SqliteConnection> {
    SqliteConnectOptions::new()
        .filename(file)
        .busy_timeout(std::time::Duration::from_secs(5))
        .disable_statement_logging()
        .connect()
        .await
        .with_context(|| format!("Failed to open {file:?}"))
}

/// Closes a portfolio once all it holds is in its own file, with nothing left beside it to lose.
/// Refused while another program has it open: leaving the WAL mode takes being alone on it.
async fn close_whole(mut conn: SqliteConnection) -> anyhow::Result<()> {
    let mode: String = sqlx::query_scalar("PRAGMA journal_mode = DELETE")
        .fetch_one(&mut conn)
        .await
        .context("Failed to write the portfolio whole, alone on it")?;
    conn.close()
        .await
        .context("Failed to close the portfolio")?;
    anyhow::ensure!(mode == "delete", "the portfolio is still in {mode} mode");
    Ok(())
}
