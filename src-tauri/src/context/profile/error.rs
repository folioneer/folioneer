/// The profile context's errors; each serializes as `{ "code": "VariantName", ... }`.
#[derive(Debug, thiserror::Error, serde::Serialize, specta::Type, Clone, PartialEq, Eq)]
#[serde(tag = "code")]
pub enum ProfileError {
    /// PFL-020 — a profile's name is empty or whitespace-only.
    #[error("Profile name cannot be empty")]
    ProfileNameEmpty,
    /// PFL-020 / PFL-030 — another profile has this name (case-insensitive).
    #[error("Profile name already exists")]
    ProfileNameAlreadyExists,
    /// PFL-030 / PFL-031 / PFL-040 — no profile has this identifier.
    #[error("Profile not found: {profile_id}")]
    ProfileNotFound {
        /// The ID the caller asked for.
        profile_id: String,
    },
    /// PFL-040 — a profile that holds an account is not removed.
    #[error("The profile holds accounts")]
    ProfileNotEmpty,
    /// PFL-040 — nor one whose accounts are all archived.
    #[error("The profile holds archived accounts")]
    ProfileHoldsArchivedAccounts,
    /// PFL-011 / PFL-040 — the default profile is never removed.
    #[error("The default profile cannot be removed")]
    DefaultProfileKept,
    /// A repository failure; the cause is logged, never sent.
    #[error("An unexpected database error occurred")]
    DatabaseError,
}

#[cfg(test)]
#[path = "error_tests.rs"]
mod tests;
