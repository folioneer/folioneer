//! A dividend's rate as a correction or a draft gives it (DIV-022A).

use crate::context::account::{AccountError, AccountService, TransactionType};
use crate::context::asset::AssetServiceContract;
use crate::core::logger::BACKEND;

/// DIV-022A — a corrected dividend's rate, checked against its asset's and its account's
/// currencies. A transaction that is not a dividend is not this check's.
pub async fn ensure_corrected_dividend_rate(
    account_service: &AccountService,
    asset_service: &dyn AssetServiceContract,
    transaction_id: &str,
    exchange_rate: i64,
) -> Result<(), AccountError> {
    let Some(stored) = account_service
        .get_transaction_by_id(transaction_id)
        .await?
    else {
        return Ok(());
    };
    if stored.transaction_type != TransactionType::Dividend {
        return Ok(());
    }
    ensure_rate_for(
        account_service,
        asset_service,
        &stored.account_id,
        &stored.asset_id,
        exchange_rate,
    )
    .await
}

/// DIV-022A — `exchange_rate` checked for a dividend of `asset_id` in `account_id`. An
/// account or an asset that is not there is not this check's to refuse.
pub async fn ensure_rate_for(
    account_service: &AccountService,
    asset_service: &dyn AssetServiceContract,
    account_id: &str,
    asset_id: &str,
    exchange_rate: i64,
) -> Result<(), AccountError> {
    let account = account_service.get_by_id(account_id).await?;
    let asset = asset_service
        .get_asset_by_id(asset_id)
        .await
        .map_err(|e| {
            tracing::error!(target: BACKEND, account_id = %account_id, asset_id = %asset_id, err = ?e, "dividend rate: get_asset_by_id failed");
            AccountError::DatabaseError
        })?;
    match (account, asset) {
        (Some(account), Some(asset)) => {
            account.ensure_dividend_rate(&asset.currency, exchange_rate)
        }
        _ => Ok(()),
    }
}
