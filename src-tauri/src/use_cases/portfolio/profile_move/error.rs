use crate::context::account::AccountError;
use crate::context::profile::ProfileError;

/// What moving an account to another profile fails with: the profiles' refusals and the accounts'.
#[derive(Debug, thiserror::Error, serde::Serialize, specta::Type)]
#[serde(untagged)]
pub enum ProfileMoveError {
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
