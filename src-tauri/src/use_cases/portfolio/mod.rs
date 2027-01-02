//! The portfolio theme: the use cases that create, read, archive and delete the accounts, the
//! assets and the profiles, and what they share.

/// Account Creation: seeds the per-currency Cash Asset + the account's 0-balance Cash Holding at creation (ACC-025, CSH-010/012).
pub mod account_creation;
/// Account Deletion: what it takes, what keeps it from being done (ACC-020), and the deletion itself.
pub mod account_deletion;
/// Account Details: cross-context read of holdings + asset metadata (ACD feature),
/// live or reconstructed as of a past date.
pub mod account_details;
/// Account Summary: per-account global value for the Accounts list (ACC-021).
pub mod account_summary;
/// Archive asset: guards archiving against active holdings across bounded contexts (OQ-6).
pub mod archive_asset;
/// Asset list: each asset's last price and the quantity the accounts hold (AST-045).
pub mod asset_list;
/// First steps: which of a new portfolio's steps are done, read as it stands (FST).
pub mod first_steps;
/// The profile in use chosen or removed, the AI agents then disconnected (PFL-032, AGT-100D).
pub mod profile_in_use;
/// An account moved into another profile, checked against the profiles (PFL-031).
pub mod profile_move;
/// Every profile with its own figures, never added across profiles (PFL-055).
pub mod profile_overview;
/// What the theme's use cases share.
pub mod shared;
/// Update asset: an asset that has a transaction keeps its currency (AST-042).
pub mod update_asset;
