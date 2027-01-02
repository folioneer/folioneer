//! The two reads for the AI agent, the account and the asset by their names (AGT-070, AGT-076),
//! refused as a recording refuses a name it cannot read (AGT-044B).

use jiff::civil::Date;

use super::{ListingFilter, ListingUseCase, RecordedBy, TransactionPage};
use crate::context::account::{HoldingLots, TransactionType};
use crate::use_cases::shared::by_name::ByName;
use crate::use_cases::transaction::shared::Refusal;

/// The transactions asked for, as typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransactionsAsked {
    /// The account's name as typed.
    pub account: String,
    /// Only the transactions of this asset, named as a recording names it.
    pub asset: Option<String>,
    /// Only the transactions from this date on.
    pub from: Option<Date>,
    /// Only the transactions up to this date.
    pub to: Option<Date>,
    /// Only the transactions of this kind.
    pub kind: Option<TransactionType>,
    /// Only the transactions this one recorded.
    pub recorded_by: Option<RecordedBy>,
    /// The page, from 1.
    pub page: usize,
}

/// The transactions of the account named, one page of them.
#[derive(Debug, Clone)]
pub struct ListedTransactions {
    /// The account's name as stored.
    pub account_name: String,
    /// The account's currency.
    pub currency: String,
    /// The page asked for.
    pub page: TransactionPage,
}

/// AGT-076 — the lots of the holding named, with the names it was asked by.
#[derive(Debug, Clone)]
pub struct NamedLots {
    /// The account's name as stored.
    pub account_name: String,
    /// The asset's reference.
    pub asset_reference: String,
    /// The account's method and the holding's lots (CBM-034).
    pub lots: HoldingLots,
}

/// AGT-076 — the lots of the account named's holding of the asset named (CBM-034).
pub async fn list_named_lots(
    by_name: &ByName,
    uc: &ListingUseCase,
    account: &str,
    asset: &str,
) -> Result<NamedLots, Refusal> {
    let found = by_name.holding_named(account, asset).await?;
    let lots = uc
        .lots(&found.account_id, &found.asset_id)
        .await
        .map_err(|_| unreadable())?;
    Ok(NamedLots {
        account_name: found.account_name,
        asset_reference: found.asset_reference,
        lots,
    })
}

/// AGT-070 — the transactions of the account named that the filter keeps.
pub async fn list_named_transactions(
    by_name: &ByName,
    uc: &ListingUseCase,
    asked: TransactionsAsked,
) -> Result<ListedTransactions, Refusal> {
    let (account_id, account_name, currency, asset_id) = match &asked.asset {
        None => {
            let account = by_name.account_named(&asked.account).await?;
            (account.id, account.name, account.currency, None)
        }
        Some(asset) => {
            let found = by_name.holding_named(&asked.account, asset).await?;
            (
                found.account_id,
                found.account_name,
                found.currency,
                Some(found.asset_id),
            )
        }
    };
    let filter = ListingFilter {
        asset_id,
        from: asked.from,
        to: asked.to,
        kind: asked.kind,
        recorded_by: asked.recorded_by,
        page: asked.page,
    };
    let page = uc
        .transactions(&account_id, filter)
        .await
        .map_err(|_| unreadable())?;
    Ok(ListedTransactions {
        account_name,
        currency,
        page,
    })
}

fn unreadable() -> Refusal {
    Refusal {
        code: "DatabaseError".to_string(),
        message: "the portfolio could not be read".to_string(),
    }
}
