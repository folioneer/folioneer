//! What the transaction theme's use cases share: the cash line a recording needs, the refusal told
//! to whoever asked.

/// The account a cash-affecting recording needs (CSH-010).
mod cash_line;
/// A dividend's rate as a correction or a draft gives it (DIV-022A).
mod dividend_rate;
/// What refuses a draft checked as it is entered (TRX-062).
mod draft_error;
/// Cash Asset seeding helper (CSH-010).
mod ensure_cash_asset;
/// The fraction sent with a split, free shares or a share exchange (FRA-024), read by
/// `holding_transaction` and `share_exchange`.
pub mod fraction_part;
/// What a dividend and free shares both check of the asset they name (DIV-011, FSD-011).
mod held_asset;
/// Whether an account holds an asset today.
mod holding;
/// What a recording by name recorded.
mod recorded;
/// A refusal told to whoever asked (CLI-021, AGT-044).
mod refusal;
/// What a sale and a Fraction both check of their asset (SEL-037).
mod sellable_asset;
/// A preview as it is told (AGT-072).
mod told;

pub use cash_line::{ensure_account, ensure_cash_for, seed_cash_for};
pub(crate) use dividend_rate::{ensure_corrected_dividend_rate, ensure_rate_for};
pub use draft_error::{TransactionDraftError, TransactionDraftTask};
pub use ensure_cash_asset::ensure_cash_asset;
pub(crate) use held_asset::{ensure_held_asset, HeldAsset};
pub(crate) use holding::holds;
pub use recorded::Recorded;
pub(crate) use refusal::not_recorded;
pub use refusal::{code_of, refusal_from_account, refusal_from_lookup, Refusal};
pub(crate) use sellable_asset::ensure_sellable;
pub use told::{account_as_of, told, AccountAsOf, HeldAsOf, Previewed};
