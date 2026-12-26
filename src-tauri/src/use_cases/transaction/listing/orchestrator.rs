//! Reading the transactions of an account (AGT-070) and the lots of a holding (AGT-076), and
//! writing nothing: the rows a filter keeps of the account journal the window reads (TXL-060),
//! oldest first and one page at a time, each with the reference of its asset and the mark of
//! the agent session that recorded it.

use jiff::civil::Date;
use std::collections::HashMap;
use std::sync::Arc;

use crate::context::account::{
    AccountError, AccountService, AgentRecording, HoldingLots, JournalFilter,
    ReturnOfCapitalFigures, TransactionType, TransactionView,
};
use crate::context::asset::AssetServiceContract;
use crate::core::BACKEND;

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

/// The transactions a listing keeps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListingFilter {
    /// Only the transactions of this asset.
    pub asset_id: Option<String>,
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
pub struct TransactionPage {
    /// How many transactions the filter keeps, over every page.
    pub total: usize,
    /// The page given, from 1.
    pub page: usize,
    /// How many pages the filter's transactions make.
    pub pages: usize,
    /// The transactions of the page, oldest first.
    pub transactions: Vec<ListedTransaction>,
}

/// Lists the transactions of an account and the lots of a holding.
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

    /// AGT-076 — the lots of the account's holding of the asset (CBM-034).
    pub async fn lots(
        &self,
        account_id: &str,
        asset_id: &str,
    ) -> Result<HoldingLots, AccountError> {
        self.account_service
            .holding_lots(account_id, asset_id)
            .await
            .inspect_err(|error| {
                tracing::error!(target: BACKEND, err = ?error, "lots: the lots could not be read");
            })
    }

    /// AGT-070 — the transactions of the account that the filter keeps, oldest first: the page
    /// asked for, with how many there are in all.
    pub async fn transactions(
        &self,
        account_id: &str,
        asked: ListingFilter,
    ) -> Result<TransactionPage, AccountError> {
        let filter = JournalFilter {
            asset_id: asked.asset_id,
            transaction_type: asked.kind,
            ..JournalFilter::default()
        };
        let journal = self
            .account_service
            .get_account_journal(account_id, &filter)
            .await
            .inspect_err(|error| {
                tracing::error!(target: BACKEND, err = ?error, "transactions: the journal could not be read");
            })?;
        // Every asset but cash, archived ones too: a transaction on the account's cash has
        // no reference to give.
        let references: HashMap<String, String> = self
            .asset_service
            .get_non_cash_assets_by_name(true)
            .await
            .map_err(|error| {
                tracing::error!(target: BACKEND, err = ?error, "transactions: the assets could not be read");
                AccountError::DatabaseError
            })?
            .into_iter()
            .map(|asset| (asset.id, asset.reference))
            .collect();
        let kept: Vec<ListedTransaction> = journal
            .rows
            .into_iter()
            .filter(|row| {
                asked.from.is_none_or(|from| row.transaction.date >= from)
                    && asked.to.is_none_or(|to| row.transaction.date <= to)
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
        Ok(TransactionPage {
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
