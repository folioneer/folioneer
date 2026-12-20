//! The account a cash-affecting recording needs: there and not archived, its cash line seeded
//! (CSH-010).

use super::ensure_cash_asset;
use crate::context::account::{AccountError, AccountServiceContract};
use crate::context::asset::AssetServiceContract;
use crate::core::logger::BACKEND;

/// The account exists and is not archived, as `ensure_cash_for` requires it before seeding the cash line.
pub async fn ensure_account(
    account_service: &dyn AccountServiceContract,
    account_id: &str,
) -> Result<(), AccountError> {
    account_service
        .get_by_id(account_id)
        .await?
        .ok_or_else(|| AccountError::AccountNotFound {
            account_id: account_id.to_string(),
        })?
        .ensure_not_archived()
}

/// Loads the account, then ensures the system Cash Asset for its currency
/// exists (CSH-010, CSH-011, CSH-017). Idempotent: safe to call on every
/// cash-affecting command. Returns a typed `AccountError` so
/// callers can propagate via `?` and stay typed end-to-end.
///
/// Both error sources surface as `AccountError`:
/// - **In-account failures**: `AccountNotFound { account_id }` when the row
///   is missing, `DatabaseError` when the account-repo call fails.
/// - **Cross-BC asset-side failure** (`ensure_cash_asset` failure):
///   surfaced as `DatabaseError` after `tracing::error!` preserves the
///   asset-side diagnostic chain server-side.
pub async fn ensure_cash_for(
    account_service: &dyn AccountServiceContract,
    asset_service: &dyn AssetServiceContract,
    account_id: &str,
    op: &str,
) -> Result<(), AccountError> {
    ensure_account(account_service, account_id).await?;
    seed_cash_for(account_service, asset_service, account_id, op).await
}

/// `ensure_cash_for`, an archived account included.
pub async fn seed_cash_for(
    account_service: &dyn AccountServiceContract,
    asset_service: &dyn AssetServiceContract,
    account_id: &str,
    op: &str,
) -> Result<(), AccountError> {
    let account = account_service
        .get_by_id(account_id)
        .await?
        .ok_or_else(|| AccountError::AccountNotFound {
            account_id: account_id.to_string(),
        })?;
    ensure_cash_asset(asset_service, &account.currency)
        .await
        .map_err(|e| {
            tracing::error!(target: BACKEND, account_id = %account_id, op = %op, err = ?e, "ensure_cash_for: ensure_cash_asset failed");
            AccountError::DatabaseError
        })
}
