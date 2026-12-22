use crate::context::account::AccountError;
use crate::context::profile::ProfileError;

/// What reading the profiles' figures fails with: the profiles' refusals and the accounts'.
#[derive(Debug, thiserror::Error, serde::Serialize, specta::Type)]
#[serde(untagged)]
pub enum ProfileOverviewError {
    /// A profile-context rejection.
    #[error(transparent)]
    Profile(#[from] ProfileError),
    /// An account-context rejection.
    #[error(transparent)]
    Account(#[from] AccountError),
}

#[cfg(test)]
#[path = "error_tests.rs"]
mod tests;
