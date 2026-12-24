//! The rate a transaction is recorded at, checked against its asset's and its account's
//! currencies (TRX-014, TRX-015, DIV-022A).

use crate::context::account::{AccountError, AccountService, TransactionType, RATE_OF_ONE};
use crate::context::asset::AssetServiceContract;
use crate::core::logger::BACKEND;

/// TRX-014 / TRX-015 — the rate a transaction of `asset_id` in `account_id` is recorded at,
/// from the one `given`. An account or an asset that is not there is not this check's to
/// refuse.
pub async fn exchange_rate_for(
    account_service: &AccountService,
    asset_service: &dyn AssetServiceContract,
    account_id: &str,
    asset_id: &str,
    given: Option<i64>,
) -> Result<i64, AccountError> {
    let account = account_service.get_by_id(account_id).await?;
    let asset = asset_service
        .get_asset_by_id(asset_id)
        .await
        .map_err(|e| {
            tracing::error!(target: BACKEND, account_id = %account_id, asset_id = %asset_id, err = ?e, "exchange rate: get_asset_by_id failed");
            AccountError::DatabaseError
        })?;
    match (account, asset) {
        (Some(account), Some(asset)) => account.exchange_rate_for(&asset.currency, given),
        _ => Ok(given.unwrap_or(RATE_OF_ONE)),
    }
}

/// The rate a correction of `transaction_id` takes: the one `given`, else the recorded one.
/// An opening balance's and a dividend's are checked as recording them would be (TRX-051,
/// DIV-040).
pub async fn corrected_exchange_rate(
    account_service: &AccountService,
    asset_service: &dyn AssetServiceContract,
    transaction_id: &str,
    given: Option<i64>,
) -> Result<i64, AccountError> {
    let Some(stored) = account_service
        .get_transaction_by_id(transaction_id)
        .await?
    else {
        return Ok(given.unwrap_or(RATE_OF_ONE));
    };
    let given = given.or(stored.rate_kept());
    if !matches!(
        stored.transaction_type,
        TransactionType::OpeningBalance | TransactionType::Dividend
    ) {
        return Ok(given.unwrap_or(stored.exchange_rate));
    }
    exchange_rate_for(
        account_service,
        asset_service,
        &stored.account_id,
        &stored.asset_id,
        given,
    )
    .await
}
