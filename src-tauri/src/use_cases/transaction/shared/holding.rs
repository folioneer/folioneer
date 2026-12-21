//! Whether an account holds an asset today, as every family checks before it records.

use crate::context::account::{AccountError, AccountServiceContract};

/// Whether the account holds the asset today: a quantity above zero. A closed position
/// keeps its holding at zero, and is not held.
pub async fn holds(
    account_service: &dyn AccountServiceContract,
    account_id: &str,
    asset_id: &str,
) -> Result<bool, AccountError> {
    Ok(account_service
        .get_holding_by_account_asset(account_id, asset_id)
        .await?
        .is_some_and(|holding| holding.is_active()))
}
