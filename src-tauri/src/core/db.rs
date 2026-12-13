use std::{fs, path::PathBuf};

use anyhow::Context;
use serde::Serialize;
use sqlx::{
    migrate::Migrator,
    sqlite::{SqliteConnectOptions, SqliteConnection, SqlitePoolOptions},
    ConnectOptions, Connection, Pool, Sqlite,
};

use super::portfolio_copy::{
    copy_portfolio, keep_opened_by, last_opened_by, restore, COPIES_DIRNAME, DATABASE_FILENAME,
};
use crate::core::logger::BACKEND;

pub(super) static MIGRATOR: Migrator = sqlx::migrate!("./migrations");

/// UPD-034 — a migration failed and the copy made before it was put back.
#[derive(Debug, thiserror::Error)]
#[error("Failed to run database migrations")]
pub struct MigrationRestored {
    /// The folder that holds the copies.
    pub backups_dir: PathBuf,
    #[source]
    source: sqlx::migrate::MigrateError,
}

/// UPD-018 / UPD-035 — what the window is told when the portfolio could not be opened.
#[derive(Debug, Clone, Serialize, specta::Type)]
pub struct MigrationFailure {
    /// The error, as the log has it.
    pub detail: String,
    /// The folder that holds the copies, when the portfolio was put back; null otherwise.
    pub backups_dir: Option<String>,
}

impl MigrationFailure {
    /// The failure of `error`, naming the copies' folder when the portfolio was put back.
    pub fn from_error(error: &anyhow::Error) -> Self {
        Self {
            detail: format!("{error:#}"),
            backups_dir: error
                .downcast_ref::<MigrationRestored>()
                .map(|restored| restored.backups_dir.to_string_lossy().into_owned()),
        }
    }
}

/// Manages the SQLite database connection and migrations.
pub struct Database {
    /// The underlying SQLx connection pool.
    pub pool: Pool<Sqlite>,
}

impl Database {
    /// Whether a portfolio has been created in `app_data_dir` (CLI-032).
    pub fn exists_in(app_data_dir: &std::path::Path) -> bool {
        app_data_dir.join(DATABASE_FILENAME).is_file()
    }

    /// Opens the existing database for reading only (CLI-018): it is neither created nor
    /// migrated and no data is written, so it can be read while the window owns it. SQLite
    /// may leave its own empty side files beside it.
    pub async fn open_read_only(app_data_dir: &std::path::Path) -> anyhow::Result<Self> {
        let db_path = app_data_dir.join(DATABASE_FILENAME);
        let connect_options = SqliteConnectOptions::new()
            .filename(&db_path)
            .read_only(true)
            .busy_timeout(std::time::Duration::from_secs(5))
            .disable_statement_logging();
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(connect_options)
            .await
            .with_context(|| format!("Failed to open SQLite read-only at {:?}", db_path))?;
        Ok(Database { pool })
    }

    /// Initializes the database at the specified path and runs pending migrations.
    pub async fn new(app_data_dir: PathBuf) -> anyhow::Result<Self> {
        Self::open_with(app_data_dir, &MIGRATOR, env!("CARGO_PKG_VERSION")).await
    }

