/// PFL — where the account context reads the profiles, which another context keeps.
#[cfg_attr(test, mockall::automock)]
#[async_trait::async_trait]
pub trait ProfileSource: Send + Sync {
    /// PFL-012 / PFL-014 / AGT-100 — the identifier of the profile in use, or the one the
    /// current work is scoped to.
    async fn profile_in_use(&self) -> anyhow::Result<String>;
    /// PFL-051C — whether the current work reaches every profile.
    fn reaches_every_profile(&self) -> bool;
    /// PFL-021 — whether a profile has this identifier.
    async fn profile_exists(&self, profile_id: &str) -> anyhow::Result<bool>;
}
