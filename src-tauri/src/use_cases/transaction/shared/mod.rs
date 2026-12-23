//! What the transaction theme's use cases share: the account and the asset found by name,
//! the cash line a recording needs, the refusal told to whoever asked.

/// A recording an agent named, marked as its own (AGT-049).
mod agent_mark;
/// The account a cash-affecting recording needs (CSH-010).
mod cash_line;
/// Cash Asset seeding helper (CSH-010).
mod ensure_cash_asset;
/// The fraction sent with a split, free shares or a share exchange (FRA-024), read by
/// `holding_transaction` and `share_exchange`.
pub mod fraction_part;
/// Whether an account holds an asset today.
mod holding;
/// The account and the asset named by what was typed (CLI-011).
mod name_lookup;
/// What a recording by name recorded.
mod recorded;
/// A refusal told to whoever asked (CLI-021, AGT-044).
mod refusal;
/// A preview as it is told (AGT-072).
mod told;

pub use agent_mark::marked_by_agent;
pub use cash_line::{ensure_account, ensure_cash_for, seed_cash_for};
pub use ensure_cash_asset::ensure_cash_asset;
pub use holding::holds;
pub use name_lookup::{
    find_account_by_name, find_asset_by_name, find_by_name, NameLookupError, NamedTarget,
};
pub use recorded::Recorded;
pub use refusal::{code_of, refusal_from_account, refusal_from_lookup, Refusal};
pub use told::{account_as_of, told, AccountAsOf, HeldAsOf, Previewed};
