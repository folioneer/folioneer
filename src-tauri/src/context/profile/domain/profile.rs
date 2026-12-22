//! PFL — a profile: a set of accounts the owner follows apart from the others.

use anyhow::Result;
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use specta::Type;
use uuid::Uuid;

use crate::context::profile::error::ProfileError;
use crate::shared::domain::profile_id::DEFAULT_PROFILE_ID;

/// PFL — a set of accounts, named or, for the default profile, not yet named.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct Profile {
    /// Its identifier; the default profile's is `DEFAULT_PROFILE_ID` (PFL-011).
    pub id: String,
    /// The name the owner gave it; none for the default profile until named (PFL-011).
    pub name: Option<String>,
}

impl Profile {
    /// PFL-020 — a new profile with a trimmed name; an empty one is refused.
    pub fn new(name: &str) -> Result<Self, ProfileError> {
        Ok(Self {
            id: Uuid::new_v4().to_string(),
            name: Some(Self::checked_name(name)?),
        })
    }

    /// A profile read back from storage, as it was stored.
    pub fn restore(id: String, name: Option<String>) -> Self {
        Self { id, name }
    }

    /// PFL-030 — this profile under a new name, trimmed; an empty one is refused.
    pub fn renamed(self, name: &str) -> Result<Self, ProfileError> {
        Ok(Self {
            name: Some(Self::checked_name(name)?),
            ..self
        })
    }

    /// PFL-020 / PFL-030 — a name trimmed, refused when empty.
    pub fn checked_name(name: &str) -> Result<String, ProfileError> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(ProfileError::ProfileNameEmpty);
        }
        Ok(trimmed.to_string())
    }

    /// PFL-011 — whether this is the default profile.
    pub fn is_default(&self) -> bool {
        self.id == DEFAULT_PROFILE_ID
    }
}

/// PFL-023 — a profile with the number of its accounts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct ProfileSummary {
    /// The profile.
    pub profile: Profile,
    /// How many accounts belong to it, archived ones left out (ACC-064).
    pub account_count: u32,
    /// How many of its accounts are archived: they keep it from being removed.
    pub archived_account_count: u32,
    /// PFL-040 — whether it may be removed: it holds no account, archived or not, and is not the default one.
    pub removable: bool,
}

impl ProfileSummary {
    /// PFL-023 / PFL-040 — a profile with its account count, and whether it may be removed.
    pub fn new(profile: Profile, account_count: u32, archived_account_count: u32) -> Self {
        let removable = account_count == 0 && archived_account_count == 0 && !profile.is_default();
        Self {
            profile,
            account_count,
            archived_account_count,
            removable,
        }
    }
}

/// PFL-023 — the profiles, with the profile in use (PFL-012).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct ProfileList {
    /// Every profile, the default one first.
    pub profiles: Vec<ProfileSummary>,
    /// The identifier of the profile in use, the default profile's when it is gone (PFL-014).
    pub in_use: String,
}

/// PFL — where profiles are kept.
#[cfg_attr(test, mockall::automock)]
#[async_trait]
pub trait ProfileRepository: Send + Sync {
    /// PFL-023 — every profile with its account count, the default one included.
    async fn list(&self) -> Result<Vec<ProfileSummary>>;
    /// The profile with this identifier, if any.
    async fn get(&self, id: &str) -> Result<Option<Profile>>;
    /// PFL-020 / PFL-030 — whether another profile than `except_id` has this name, case
    /// ignored.
    async fn name_taken(&self, name: &str, except_id: Option<String>) -> Result<bool>;
    /// PFL-020 / PFL-030 — creates or renames `profile`.
    async fn save(&self, profile: &Profile) -> Result<()>;
    /// PFL-040 — removes the profile when it holds no account, archived or not, and is not the default one, in
    /// one statement; whether it was removed.
    async fn delete_if_empty(&self, id: &str) -> Result<bool>;
    /// PFL-012 / PFL-014 — the profile in use: the default profile until another is chosen,
    /// or when the chosen one no longer exists.
    async fn in_use(&self) -> Result<String>;
    /// PFL-032 — makes `id` the profile in use.
    async fn set_in_use(&self, id: &str) -> Result<()>;
}

#[cfg(test)]
#[path = "profile_tests.rs"]
mod tests;
