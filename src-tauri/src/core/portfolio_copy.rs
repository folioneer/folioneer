//! The copies of the portfolio made at each change of version (UPD-032, UPD-033, UPD-037,
//! UPD-039): how one is named, made, kept and put back.

use std::{
    cmp::Reverse,
    fs,
    path::{Path, PathBuf},
};

use anyhow::Context;
use sqlx::sqlite::SqliteConnection;

use crate::core::logger::BACKEND;

/// The portfolio's file, in the data folder.
pub(super) const DATABASE_FILENAME: &str = "portfolio";

/// UPD-032 — the folder beside the portfolio that holds its copies.
pub(super) const COPIES_DIRNAME: &str = "backups";

/// UPD-033 — how many versions keep a copy.
const VERSIONS_KEPT: usize = 2;

/// UPD-037 — the row of `portfolio_settings` that says which version last opened the portfolio.
/// Read and written here, not by the currency context that holds the table: it is read before
/// the migrations, when no context exists yet.
const LAST_OPENED_BY: &str = "last_opened_by";

/// What a copy's name says when the portfolio did not keep the version that last opened it.
const UNKNOWN_VERSION: &str = "unknown";

const STAMP_FORMAT: &str = "%Y%m%dT%H%M%S%3fZ";

/// What the name of a copy being written ends with.
const PARTIAL: &str = ".partial";

/// Past this time a copy still partial is no longer being written.
const LONGEST_COPY: chrono::TimeDelta = chrono::TimeDelta::hours(1);

/// UPD-037 — the version that last opened the portfolio; none when it was last opened before
/// that was kept.
pub(super) async fn last_opened_by(conn: &mut SqliteConnection) -> anyhow::Result<Option<String>> {
    let settings: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'portfolio_settings'",
    )
    .fetch_one(&mut *conn)
    .await
    .context("Failed to look for the portfolio's settings")?;
    if settings == 0 {
        return Ok(None);
    }
    sqlx::query_scalar("SELECT value FROM portfolio_settings WHERE name = ?")
        .bind(LAST_OPENED_BY)
        .fetch_optional(&mut *conn)
        .await
        .context("Failed to read the version that last opened the portfolio")
}

/// UPD-037 — keeps `version` as the one that last opened the portfolio.
pub(super) async fn keep_opened_by(
    conn: &mut SqliteConnection,
    version: &str,
) -> anyhow::Result<()> {
    sqlx::query(
        "INSERT INTO portfolio_settings (name, value) VALUES (?, ?)
         ON CONFLICT (name) DO UPDATE SET value = excluded.value",
    )
    .bind(LAST_OPENED_BY)
    .bind(version)
    .execute(&mut *conn)
    .await
    .context("Failed to keep the version that opened the portfolio")?;
    Ok(())
}

/// Copies the portfolio open on `conn`, last opened by `last`, whole, into `copies_dir`: the
/// copy's name says that version and the time.
pub(super) async fn write_copy(
    conn: &mut SqliteConnection,
    copies_dir: &Path,
    last: Option<&str>,
) -> anyhow::Result<PathBuf> {
    fs::create_dir_all(copies_dir).with_context(|| format!("Failed to create {copies_dir:?}"))?;
    delete_partial_copies(copies_dir);
    let stamp = chrono::Utc::now().format(STAMP_FORMAT);
    let version = last.unwrap_or(UNKNOWN_VERSION);
    let copy = copies_dir.join(format!("{DATABASE_FILENAME}-{version}-{stamp}"));
    // Written under another name, then renamed: a copy cut short is never taken for a whole one.
    let partial = copy.with_file_name(format!("{DATABASE_FILENAME}-{stamp}{PARTIAL}"));
    let written = sqlx::query("VACUUM INTO ?")
        .bind(partial.to_string_lossy().into_owned())
        .execute(&mut *conn)
        .await
        .map_err(anyhow::Error::new)
        .and_then(|_| fs::rename(&partial, &copy).map_err(anyhow::Error::new));
    if let Err(e) = written {
        delete_leftover(&partial);
        return Err(e.context(format!("Failed to copy the portfolio to {copy:?}")));
    }
    Ok(copy)
}

/// Deletes the copies the computer stopped in, each the size of a portfolio, with what the
/// database kept beside them. None of them stops the next copy, and a recent one is left: the
/// scheduled fetch may be writing it.
fn delete_partial_copies(copies_dir: &Path) {
    let entries = match fs::read_dir(copies_dir) {
        Ok(entries) => entries,
        Err(e) => {
            tracing::warn!(target: BACKEND, folder = %copies_dir.display(), err = %e, "Copies cut short not looked for");
            return;
        }
    };
    let cut_short = chrono::Utc::now().naive_utc() - LONGEST_COPY;
    for path in entries.flatten().map(|entry| entry.path()) {
        if partial_copy_made_at(&path).is_some_and(|made_at| made_at < cut_short) {
            delete_leftover(&path);
        }
    }
}

/// When the copy being written at `path`, or beside which the database keeps the file at
/// `path`, was started; none for any other file.
fn partial_copy_made_at(path: &Path) -> Option<chrono::NaiveDateTime> {
    let name = path.file_name()?.to_str()?;
    let rest = name.strip_prefix(DATABASE_FILENAME)?.strip_prefix('-')?;
    let (stamp, _) = rest.split_once(PARTIAL)?;
    chrono::NaiveDateTime::parse_from_str(stamp, STAMP_FORMAT).ok()
}

