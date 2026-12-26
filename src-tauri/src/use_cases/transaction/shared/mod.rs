//! What the transaction theme's use cases share: the cash line a recording needs, the refusal told
//! to whoever asked.

/// The account a cash-affecting recording needs (CSH-010).
mod cash_line;
/// What refuses a draft checked as it is entered (TRX-062).
mod draft_error;
/// Cash Asset seeding helper (CSH-010).
mod ensure_cash_asset;
/// The rate a transaction is recorded at (TRX-014, TRX-015), and the currency of what an asset
/// pays (DIV-029).
mod exchange_rate;
/// Every figure as decimal text, and a figure read from it (AGT-014, CLI-021).
mod figures_as_text;
/// The fraction sent with a split, free shares or a share exchange (FRA-024), read by
/// `split` and `share_exchange`.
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
/// The size of a split, as a ratio or a factor (SPL-061).
mod split_size;
/// A preview as it is told (AGT-072).
mod told;

pub use cash_line::{ensure_account, ensure_cash_for, seed_cash_for};
pub use draft_error::{TransactionDraftError, TransactionDraftTask};
pub use ensure_cash_asset::ensure_cash_asset;
pub(crate) use exchange_rate::{
    corrected_exchange_rate, corrected_paid_in, exchange_rate_for, opening_exchange_rate, paid_in,
};
pub use figures_as_text::{decimal, decimal_to_micro, figures_as_text, WHOLE_NUMBERS};
pub(crate) use held_asset::{ensure_held_asset, HeldAsset};
pub(crate) use holding::holds;
pub use recorded::Recorded;
pub(crate) use refusal::not_recorded;
pub use refusal::{
    code_of, refusal_from_account, refusal_from_asset, refusal_from_asset_read,
    refusal_from_lookup, Refusal,
};
pub(crate) use sellable_asset::ensure_sellable;
pub use split_size::SplitSize;
pub(crate) use split_size::{rounded, MICRO_WIDE};
pub use told::{account_as_of, told, AccountAsOf, HeldAsOf, Previewed};
