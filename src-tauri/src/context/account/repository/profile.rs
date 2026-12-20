//! PFL — the profiles' storage.

use anyhow::{Context, Result};
use async_trait::async_trait;
use sqlx::{Pool, Sqlite};

use crate::context::account::domain::{
    Profile, ProfileRepository, ProfileSummary, DEFAULT_PROFILE_ID,
};
use crate::shared::domain::name::same_name;

/// The profiles' SQLite storage.
pub struct SqliteProfileRepository {
    pool: Pool<Sqlite>,
}

impl SqliteProfileRepository {
    /// A repository over `pool`.
    pub fn new(pool: Pool<Sqlite>) -> Self {
        Self { pool }
    }
}

/// PFL-012 / PFL-014 — the profile in use, read on `pool`: the chosen one while it exists,
/// the default profile otherwise. The one query both repositories of the context use.
pub(super) async fn profile_in_use(pool: &Pool<Sqlite>) -> Result<String> {
    let row = sqlx::query!(
        r#"SELECT COALESCE(
               (SELECT p.id FROM profiles p JOIN profile_in_use u ON u.profile_id = p.id),
               ?) AS "id!: String""#,
        DEFAULT_PROFILE_ID
    )
    .fetch_one(pool)
    .await
    .context("read the profile in use")?;
    Ok(row.id)
}

#[async_trait]
impl ProfileRepository for SqliteProfileRepository {
    async fn list(&self) -> Result<Vec<ProfileSummary>> {
        // PFL-023 — archived accounts are counted apart; an account whose profile is gone
        // counts in the
        // default profile ('default-profile', DEFAULT_PROFILE_ID).
        let rows = sqlx::query!(
            r#"SELECT p.id AS "id!", p.name, 
                      COUNT(a.id) FILTER (WHERE a.archived = 0) AS "account_count!: i64",
                      COUNT(a.id) FILTER (WHERE a.archived = 1) AS "archived_account_count!: i64"
               FROM profiles p LEFT JOIN accounts a
                 ON COALESCE((SELECT q.id FROM profiles q WHERE q.id = a.profile_id),
                             'default-profile') = p.id
               GROUP BY p.id, p.name"#
        )
        .fetch_all(&self.pool)
        .await
        .context("list profiles")?;
        Ok(rows
            .into_iter()
            .map(|row| {
                ProfileSummary::new(
                    Profile::restore(row.id, row.name),
                    u32::try_from(row.account_count).unwrap_or(u32::MAX),
                    u32::try_from(row.archived_account_count).unwrap_or(u32::MAX),
                )
            })
            .collect())
    }

    async fn get(&self, id: &str) -> Result<Option<Profile>> {
        let row = sqlx::query!(r#"SELECT id AS "id!", name FROM profiles WHERE id = ?"#, id)
            .fetch_optional(&self.pool)
            .await
            .context("get profile")?;
        Ok(row.map(|row| Profile::restore(row.id, row.name)))
    }

    async fn name_taken(&self, name: &str, except_id: Option<String>) -> Result<bool> {
        let except = except_id.unwrap_or_default();
        // PFL-020 — compared here, the case ignored for every letter.
        let names = sqlx::query_scalar!(
            r#"SELECT name AS "name!" FROM profiles WHERE name IS NOT NULL AND id != ?"#,
            except
        )
        .fetch_all(&self.pool)
        .await
        .context("profile name taken")?;
        Ok(names.iter().any(|taken| same_name(taken, name)))
    }

    async fn save(&self, profile: &Profile) -> Result<()> {
        sqlx::query!(
            r#"INSERT INTO profiles (id, name) VALUES (?, ?)
               ON CONFLICT(id) DO UPDATE SET name = excluded.name"#,
            profile.id,
            profile.name
        )
        .execute(&self.pool)
        .await
        .context("save profile")?;
        Ok(())
    }

    async fn in_use(&self) -> Result<String> {
        profile_in_use(&self.pool).await
    }

    async fn set_in_use(&self, id: &str) -> Result<()> {
        sqlx::query!(
            "INSERT INTO profile_in_use (id, profile_id) VALUES (1, ?)
             ON CONFLICT(id) DO UPDATE SET profile_id = excluded.profile_id",
            id
        )
        .execute(&self.pool)
        .await
        .context("choose the profile in use")?;
        Ok(())
    }

    async fn delete_if_empty(&self, id: &str) -> Result<bool> {
        // PFL-011 / PFL-040 — never the default profile ('default-profile', DEFAULT_PROFILE_ID),
        // never one an account belongs to: checked in the statement that removes.
        let deleted = sqlx::query!(
            r#"DELETE FROM profiles
               WHERE id = ? AND id != 'default-profile'
                 AND NOT EXISTS (SELECT 1 FROM accounts WHERE accounts.profile_id = profiles.id)"#,
            id
        )
        .execute(&self.pool)
        .await
        .context("delete profile")?;
        let removed = deleted.rows_affected() > 0;
        Ok(removed)
    }
}
