//! A share exchange: its parts recorded, corrected, read and removed as one (SHX).

use super::fraction::join_with_fraction;
use super::{follow_and_check, save_account, save_accounts_marked, AccountService};
use crate::context::account::domain::{
    Account, AgentRecording, FractionView, ShareExchangeEntry, ShareExchangeView, Transaction,
    TransactionType,
};
use crate::context::account::error::{to_holding_tx_error, AccountError};
use crate::core::logger::BACKEND;
use tracing::info;
use uuid::Uuid;

/// What recording a share exchange would make of its account, nothing written (AGT-072).
#[derive(Debug, Clone)]
pub struct ShareExchangePreview {
    /// The parts as they would be recorded.
    pub parts: Vec<Transaction>,
    /// The account's transactions without the exchange.
    pub before: Vec<Transaction>,
    /// The account's transactions with it.
    pub after: Vec<Transaction>,
    /// FRA-025 — the Fraction recorded with it, as recording would make it.
    pub fraction: Option<FractionView>,
}

impl AccountService {
    /// SHX-010 to SHX-029 — records a share exchange in `account_id` from `entry`, its value
    /// and rates resolved: its parts placed as one, both holdings and the cash replayed, and
    /// `TransactionUpdated` published once. Returns the parts.
    pub async fn record_share_exchange(
        &self,
        account_id: &str,
        entry: ShareExchangeEntry,
    ) -> Result<Vec<Transaction>, AccountError> {
        info!(target: BACKEND, account_id = %account_id, "record_share_exchange");
        self.place_new_share_exchange(account_id, entry, None).await
    }

    /// AGT-045 / AGT-049 — records a share exchange as `record_share_exchange` does, every
    /// part marked with the agent's session in the same write: a mark that cannot be written
    /// leaves nothing recorded.
    pub async fn record_share_exchange_by_agent(
        &self,
        account_id: &str,
        entry: ShareExchangeEntry,
        mark: &AgentRecording,
    ) -> Result<Vec<Transaction>, AccountError> {
        info!(target: BACKEND, account_id = %account_id, "record_share_exchange_by_agent");
        self.place_new_share_exchange(account_id, entry, Some(mark))
            .await
    }

    /// AGT-072 — what recording a share exchange would make of its account: the checks of
    /// `record_share_exchange`, nothing written.
    pub async fn preview_share_exchange(
        &self,
        account_id: &str,
        entry: ShareExchangeEntry,
    ) -> Result<ShareExchangePreview, AccountError> {
        let (mut account, parts, before) = self.stage_share_exchange(account_id, entry).await?;
        follow_and_check(&*self.account_repo, &mut [&mut account]).await?;
        let fraction = parts
            .iter()
            .find(|line| line.transaction_type == TransactionType::Fraction)
            .map(|line| account.fraction_view(line));
        let parts = parts
            .into_iter()
            .filter(|line| line.transaction_type != TransactionType::Fraction)
            .collect();
        Ok(ShareExchangePreview {
            parts,
            before,
            after: account.transactions,
            fraction,
        })
    }

    /// The account with a new share exchange placed from `entry`, its lines — its parts, then
    /// the Fraction recorded with it (FRA-024) —, and the account's transactions before it;
    /// nothing written.
    async fn stage_share_exchange(
        &self,
        account_id: &str,
        mut entry: ShareExchangeEntry,
    ) -> Result<(Account, Vec<Transaction>, Vec<Transaction>), AccountError> {
        let share_exchange_id = Uuid::new_v4().to_string();
        let mut account = self.loaded_to_write(account_id).await?;
        account.ensure_share_exchange_rates(&entry)?;
        let before = account.transactions.clone();
        let fraction = entry.fraction.take();
        if let Some(fraction) = &fraction {
            // FRA-024A — the shares received: what was delivered and the fraction.
            entry.quantity_received = fraction.entitlement(entry.quantity_received)?;
        }
        let (asset_received_id, date) = (entry.asset_received_id.clone(), entry.date);
        let parts = Transaction::share_exchange_parts(&share_exchange_id, account_id, entry)?;
        let placed = account
            .place_share_exchange(&share_exchange_id, parts)
            .map_err(to_holding_tx_error)?;
        let Some(fraction) = fraction else {
            return Ok((account, placed, before));
        };
        let ids: Vec<String> = placed.iter().map(|part| part.id.clone()).collect();
        let (mut lines, sold) =
            join_with_fraction(&mut account, ids, asset_received_id, date, fraction)?;
        lines.push(sold);
        Ok((account, lines, before))
    }

