//! The rate a transaction is recorded at, checked against its asset's and its account's
//! currencies (TRX-014, TRX-015, DIV-022A).

use crate::context::account::{
    Account, AccountError, AccountService, AmountPaid, CorrectedRate, PaidIn, Transaction,
    RATE_OF_ONE,
};
use crate::context::asset::AssetServiceContract;
use crate::core::logger::BACKEND;

/// TRX-014 / TRX-015 — the rate a transaction of `asset_id` in `account_id` is recorded at,
/// from the one `given`. An account or an asset that is not there is not this check's to
/// refuse.
pub(crate) async fn exchange_rate_for(
    account_service: &AccountService,
    asset_service: &dyn AssetServiceContract,
    account_id: &str,
    asset_id: &str,
    given: Option<i64>,
) -> Result<i64, AccountError> {
    match currencies_of(account_service, asset_service, account_id, asset_id).await? {
        Some((account, asset_currency)) => account.exchange_rate_for(&asset_currency, given),
        None => Ok(given.unwrap_or(RATE_OF_ONE)),
    }
}

/// DIV-029 / ROC-010 — the currency and the rate `paid`, by `asset_id` to `account_id`, is
/// recorded with. An account or an asset that is not there is not this check's to refuse: the
/// amount is then taken as it is given.
pub(crate) async fn paid_in(
    account_service: &AccountService,
    asset_service: &dyn AssetServiceContract,
    account_id: &str,
    asset_id: &str,
    paid: &AmountPaid,
) -> Result<PaidIn, AccountError> {
    match currencies_of(account_service, asset_service, account_id, asset_id).await? {
        Some((account, asset_currency)) => account.paid_in(&asset_currency, paid),
        None => Ok(PaidIn::unchecked(paid)),
    }
}

/// DIV-040 / ROC-030 — the currency and the rate a correction of `stored`, a dividend or a
/// return of capital, is made with: what `paid` leaves out completed from what is recorded,
/// then checked as recording it would be.
pub(crate) async fn corrected_paid_in(
    account_service: &AccountService,
    asset_service: &dyn AssetServiceContract,
    stored: &Transaction,
    paid: AmountPaid,
) -> Result<PaidIn, AccountError> {
    let (account_id, asset_id) = (&stored.account_id, &stored.asset_id);
    // A stored transaction's account and asset are always there: one without is a portfolio
    // that cannot be read as written.
    let (account, asset_currency) =
        currencies_of(account_service, asset_service, account_id, asset_id)
            .await?
            .ok_or_else(|| {
                tracing::error!(target: BACKEND, transaction = %stored.id, "correcting a payment: its account or its asset is missing");
                AccountError::DatabaseError
            })?;
    account.paid_in(
        &asset_currency,
        &stored.payment_completed(paid, &account.currency),
    )
}

/// The account, and the currency of the asset; `None` when either is not there.
async fn currencies_of(
    account_service: &AccountService,
    asset_service: &dyn AssetServiceContract,
    account_id: &str,
    asset_id: &str,
) -> Result<Option<(Account, String)>, AccountError> {
    let account = account_service.get_by_id(account_id).await?;
    let asset = asset_service
        .get_asset_by_id(asset_id)
        .await
        .map_err(|e| {
            tracing::error!(target: BACKEND, account_id = %account_id, asset_id = %asset_id, err = ?e, "exchange rate: get_asset_by_id failed");
            AccountError::DatabaseError
        })?;
    Ok(account.zip(asset.map(|asset| asset.currency)))
}

/// TRX-066 — the rate an opening balance of `figures`, its quantity and its total cost, is
/// recorded or corrected at: one not given is refused before the figures, one refused comes
/// after them.
pub(crate) async fn opening_exchange_rate(
    account_service: &AccountService,
    asset_service: &dyn AssetServiceContract,
    account_id: &str,
    asset_id: &str,
    figures: (i64, i64),
    given: Option<i64>,
) -> Result<i64, AccountError> {
    let rate = exchange_rate_for(account_service, asset_service, account_id, asset_id, given).await;
    if let Err(missing @ AccountError::ExchangeRateMissing { .. }) = rate {
        return Err(missing);
    }
    let (quantity, total_cost) = figures;
    let entered = given.unwrap_or(RATE_OF_ONE);
    Account::ensure_opening_figures(asset_id, quantity, total_cost, entered)?;
    rate
}

/// The rate a correction of `transaction_id` takes, from the figures it is corrected to — its
/// quantity, its total and the rate given: that rate, else the recorded one. It is checked as recording it would be (TRX-051), but a
/// purchase and a sale keep the recorded one, whatever it is (TRX-014).
pub(crate) async fn corrected_exchange_rate(
    account_service: &AccountService,
    asset_service: &dyn AssetServiceContract,
    transaction_id: &str,
    (quantity, total, given): (i64, Option<i64>, Option<i64>),
) -> Result<i64, AccountError> {
    let Some(stored) = account_service
        .get_transaction_by_id(transaction_id)
        .await?
    else {
        return Ok(given.unwrap_or(RATE_OF_ONE));
    };
    let (account_id, asset_id) = (&stored.account_id, &stored.asset_id);
    match stored.corrected_rate(given) {
        CorrectedRate::Kept(rate) => Ok(rate),
        CorrectedRate::Checked(rate) => {
            exchange_rate_for(account_service, asset_service, account_id, asset_id, rate).await
        }
        CorrectedRate::CheckedAfterFigures(rate) => {
            let figures = (quantity, total.unwrap_or(stored.total_amount));
            opening_exchange_rate(
                account_service,
                asset_service,
                account_id,
                asset_id,
                figures,
                rate,
            )
            .await
        }
    }
}
