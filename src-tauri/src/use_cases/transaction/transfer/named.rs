//! The accounts and the asset a transfer names (AGT-065A, AGT-065E), each found as a recording
//! finds its own (CLI-011), refused as it is.

use crate::context::account::{Account, AccountService};
use crate::context::asset::AssetServiceContract;
use crate::use_cases::shared::name_lookup::{find_account_by_name, find_by_name, NamedTarget};
use crate::use_cases::transaction::shared::{refusal_from_lookup, Refusal};

/// AGT-065E — the sending and the receiving account a cash transfer names.
pub async fn find_accounts_by_name(
    accounts: &AccountService,
    from: &str,
    to: &str,
) -> Result<(Account, Account), Refusal> {
    let sending = find_account_by_name(accounts, from)
        .await
        .map_err(|error| refusal_from_lookup(&error))?;
    let receiving = find_account_by_name(accounts, to)
        .await
        .map_err(|error| refusal_from_lookup(&error))?;
    Ok((sending, receiving))
}

/// AGT-065A — the sending account, the receiving account and the asset a transfer names.
pub async fn find_transfer_by_name(
    accounts: &AccountService,
    assets: &dyn AssetServiceContract,
    from: &str,
    to: &str,
    asset: &str,
) -> Result<(NamedTarget, NamedTarget), Refusal> {
    let sending = find_by_name(accounts, assets, from, asset)
        .await
        .map_err(|error| refusal_from_lookup(&error))?;
    let receiving = find_account_by_name(accounts, to)
        .await
        .map_err(|error| refusal_from_lookup(&error))?;
    let receiving = NamedTarget {
        account_id: receiving.id,
        account_name: receiving.name,
        currency: receiving.currency,
        asset_id: sending.asset_id.clone(),
        asset_reference: sending.asset_reference.clone(),
    };
    Ok((sending, receiving))
}
