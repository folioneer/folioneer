//! What is read of the accounts, their holdings and their transactions.

use super::AccountService;
use crate::context::account::domain::{
    Account, AccountJournal, AgentRecording, CostBasisMethod, Holding, HoldingLot, HoldingSnapshot,
    JournalFilter, Transaction, TransactionType,
};
use crate::context::account::error::AccountError;
use crate::core::logger::BACKEND;
use crate::shared::domain::name::order_of;
use jiff::civil::Date;
use std::collections::HashMap;

/// CBM-034 — a holding's lots and the method they follow.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, specta::Type)]
pub struct HoldingLots {
    /// The account's cost basis method; no lot under the weighted average.
    pub method: CostBasisMethod,
    /// Every lot, oldest first, those taken whole included.
    pub lots: Vec<HoldingLot>,
}

impl AccountService {
    /// CLI-018 / PFL-051 — the accounts of the profile in use, ordered by name.
    pub async fn get_all_by_name(&self) -> Result<Vec<Account>, AccountError> {
        let mut accounts = self.accounts_in_use().await?;
        accounts.sort_by_cached_key(|account| order_of(&account.name));
        Ok(accounts)
    }

    /// CBM-034 — the lots of the account's holding of `asset_id`, with the account's method;
    /// none under the weighted average. An unknown account is rejected.
    pub async fn holding_lots(
        &self,
        account_id: &str,
        asset_id: &str,
    ) -> Result<HoldingLots, AccountError> {
        let account = self.loaded(account_id).await?;
        Ok(HoldingLots {
            method: account.cost_basis_method,
            lots: account.lots_of(asset_id),
        })
    }

    /// Retrieves all holdings for a given account (ACD-022, B24).
    pub async fn get_holdings_for_account(
        &self,
        account_id: &str,
    ) -> Result<Vec<Holding>, AccountError> {
        if !self.reaches(account_id).await? {
            return Ok(Vec::new());
        }
        self.holding_repo.get_by_account(account_id).await.map_err(|e| {
            tracing::error!(target: BACKEND, account_id = %account_id, err = ?e, "get_holdings_for_account: repository failure");
            AccountError::DatabaseError
        })
    }

