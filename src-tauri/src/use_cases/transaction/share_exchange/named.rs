//! The account and the two assets a share exchange names (AGT-065B), each found as a recording
//! finds its own (CLI-011), refused as it is.

use crate::context::account::AccountService;
use crate::context::asset::AssetServiceContract;
use crate::use_cases::shared::name_lookup::{find_by_name, NamedTarget};
use crate::use_cases::transaction::shared::{refusal_from_lookup, Refusal};

/// AGT-065B — the account with the asset given, and with the asset received.
pub async fn find_share_exchange_by_name(
    accounts: &AccountService,
    assets: &dyn AssetServiceContract,
    account: &str,
    given: &str,
    received: &str,
) -> Result<(NamedTarget, NamedTarget), Refusal> {
    let given = find_by_name(accounts, assets, account, given)
        .await
        .map_err(|error| refusal_from_lookup(&error))?;
    let received = find_by_name(accounts, assets, account, received)
        .await
        .map_err(|error| refusal_from_lookup(&error))?;
    Ok((given, received))
}
