use std::result::Result as StdResult;
use std::sync::Arc;

use crate::context::account::domain::ProfileSource;
use crate::context::account::{AccountError, AccountService};
use crate::core::logger::BACKEND;
use crate::shared::domain::profile_id::{default_profile_id, DEFAULT_PROFILE_ID};

fn unread(error: anyhow::Error) -> AccountError {
    tracing::error!(target: BACKEND, err = ?error, "the profiles could not be read");
    AccountError::DatabaseError
}

impl AccountService {
    /// PFL — attaches where the profiles are read; the application always does. Without it,
    /// the default profile is the only one.
    pub fn with_profiles(mut self, source: Arc<dyn ProfileSource>) -> Self {
        self.profiles = Some(source);
        self
    }

    /// PFL-012 / PFL-014 / AGT-100 — the identifier of the profile in use, or the one the
    /// current work is scoped to.
    pub async fn profile_in_use(&self) -> StdResult<String, AccountError> {
        match &self.profiles {
            Some(profiles) => profiles.profile_in_use().await.map_err(unread),
            None => Ok(default_profile_id()),
        }
    }

    /// PFL-021 — the profile a new account goes into: `given`, or the profile in use; one
    /// that does not exist is rejected.
    pub async fn profile_for_new_account(
        &self,
        given: Option<String>,
    ) -> StdResult<String, AccountError> {
        let profile_id = match given {
            Some(profile_id) => profile_id,
            None => self.profile_in_use().await?,
        };
        let exists = match &self.profiles {
            Some(profiles) => profiles.profile_exists(&profile_id).await.map_err(unread)?,
            None => profile_id == DEFAULT_PROFILE_ID,
        };
        if exists {
            Ok(profile_id)
        } else {
            Err(AccountError::ProfileNotFound { profile_id })
        }
    }
}

#[cfg(test)]
#[path = "profile_access_tests.rs"]
mod tests;
