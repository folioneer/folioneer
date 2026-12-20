//! A preview as whoever asked is told it (AGT-072): the account on the evening of the date,
//! without the recording and with it.

use jiff::civil::Date;
use serde::Serialize;

use crate::context::account::{Account, AccountServiceContract, RecordingPreview, Transaction};
use crate::context::asset::AssetServiceContract;
use crate::core::logger::BACKEND;
use crate::shared::domain::quantity::non_cash_quantity_text;

/// An asset an account holds on an evening, as a preview tells it (AGT-072).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HeldAsOf {
    /// The asset's reference.
    pub asset: String,
    /// The asset's name, which tells apart two assets sharing a reference (CLI-041).
    pub name: String,
    /// The quantity held, as decimal text.
    pub quantity: String,
    /// The average price, in the account's currency (micro-units).
    pub average_price: i64,
}

/// An account on the evening of a date: what it holds and its cash (AGT-072).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AccountAsOf {
    /// Each asset it holds then, by reference.
    pub holdings: Vec<HeldAsOf>,
    /// Its cash, in the account's currency (micro-units).
    pub cash: i64,
}

/// What a recording would do, nothing written (AGT-072).
#[derive(Debug, Clone)]
pub struct Previewed {
    /// The transaction as it would be recorded.
    pub transaction: Transaction,
    /// The account's name.
    pub account_name: String,
    /// The account's currency.
    pub currency: String,
    /// The recording's date.
    pub date: Date,
    /// The account on the evening of that date without the recording.
    pub before: AccountAsOf,
    /// The account on the evening of that date with it.
    pub after: AccountAsOf,
}

/// AGT-072 — the account `transactions` make on the evening of `date`: each asset held,
/// by reference, and the cash.
pub async fn account_as_of(
    account_service: &dyn AccountServiceContract,
    asset_service: &dyn AssetServiceContract,
    account_id: &str,
    transactions: &[Transaction],
    date: Date,
) -> AccountAsOf {
    let mut assets: Vec<&str> = transactions.iter().map(|tx| tx.asset_id.as_str()).collect();
    assets.sort_unstable();
    assets.dedup();
    let mut holdings = Vec::new();
    // The cash moves with every transaction that brings or takes it, not only those on
    // the cash line: an account of opening balances alone has none there (DEBT-135).
    let cash = Account::cash_balance_as_of(transactions, date);
    // CBM-032 — the figures follow the account's method; a preview the method cannot be
    // read for shows the weighted average's, as it shows an asset it cannot read by its id.
    let method = match account_service.cost_basis_method(account_id).await {
        Ok(method) => method,
        Err(error) => {
            tracing::error!(target: BACKEND, account_id = %account_id, err = ?error, "preview: the account's method could not be read");
            Default::default()
        }
    };
    for asset_id in assets {
        if crate::core::cash::is_cash_asset(asset_id) {
            continue;
        }
        let snapshot = Account::holding_snapshot_as_of(transactions, asset_id, date, method);
        if snapshot.quantity == 0 {
            continue;
        }
        let (reference, name) = match asset_service.get_asset_by_id(asset_id).await {
            Ok(Some(asset)) => (asset.reference, asset.name),
            Ok(None) => (asset_id.to_string(), String::new()),
            Err(error) => {
                tracing::error!(target: BACKEND, asset_id = %asset_id, err = ?error, "preview: the asset could not be read");
                (asset_id.to_string(), String::new())
            }
        };
        holdings.push(HeldAsOf {
            asset: reference,
            name,
            quantity: non_cash_quantity_text(snapshot.quantity),
            average_price: snapshot.average_price,
        });
    }
    holdings.sort_by(|a, b| a.asset.cmp(&b.asset));
    AccountAsOf { holdings, cash }
}

/// AGT-072 — a preview as the agent is told it: the account without the recording and
/// with it, on the evening of `date`.
pub async fn told(
    account_service: &dyn AccountServiceContract,
    asset_service: &dyn AssetServiceContract,
    previewed: RecordingPreview,
    account_name: String,
    currency: String,
    date: Date,
) -> Previewed {
    let account_id = previewed.transaction.account_id.clone();
    Previewed {
        transaction: previewed.transaction,
        account_name,
        currency,
        before: account_as_of(
            account_service,
            asset_service,
            &account_id,
            &previewed.before,
            date,
        )
        .await,
        after: account_as_of(
            account_service,
            asset_service,
            &account_id,
            &previewed.after,
            date,
        )
        .await,
        date,
    }
}
