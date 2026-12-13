//! What the application writes into a folder the user chose: complete or not at all (EXP-015),
//! under a name nothing there has (EXP-014).

use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// EXP-014 — the first name `taken` does not hold: `stem`, then `stem (2)`, `stem (3)`…,
/// before the extension when there is one.
fn free_name(stem: &str, extension: Option<&str>, taken: impl Fn(&str) -> bool) -> String {
    let named = |suffix: &str| match extension {
        Some(extension) => format!("{stem}{suffix}.{extension}"),
        None => format!("{stem}{suffix}"),
    };
    let first = named("");
    if !taken(&first) {
        return first;
    }
    (2..)
        .map(|n| named(&format!(" ({n})")))
        .find(|name| !taken(name))
        .unwrap_or(first)
}

/// EXP-014 — the names the chosen folder holds now, read without blocking.
async fn names_in(folder: &Path) -> std::io::Result<HashSet<String>> {
    let mut names = HashSet::new();
    let mut entries = tokio::fs::read_dir(folder).await?;
    while let Some(entry) = entries.next_entry().await? {
        names.insert(entry.file_name().to_string_lossy().into_owned());
    }
    Ok(names)
}

/// A temporary name in `folder` no other write can take: hidden, and unique.
fn partial_in(folder: &Path, stem: &str) -> PathBuf {
    folder.join(format!(".{stem}.partial-{}", uuid::Uuid::new_v4()))
}

/// EXP-014 / EXP-015 — gives what was written at `partial` the first free name, never over
/// what is there: a file is linked to its name, which refuses one that exists; a folder is
/// renamed once the name is checked free again. Tried until a name is taken.
async fn place(
    folder: &Path,
    stem: &str,
    extension: Option<&str>,
    partial: &Path,
) -> std::io::Result<PathBuf> {
    for _ in 0..100 {
        let taken = names_in(folder).await?;
        let name = free_name(stem, extension, |name| taken.contains(name));
        let target = folder.join(&name);
        if extension.is_some() {
            match tokio::fs::hard_link(partial, &target).await {
                Ok(()) => {
                    let _ = tokio::fs::remove_file(partial).await;
                    return Ok(target);
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                // A drive without links (a FAT USB key): renamed once checked free.
                Err(_) => {}
            }
        }
        if tokio::fs::symlink_metadata(&target).await.is_ok() {
            continue;
        }
        tokio::fs::rename(partial, &target).await?;
        return Ok(target);
    }
    Err(std::io::Error::other("no free name"))
}

/// Writes `bytes` to a new file at `path`, refusing one that exists and never following a
/// link, then flushes it to the disk.
async fn write_new(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use tokio::io::AsyncWriteExt;
    let mut file = tokio::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .await?;
    file.write_all(bytes).await?;
    file.sync_all().await
}

/// EXP-015 — the folder is written under a hidden temporary name, then named; a failure
/// removes what this call wrote, and only that.
pub async fn write_folder(
    folder: &Path,
    stem: &str,
    files: Vec<(String, Vec<u8>)>,
) -> std::io::Result<PathBuf> {
    let partial = partial_in(folder, stem);
    tokio::fs::create_dir(&partial).await?;
    let written = async {
        for (file, bytes) in &files {
            write_new(&partial.join(file), bytes).await?;
        }
        place(folder, stem, None, &partial).await
    }
    .await;
    match written {
        Ok(path) => Ok(path),
        Err(e) => {
            let _ = tokio::fs::remove_dir_all(&partial).await;
            Err(e)
        }
    }
}

/// EXP-015 — the file is written under a hidden temporary name, then named; a failure
/// removes what this call wrote, and only that.
pub async fn write_file(
    folder: &Path,
    stem: &str,
    extension: &str,
    bytes: &[u8],
) -> std::io::Result<PathBuf> {
    let partial = partial_in(folder, stem);
    let written = async {
        write_new(&partial, bytes).await?;
        place(folder, stem, Some(extension), &partial).await
    }
    .await;
    match written {
        Ok(path) => Ok(path),
        Err(e) => {
            let _ = tokio::fs::remove_file(&partial).await;
            Err(e)
        }
    }
}

#[cfg(test)]
#[path = "chosen_folder_tests.rs"]
mod tests;