    /// Retrieves a single holding by account/asset pair, or None (B19).
    pub async fn get_holding_by_account_asset(
        &self,
        account_id: &str,
        asset_id: &str,
    ) -> Result<Option<Holding>, AccountError> {
        if !self.reaches(account_id).await? {
            return Ok(None);
        }
        self.holding_repo
            .get_by_account_asset(account_id, asset_id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, account_id = %account_id, asset_id = %asset_id, err = ?e, "get_holding_by_account_asset: repository failure");
                AccountError::DatabaseError
            })
    }

    /// Retrieves all transactions for an account/asset pair in chronological order (TRX-036).
    pub async fn get_transactions(
        &self,
        account_id: &str,
        asset_id: &str,
    ) -> Result<Vec<Transaction>, AccountError> {
        if !self.reaches(account_id).await? {
            return Ok(Vec::new());
        }
        self.transaction_repo
            .get_by_account_asset(account_id, asset_id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, account_id = %account_id, asset_id = %asset_id, err = ?e, "get_transactions: repository failure");
                AccountError::DatabaseError
            })
    }

    /// TDI-010 — Computes the (account, asset) holding's quantity and VWAP
    /// average cost as of `date` by replaying the pair's transactions dated on or
    /// before it. Unknown account/asset yields an empty snapshot (`0`/`0`).
    pub async fn holding_snapshot_as_of(
        &self,
        account_id: &str,
        asset_id: &str,
        date: Date,
    ) -> Result<HoldingSnapshot, AccountError> {
        // The cash line is moved by every asset's purchases, sales and dividends: its
        // balance needs the whole account, a holding only its own pair.
        let transactions = if crate::core::cash::is_cash_asset(asset_id) {
            self.get_all_transactions_for_account(account_id).await?
        } else {
            self.get_transactions(account_id, asset_id).await?
        };
        // CBM-032 — the figures follow the account's method.
        let method = self.cost_basis_method(account_id).await?;
        Ok(Account::holding_snapshot_as_of(
            &transactions,
            asset_id,
            date,
            method,
        ))
    }

    /// DIV-011 — whether the account held the asset on `date` or before it. An unknown
    /// account or asset never did.
    pub async fn held_on_or_before(
        &self,
        account_id: &str,
        asset_id: &str,
        date: Date,
    ) -> Result<bool, AccountError> {
        if !self.reaches(account_id).await? {
            return Ok(false);
        }
        let transactions = self
            .transaction_repo
            .get_by_account_asset(account_id, asset_id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, account_id = %account_id, asset_id = %asset_id, err = ?e, "held_on_or_before: repository failure");
                AccountError::DatabaseError
            })?;
        Ok(Account::held_on_or_before(&transactions, asset_id, date))
    }

    /// CBM-010 — the account's cost basis method; the weighted average for an unknown
    /// account, whose history is empty (TDI-010).
    pub async fn cost_basis_method(
        &self,
        account_id: &str,
    ) -> Result<CostBasisMethod, AccountError> {
        let account = self.get_by_id(account_id).await?;
        Ok(account.map(|a| a.cost_basis_method).unwrap_or_default())
    }

    /// Retrieves every transaction for an account across all assets, ordered
    /// chronologically by `(date, created_at)` (PRF-021). Used by the
    /// account-performance use case to replay holdings and cash as of any past date.
    pub async fn get_all_transactions_for_account(
        &self,
        account_id: &str,
    ) -> Result<Vec<Transaction>, AccountError> {
        if !self.reaches(account_id).await? {
            return Ok(Vec::new());
        }
        self.transaction_repo
            .get_all_for_account(account_id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, account_id = %account_id, err = ?e, "get_all_transactions_for_account: repository failure");
                AccountError::DatabaseError
            })
    }

    /// TXL-060 — the account journal of an account: its transactions in date order with
    /// their cash columns, the rows the filter keeps. An unknown account has an empty one.
    pub async fn get_account_journal(
        &self,
        account_id: &str,
        filter: &JournalFilter,
    ) -> Result<AccountJournal, AccountError> {
        let transactions = self.get_all_transactions_for_account(account_id).await?;
        // ROC-050 — a return of capital's row carries what the replay computes at its place.
        let mut paid_back = if transactions
            .iter()
            .any(|t| t.transaction_type == TransactionType::ReturnOfCapital)
        {
            let method = self.cost_basis_method(account_id).await?;
            Account::return_of_capital_figures_in(&transactions, method)
        } else {
            HashMap::new()
        };
        let mut journal = AccountJournal::from_transactions(transactions, filter);
        if journal.rows.is_empty() {
            return Ok(journal);
        }
        for row in &mut journal.rows {
            row.return_of_capital = paid_back.remove(&row.transaction.id);
        }
        // AGT-045 — each row says which agent session recorded it, if one did.
        let mut marks: HashMap<String, AgentRecording> = self
            .transaction_repo
            .agent_recordings_for_account(account_id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, account_id = %account_id, err = ?e, "get_account_journal: agent recordings not read");
                AccountError::DatabaseError
            })?
            .into_iter()
            .collect();
        for row in &mut journal.rows {
            row.recorded_by = marks.remove(&row.transaction.id);
        }
        // TRF-062 — a part of a transfer names the transfer's other account.
        if journal
            .rows
            .iter()
            .any(|row| row.transaction.transfer_id.is_some())
        {
            let others: HashMap<String, String> = self
                .transaction_repo
                .transfer_other_accounts(account_id)
                .await
                .map_err(|e| {
                    tracing::error!(target: BACKEND, account_id = %account_id, err = ?e, "get_account_journal: transfers' other accounts not read");
                    AccountError::DatabaseError
                })?
                .into_iter()
                .collect();
            for row in &mut journal.rows {
                row.transfer_account_id = row
                    .transaction
                    .transfer_id
                    .as_ref()
                    .and_then(|transfer_id| others.get(transfer_id).cloned());
            }
        }
        Ok(journal)
    }

    /// Returns distinct asset IDs that have transactions for the given account (TXL-013).
    pub async fn get_asset_ids_for_account(
        &self,
        account_id: &str,
    ) -> Result<Vec<String>, AccountError> {
        if !self.reaches(account_id).await? {
            return Ok(Vec::new());
        }
        self.transaction_repo
            .get_asset_ids_for_account(account_id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, account_id = %account_id, err = ?e, "get_asset_ids_for_account: repository failure");
                AccountError::DatabaseError
            })
    }

    /// Returns true if any account holds a non-zero quantity of the given asset.
    /// Used by the archive_asset use case to enforce OQ-6. Translates raw
    /// infra failure into `AccountError::DatabaseError` per the
    /// gold infra-translation rule.
    pub async fn has_active_holdings_for_asset(
        &self,
        asset_id: &str,
    ) -> Result<bool, AccountError> {
        self.holding_repo
            .has_active_holdings_for_asset(asset_id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, asset_id = %asset_id, err = ?e, "has_active_holdings_for_asset: repository failure");
                AccountError::DatabaseError
            })
    }

    /// Returns true if any transaction references the given asset.
    /// Used by the delete_asset use case to block hard-deletion when history
    /// exists. Translates raw infra failure into
    /// `AccountError::DatabaseError` per the gold infra-translation rule.
    pub async fn has_holding_entries_for_asset(
        &self,
        asset_id: &str,
    ) -> Result<bool, AccountError> {
        self.transaction_repo
            .has_transactions_for_asset(asset_id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, asset_id = %asset_id, err = ?e, "has_holding_entries_for_asset: repository failure");
                AccountError::DatabaseError
            })
    }

    /// Returns the count of active holdings and total transactions for an account (ACC-020).
    pub async fn get_deletion_summary(&self, account_id: &str) -> Result<(u32, u32), AccountError> {
        if !self.reaches(account_id).await? {
            return Ok((0, 0));
        }
        tokio::try_join!(
            self.holding_repo.count_active_for_account(account_id),
            self.transaction_repo.count_by_account(account_id),
        )
        .map_err(|e| {
            tracing::error!(target: BACKEND, account_id = %account_id, err = ?e, "get_deletion_summary: repository failure");
            AccountError::DatabaseError
        })
    }
}

#[cfg(test)]
#[path = "queries_tests.rs"]
mod tests;
