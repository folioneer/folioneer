//! Reading by what a person named, and writing nothing. The transactions of the account
//! named (AGT-070): the rows a filter keeps of the account journal the window reads
//! (TXL-060), oldest first and one page at a time, each with the reference of its asset and
//! the mark of the agent session that recorded it. The lots of the holding named (AGT-076).

use crate::shared::domain::iso_date::stored_date;
use jiff::civil::Date;
use std::collections::HashMap;
use std::sync::Arc;

use crate::context::account::{
    AccountService, AgentRecording, HoldingLots, JournalFilter, ReturnOfCapitalFigures,
    TransactionType, TransactionView,
};
use crate::context::asset::AssetServiceContract;
use crate::core::BACKEND;

use crate::use_cases::shared::name_lookup::{find_account_by_name, find_asset_by_name};
use crate::use_cases::transaction::shared::{refusal_from_lookup, Refusal};

/// AGT-070 — how many transactions one page of a listing holds.
pub const TRANSACTIONS_PER_PAGE: usize = 100;

/// Who recorded the transactions a listing keeps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecordedBy {
    /// The owner: a transaction with no mark on this computer (AGT-045).
    Owner,
    /// An agent, whatever its session.
    Agent,
    /// The agent session with this key.
    Session(String),
}

/// The transactions asked for, as typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransactionsAsked {
    /// The account's name as typed.
    pub account: String,
    /// Only the transactions of this asset, named as a recording names it.
    pub asset: Option<String>,
    /// Only the transactions from this date on.
    pub from: Option<String>,
    /// Only the transactions up to this date.
    pub to: Option<String>,
    /// Only the transactions of this kind.
    pub kind: Option<TransactionType>,
    /// Only the transactions this one recorded.
    pub recorded_by: Option<RecordedBy>,
    /// The page, from 1.
    pub page: usize,
}

/// One transaction of a listing.
#[derive(Debug, Clone)]
pub struct ListedTransaction {
    /// The transaction as a surface reads it.
    pub transaction: TransactionView,
    /// The reference of its asset; `None` for a transaction on the account's cash.
    pub asset_reference: Option<String>,
    /// The agent session that recorded it; `None` for one the owner typed (AGT-045).
    pub recorded_by: Option<AgentRecording>,
    /// ROC-050 — what the replay computes at a return of capital's place; `None` for any
    /// other type.
    pub return_of_capital: Option<ReturnOfCapitalFigures>,
}

/// One page of the transactions of an account.
#[derive(Debug, Clone)]
pub struct ListedTransactions {
    /// The account's name as stored.
    pub account_name: String,
    /// The account's currency.
    pub currency: String,
    /// How many transactions the filter keeps, over every page.
    pub total: usize,
    /// The page given, from 1.
    pub page: usize,
    /// How many pages the filter's transactions make.
    pub pages: usize,
    /// The transactions of the page, oldest first.
    pub transactions: Vec<ListedTransaction>,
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

/// Lists the transactions and the lots of what a person named.
pub struct ListingUseCase {
    account_service: Arc<AccountService>,
    asset_service: Arc<dyn AssetServiceContract>,
}

impl ListingUseCase {
    /// Creates a new ListingUseCase.
    pub fn new(
        account_service: Arc<AccountService>,
        asset_service: Arc<dyn AssetServiceContract>,
    ) -> Self {
        Self {
            account_service,
            asset_service,
        }
    }

    /// AGT-076 — the lots of the account named's holding of the asset named (CBM-034),
    /// refused as a listing refuses a name it cannot read (AGT-070).
    pub async fn lots_named(&self, account: &str, asset: &str) -> Result<NamedLots, Refusal> {
        let account = find_account_by_name(&self.account_service, account)
            .await
            .map_err(|error| refusal_from_lookup(&error))?;
        let asset = find_asset_by_name(&*self.asset_service, asset)
            .await
            .map_err(|error| refusal_from_lookup(&error))?;
        let lots = self
            .account_service
            .holding_lots(&account.id, &asset.id)
            .await
            .map_err(|error| {
                tracing::error!(target: BACKEND, err = ?error, "lots_named: the lots could not be read");
                unreadable()
            })?;
        Ok(NamedLots {
            account_name: account.name,
            asset_reference: asset.reference,
            lots,
        })
    }