/// Deletes a file no longer of use, if it is there. One that cannot be deleted takes only room:
/// it is logged, and stops nothing.
pub(super) fn delete_leftover(path: &Path) {
    match fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            tracing::warn!(target: BACKEND, file = %path.display(), err = %e, "File no longer of use not deleted");
        }
        _ => {}
    }
}

/// UPD-032 — copies the open portfolio, last opened by `last`, into `copies_dir`, then keeps
/// what UPD-033 says, or every other version's copy when `going_back` (UPD-039).
pub(super) async fn copy_portfolio(
    conn: &mut SqliteConnection,
    copies_dir: &Path,
    last: Option<&str>,
    going_back: bool,
) -> anyhow::Result<PathBuf> {
    let copy = write_copy(conn, copies_dir, last).await?;
    tracing::info!(target: BACKEND, copy = %copy.display(), "Portfolio copied before this version opens it (UPD-032)");
    // A copy that cannot be deleted is harmless; it never stops the launch.
    if let Err(e) = keep_latest_copies(copies_dir, &copy, going_back) {
        tracing::warn!(target: BACKEND, err = %e, "Older portfolio copies not deleted (UPD-033)");
    }
    Ok(copy)
}

/// Whether `running` is an older version than `last`; an unknown version is older than any.
pub(super) fn is_older(running: &str, last: Option<&str>) -> bool {
    let parsed = |version: &str| semver::Version::parse(version).ok();
    match (parsed(running), last.and_then(parsed)) {
        (Some(running), Some(last)) => running < last,
        _ => false,
    }
}

/// A copy as its name describes it: `portfolio-{version}-{stamp}`, or `portfolio-{stamp}` for
/// one made before the name said the version.
pub(super) struct Copy {
    pub(super) path: PathBuf,
    pub(super) version: Option<String>,
    pub(super) made_at: chrono::NaiveDateTime,
}

impl Copy {
    /// The copy at `path`; none for any other file.
    fn at(path: PathBuf) -> Option<Self> {
        let name = path.file_name()?.to_str()?;
        let rest = name.strip_prefix(DATABASE_FILENAME)?.strip_prefix('-')?;
        let (version, stamp) = match rest.rsplit_once('-') {
            Some((version, stamp)) => (Some(version), stamp),
            None => (None, rest),
        };
        let made_at = chrono::NaiveDateTime::parse_from_str(stamp, STAMP_FORMAT).ok()?;
        let version = version
            .filter(|version| *version != UNKNOWN_VERSION)
            .map(str::to_string);
        Some(Self {
            path,
            version,
            made_at,
        })
    }
}

/// The copies `copies_dir` holds, latest first; none when there is no such folder.
pub(super) fn copies_in(copies_dir: &Path) -> anyhow::Result<Vec<Copy>> {
    if !copies_dir.exists() {
        return Ok(Vec::new());
    }
    let mut copies: Vec<Copy> = fs::read_dir(copies_dir)
        .with_context(|| format!("Failed to list {copies_dir:?}"))?
        .filter_map(|entry| Copy::at(entry.ok()?.path()))
        .collect();
    copies.sort_by_key(|copy| Reverse(copy.made_at));
    Ok(copies)
}

/// UPD-033 — keeps the latest copy of each of the two versions copied last, an unknown version
/// counting as one, and deletes the others; `going_back` (UPD-039), only the older copies of
/// the version just copied. `current`, the copy just made, is the latest even when the clock
/// went back. A copy that cannot be deleted is left, and the others are still deleted.
fn keep_latest_copies(copies_dir: &Path, current: &Path, going_back: bool) -> anyhow::Result<()> {
    let mut copies = copies_in(copies_dir)?;
    copies.sort_by_key(|copy| (copy.path != current, Reverse(copy.made_at)));

    let mut versions: Vec<Option<String>> = Vec::new();
    for copy in copies {
        let latest = !versions.contains(&copy.version);
        if latest {
            versions.push(copy.version.clone());
        }
        let kept = if going_back {
            latest || versions.first() != Some(&copy.version)
        } else {
            latest && versions.len() <= VERSIONS_KEPT
        };
        if kept {
            continue;
        }
        if let Err(e) = fs::remove_file(&copy.path) {
            tracing::warn!(target: BACKEND, copy = %copy.path.display(), err = %e, "Older portfolio copy not deleted (UPD-033)");
        }
    }
    Ok(())
}

/// The WAL side files of the portfolio at `db_path`.
fn side_files(db_path: &Path) -> [PathBuf; 2] {
    ["-wal", "-shm"].map(|suffix| PathBuf::from(format!("{}{suffix}", db_path.to_string_lossy())))
}

/// UPD-034 — puts `copy` back in place of the closed portfolio at `db_path`.
pub(super) fn restore(db_path: &Path, copy: &Path) -> anyhow::Result<()> {
    for side in side_files(db_path) {
        match fs::remove_file(&side) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                return Err(e).with_context(|| format!("Failed to delete {:?}", side));
            }
            _ => {}
        }
    }
    // Copied beside the portfolio, then renamed over it: a crash leaves either file whole.
    let restoring = db_path.with_extension("restoring");
    fs::copy(copy, &restoring)
        .with_context(|| format!("Failed to copy {:?} beside the portfolio", copy))?;
    fs::rename(&restoring, db_path)
        .with_context(|| format!("Failed to put {:?} back in place of the portfolio", copy))?;
    Ok(())
}

#[cfg(test)]
#[path = "portfolio_copy_tests.rs"]
mod tests;
