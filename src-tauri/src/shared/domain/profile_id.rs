//! The default profile's identifier: the profiles and the accounts that name them both use it.

/// PFL-011 — the default profile's identifier.
pub const DEFAULT_PROFILE_ID: &str = "default-profile";

/// `DEFAULT_PROFILE_ID`, owned.
pub fn default_profile_id() -> String {
    DEFAULT_PROFILE_ID.to_string()
}