    /// AGT-070 — the transactions of the account named that the filter keeps, oldest first:
    /// the page asked for, with how many there are in all.
    pub async fn list_named(
        &self,
        asked: TransactionsAsked,
    ) -> Result<ListedTransactions, Refusal> {
        let from = bound(asked.from.as_deref(), "from")?;
        let to = bound(asked.to.as_deref(), "to")?;
        let account = find_account_by_name(&self.account_service, &asked.account)
            .await
            .map_err(|error| refusal_from_lookup(&error))?;
        let asset_id = match &asked.asset {
            None => None,
            Some(typed) => Some(
                find_asset_by_name(&*self.asset_service, typed)
                    .await
                    .map_err(|error| refusal_from_lookup(&error))?
                    .id,
            ),
        };
        let filter = JournalFilter {
            asset_id,
            transaction_type: asked.kind,
            ..JournalFilter::default()
        };
        let journal = self
            .account_service
            .get_account_journal(&account.id, &filter)
            .await
            .map_err(|error| {
                tracing::error!(target: BACKEND, err = ?error, "list_named: the journal could not be read");
                unreadable()
            })?;
        // Every asset but cash, archived ones too: a transaction on the account's cash has
        // no reference to give.
        let references: HashMap<String, String> = self
            .asset_service
            .get_non_cash_assets_by_name(true)
            .await
            .map_err(|error| {
                tracing::error!(target: BACKEND, err = ?error, "list_named: the assets could not be read");
                unreadable()
            })?
            .into_iter()
            .map(|asset| (asset.id, asset.reference))
            .collect();
        let kept: Vec<ListedTransaction> = journal
            .rows
            .into_iter()
            .filter(|row| {
                from.is_none_or(|from| row.transaction.date >= from)
                    && to.is_none_or(|to| row.transaction.date <= to)
                    && match (&asked.recorded_by, &row.recorded_by) {
                        (None, _) => true,
                        (Some(RecordedBy::Owner), mark) => mark.is_none(),
                        (Some(RecordedBy::Agent), mark) => mark.is_some(),
                        (Some(RecordedBy::Session(key)), mark) => {
                            mark.as_ref().is_some_and(|mark| &mark.session == key)
                        }
                    }
            })
            .map(|row| ListedTransaction {
                asset_reference: references.get(&row.transaction.asset_id).cloned(),
                transaction: row.transaction,
                recorded_by: row.recorded_by,
                return_of_capital: row.return_of_capital,
            })
            .collect();
        let total = kept.len();
        let page = asked.page.max(1);
        Ok(ListedTransactions {
            account_name: account.name,
            currency: account.currency,
            total,
            page,
            pages: total.div_ceil(TRANSACTIONS_PER_PAGE),
            transactions: kept
                .into_iter()
                .skip((page - 1).saturating_mul(TRANSACTIONS_PER_PAGE))
                .take(TRANSACTIONS_PER_PAGE)
                .collect(),
        })
    }
}

/// A bound of the dates listed, as the journal's dates are written; one that is no date is
/// refused, naming the argument.
fn bound(typed: Option<&str>, name: &str) -> Result<Option<Date>, Refusal> {
    let Some(typed) = typed else {
        return Ok(None);
    };
    stored_date(typed.trim()).map(Some).ok_or_else(|| Refusal {
        code: "InvalidDate".to_string(),
        message: format!("{name} is not a date written YYYY-MM-DD"),
    })
}

fn unreadable() -> Refusal {
    Refusal {
        code: "DatabaseError".to_string(),
        message: "the portfolio could not be read".to_string(),
    }
}