    /// Places a new share exchange and writes it, its parts marked with `mark` when an agent
    /// recorded it (AGT-045), publishing `TransactionUpdated` once (SHX-029).
    async fn place_new_share_exchange(
        &self,
        account_id: &str,
        entry: ShareExchangeEntry,
        mark: Option<&AgentRecording>,
    ) -> Result<Vec<Transaction>, AccountError> {
        let (mut account, placed, _) = self.stage_share_exchange(account_id, entry).await?;
        let ids: Vec<String> = placed.iter().map(|part| part.id.clone()).collect();
        save_accounts_marked(
            &*self.account_repo,
            &mut [&mut account],
            mark.map(|mark| (ids.as_slice(), mark)),
        )
        .await?;
        self.emit_transaction_updated();
        Ok(placed)
    }

    /// SHX-030 — corrects the share exchange `share_exchange_id` as one from `entry`, its
    /// assets kept: each part keeps its identity, a cash part the correction gives is added
    /// and one it takes away removed, checked again on the history without it.
    pub async fn correct_share_exchange(
        &self,
        share_exchange_id: &str,
        entry: ShareExchangeEntry,
    ) -> Result<Vec<Transaction>, AccountError> {
        info!(target: BACKEND, share_exchange_id = %share_exchange_id, "correct_share_exchange");
        let mut account = self.share_exchange_holder(share_exchange_id).await?;
        account.ensure_not_archived()?;
        account.ensure_share_exchange_rates(&entry)?;
        let stored: Vec<Transaction> = account
            .share_exchange_parts(share_exchange_id)
            .into_iter()
            .cloned()
            .collect();
        let parts = Transaction::share_exchange_parts(share_exchange_id, &account.id, entry)?
            .into_iter()
            .map(|part| part.keeping_the_identity_of(&stored))
            .collect();
        let placed = account
            .place_share_exchange(share_exchange_id, parts)
            .map_err(to_holding_tx_error)?;
        save_account(&*self.account_repo, &mut account).await?;
        self.emit_transaction_updated();
        Ok(placed)
    }

    /// SHX-050 — the share exchange `share_exchange_id` read as one from its parts; an
    /// unknown one is `ShareExchangeNotFound`.
    pub async fn share_exchange_view(
        &self,
        share_exchange_id: &str,
    ) -> Result<ShareExchangeView, AccountError> {
        let account = self.share_exchange_holder(share_exchange_id).await?;
        let parts: Vec<Transaction> = account
            .share_exchange_parts(share_exchange_id)
            .into_iter()
            .cloned()
            .collect();
        ShareExchangeView::from_parts(share_exchange_id, &parts)
            .ok_or(AccountError::ShareExchangeNotFound)
    }

    /// SHX-040 — removes every part of the share exchange `share_exchange_id` together; a
    /// later transaction left short refuses it.
    pub async fn cancel_share_exchange(&self, share_exchange_id: &str) -> Result<(), AccountError> {
        info!(target: BACKEND, share_exchange_id = %share_exchange_id, "cancel_share_exchange");
        let mut account = self.share_exchange_holder(share_exchange_id).await?;
        account.ensure_not_archived()?;
        account
            .remove_share_exchange(share_exchange_id)
            .map_err(to_holding_tx_error)?;
        save_account(&*self.account_repo, &mut account).await?;
        self.emit_transaction_updated();
        Ok(())
    }

    /// The account holding the share exchange `share_exchange_id`, loaded.
    async fn share_exchange_holder(
        &self,
        share_exchange_id: &str,
    ) -> Result<Account, AccountError> {
        let account_id = self
            .account_repo
            .share_exchange_account(share_exchange_id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, share_exchange_id = %share_exchange_id, err = ?e, "share_exchange_account: repository failure");
                AccountError::DatabaseError
            })?
            .ok_or(AccountError::ShareExchangeNotFound)?;
        self.loaded(&account_id).await.map_err(|error| match error {
            AccountError::AccountNotFound { .. } => AccountError::ShareExchangeNotFound,
            error => error,
        })
    }
}