    async fn open_with(
        app_data_dir: PathBuf,
        migrator: &Migrator,
        version: &str,
    ) -> anyhow::Result<Self> {
        let is_db_reset = reset_requested(
            cfg!(debug_assertions),
            std::env::var("RESET_DATABASE").ok().as_deref(),
        );

        let db_path = app_data_dir.join(DATABASE_FILENAME);
        if !db_path.exists() {
            fs::File::create(&db_path)
                .with_context(|| format!("Failed to create database file {:?}", db_path))?;
        }

        // Handle database reset if requested
        if is_db_reset {
            tracing::warn!("RESET_DATABASE is set - deleting existing database");
            if db_path.exists() {
                fs::remove_file(&db_path).with_context(|| "Failed to delete database")?;
                tracing::info!("Database deleted successfully");
            } else {
                tracing::info!("Database does not exist, skipping delete");
            }
        }

        tracing::trace!(target: BACKEND, "Connecting to database: {}", db_path.to_string_lossy());

        // WAL + busy_timeout: the OS-scheduled headless run (SPF-020/023) can
        // execute while the interactive app holds the same database — WAL lets
        // the two processes interleave reads/writes, busy_timeout absorbs
        // short write-lock contention instead of erroring.
        let connect_options = SqliteConnectOptions::new()
            .filename(&db_path)
            .create_if_missing(true)
            .foreign_keys(true)
            .journal_mode(sqlx::sqlite::SqliteJournalMode::Wal)
            .busy_timeout(std::time::Duration::from_secs(5))
            .disable_statement_logging();

        // UPD-032 / UPD-034 — the migrations run on one connection of their own, closed before
        // anything else: a pool may still be closing a connection in the background, whose
        // last checkpoint would write the failed run into the copy put back.
        let mut migration_conn = connect_options
            .connect()
            .await
            .with_context(|| format!("Failed to connect to SQLite at {:?}", db_path))?;
        let backups_dir = app_data_dir.join(COPIES_DIRNAME);
        let state = MigrationState::read(&mut migration_conn, migrator).await?;
        let last = last_opened_by(&mut migration_conn).await?;
        let changed = last.as_deref() != Some(version);
        let copy = if state != MigrationState::New && changed {
            match copy_portfolio(&mut migration_conn, &backups_dir, last.as_deref(), version).await
            {
                Ok(copy) => Some(copy),
                Err(e) if state == MigrationState::Pending => return Err(e),
                Err(e) => {
                    tracing::warn!(target: BACKEND, err = %format!("{e:#}"), "Portfolio opened without a copy (UPD-038)");
                    None
                }
            }
        } else {
            None
        };
        let migrated = migrator.run(&mut migration_conn).await;
        if migrated.is_ok() && changed {
            // Not kept, the next launch copies once more: no reason to stop this one.
            if let Err(e) = keep_opened_by(&mut migration_conn, version).await {
                tracing::warn!(target: BACKEND, err = %format!("{e:#}"), "Version that opened the portfolio not kept (UPD-037)");
            }
        }
        let closed = migration_conn.close().await;

        if let Err(source) = migrated {
            let Some(copy) = copy else {
                return Err(anyhow::Error::new(source).context("Failed to run database migrations"));
            };
            if let Err(e) = closed {
                tracing::warn!(target: BACKEND, err = %e, "Migration connection not closed cleanly");
            }
            restore(&db_path, &copy)
                .with_context(|| format!("Failed to run database migrations: {source}"))?;
            tracing::warn!(target: BACKEND, copy = %copy.display(), "Migration failed: portfolio put back (UPD-034)");
            return Err(MigrationRestored {
                backups_dir,
                source,
            }
            .into());
        }
        closed.context("Failed to close the migration connection")?;

        let pool = SqlitePoolOptions::new()
            .max_connections(5)
            .connect_with(connect_options)
            .await
            .with_context(|| format!("Failed to connect to SQLite at {:?}", db_path))?;

        Ok(Database { pool })
    }
}

/// Where the portfolio stands before this version's migrations.
#[derive(Debug, PartialEq, Eq)]
enum MigrationState {
    /// No migration table yet: there is nothing to copy (UPD-032).
    New,
    /// A migration of this version is not yet applied.
    Pending,
    /// None is.
    UpToDate,
}

impl MigrationState {
    async fn read(conn: &mut SqliteConnection, migrator: &Migrator) -> anyhow::Result<Self> {
        let (tracked,): (i64,) = sqlx::query_as(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = '_sqlx_migrations'",
        )
        .fetch_one(&mut *conn)
        .await
        .context("Failed to read the migration table")?;
        if tracked == 0 {
            return Ok(Self::New);
        }
        let applied: Vec<(i64,)> =
            sqlx::query_as("SELECT version FROM _sqlx_migrations WHERE success = 1")
                .fetch_all(&mut *conn)
                .await
                .context("Failed to read the applied migrations")?;
        let pending = migrator
            .iter()
            .filter(|migration| migration.migration_type.is_up_migration())
            .any(|migration| {
                !applied
                    .iter()
                    .any(|(version,)| *version == migration.version)
            });
        Ok(if pending {
            Self::Pending
        } else {
            Self::UpToDate
        })
    }
}

/// Whether `RESET_DATABASE` asks for the database to be deleted before it is opened.
/// Only a debug build listens: a release binary never deletes the user's portfolio.
fn reset_requested(debug_build: bool, variable: Option<&str>) -> bool {
    debug_build && variable.is_some_and(|value| value.to_lowercase() == "true" || value == "1")
}

#[cfg(test)]
#[path = "db_tests.rs"]
mod tests;
