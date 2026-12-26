//! An account's details for the AI agent (AGT-043): what `api.rs` is to the window.

use jiff::civil::Date;

use super::{AccountDetailsResponse, AccountDetailsUseCase};
use crate::context::account::AccountError;

/// AGT-043 — the account's holdings and figures now, or on the evening of `as_of`.
pub async fn read_account_details(
    uc: &AccountDetailsUseCase,
    account_id: &str,
    as_of: Option<Date>,
) -> Result<AccountDetailsResponse, AccountError> {
    uc.get_account_details(account_id, as_of).await
}
