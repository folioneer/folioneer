//! A transfer of an asset between two accounts: recorded, corrected, previewed and removed as
//! one, and the costs that follow it (TRF-010 to TRF-062).

use super::account_archiving::end_of;
use super::{follow_and_check, load_account, save_accounts, save_accounts_marked, AccountService};
use crate::context::account::domain;
use crate::context::account::domain::EntryDate;
use crate::context::account::domain::{
    Account, AccountRepository, AgentRecording, Transaction, TransactionType, TransferEnd,
    TransferView, WriteOffReason,
};
use crate::context::account::error::{to_holding_tx_error, AccountError};
use crate::core::logger::BACKEND;
use tracing::info;
use uuid::Uuid;

/// What a transfer would make of its two accounts, nothing written (AGT-065A, AGT-072).
#[derive(Debug, Clone)]
pub struct TransferPreview {
    /// The parts as they would be recorded, the fee in kind first when there is one.
    pub parts: Vec<Transaction>,
    /// The sending account's transactions without the transfer.
    pub sending_before: Vec<Transaction>,
    /// The sending account's transactions with it.
    pub sending_after: Vec<Transaction>,
    /// The receiving account's transactions without the transfer.
    pub receiving_before: Vec<Transaction>,
    /// The receiving account's transactions with it.
    pub receiving_after: Vec<Transaction>,
}

impl AccountService {
    /// TRF-020/021/022 — records a transfer of `asset_id` from one account to another, its
    /// fee in kind included when less is received than sent, at the rate the caller
    /// resolved (micro-units; one between accounts of one currency). Both accounts are
    /// written together; asset existence and archiving are the caller's (TRF-010).
    #[allow(clippy::too_many_arguments, reason = "the fields of a transfer")]
    pub async fn record_transfer(
        &self,
        from_account_id: &str,
        to_account_id: &str,
        asset_id: String,
        date: EntryDate,
        quantity_sent: i64,
        quantity_received: i64,
        exchange_rate: i64,
        note: Option<String>,
    ) -> Result<Vec<Transaction>, AccountError> {
        info!(target: BACKEND, from = %from_account_id, to = %to_account_id, asset_id = %asset_id, "record_transfer");
        let transfer_id = Uuid::new_v4().to_string();
        let parts = self
            .place_transfer(
                &transfer_id,
                from_account_id,
                to_account_id,
                TransferFigures {
                    asset_id,
                    date,
                    quantity_sent,
                    quantity_received,
                    exchange_rate,
                    note,
                },
                None,
            )
            .await?;
        self.emit_transaction_updated();
        Ok(parts)
    }

    /// AGT-045 / AGT-049 — records a transfer as `record_transfer` does, every part marked
    /// with the agent's session in the same write: a mark that cannot be written leaves
    /// nothing recorded.
    #[allow(
        clippy::too_many_arguments,
        reason = "a transfer's fields, as `record_transfer` takes them, and the session"
    )]
    pub async fn record_transfer_by_agent(
        &self,
        from_account_id: &str,
        to_account_id: &str,
        asset_id: String,
        date: EntryDate,
        quantity_sent: i64,
        quantity_received: i64,
        exchange_rate: i64,
        note: Option<String>,
        mark: &AgentRecording,
    ) -> Result<Vec<Transaction>, AccountError> {
        info!(target: BACKEND, from = %from_account_id, to = %to_account_id, asset_id = %asset_id, "record_transfer_by_agent");
        let transfer_id = Uuid::new_v4().to_string();
        let parts = self
            .place_transfer(
                &transfer_id,
                from_account_id,
                to_account_id,
                TransferFigures {
                    asset_id,
                    date,
                    quantity_sent,
                    quantity_received,
                    exchange_rate,
                    note,
                },
                Some(mark),
            )
            .await?;
        self.emit_transaction_updated();
        Ok(parts)
    }

    /// TRF-030 — corrects the transfer `transfer_id` as one operation: its date, quantities,
    /// rate and note; its accounts and asset stay. Checked again on the history without it.
    #[allow(clippy::too_many_arguments, reason = "the fields of a transfer")]
    pub async fn correct_transfer(
        &self,
        transfer_id: &str,
        date: EntryDate,
        quantity_sent: i64,
        quantity_received: i64,
        exchange_rate: i64,
        note: Option<String>,
    ) -> Result<Vec<Transaction>, AccountError> {
        info!(target: BACKEND, transfer_id = %transfer_id, "correct_transfer");
        let (from, to, asset_id) = self.transfer_sides(transfer_id).await?;
        let parts = self
            .place_transfer(
                transfer_id,
                &from,
                &to,
                TransferFigures {
                    asset_id,
                    date,
                    quantity_sent,
                    quantity_received,
                    exchange_rate,
                    note,
                },
                None,
            )
            .await?;
        self.emit_transaction_updated();
        Ok(parts)
    }

    /// The sending account, the receiving account and the asset of the transfer
    /// `transfer_id`; a transfer unknown or left without a side is not found (TRF-030).
    pub async fn transfer_sides(
        &self,
        transfer_id: &str,
    ) -> Result<(String, String, String), AccountError> {
        let accounts = self.transfer_account_ids(transfer_id).await?;
        let [from, to] = accounts.as_slice() else {
            return Err(AccountError::TransferNotFound);
        };
        let sending = self.loaded(from).await?;
        let asset_id = sending
            .transfer_parts(transfer_id)
            .iter()
            .find(|t| t.transaction_type == TransactionType::TransferOut)
            .map(|t| t.asset_id.clone())
            .ok_or(AccountError::TransferNotFound)?;
        Ok((from.clone(), to.clone(), asset_id))
    }

    /// The parts of the transfer `transfer_id` as they stand, in every account holding one.
    pub async fn transfer_parts(
        &self,
        transfer_id: &str,
    ) -> Result<Vec<Transaction>, AccountError> {
        let mut parts = Vec::new();
        for account_id in self.transfer_account_ids(transfer_id).await? {
            let account = self.loaded(&account_id).await?;
            parts.extend(account.transfer_parts(transfer_id).into_iter().cloned());
        }
        Ok(parts)
    }

    /// The accounts holding a part of the transfer `transfer_id`; none for a transfer unknown
    /// or of another profile (PFL-051B), its accounts being of one profile (PFL-033).
    async fn transfer_account_ids(&self, transfer_id: &str) -> Result<Vec<String>, AccountError> {
        let holders = self
            .account_repo
            .transfer_accounts(transfer_id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, transfer_id = %transfer_id, err = ?e, "transfer_accounts: repository failure");
                AccountError::DatabaseError
            })?;
        // One answer for all of them: a transfer is never read by one side.
        match holders.first() {
            Some(holder) if self.reaches(holder).await? => Ok(holders),
            _ => Ok(Vec::new()),
        }
    }

    /// TRF-060 — the transfer `transfer_id` read as one from its parts; an unknown transfer,
    /// or one that has lost a side, is `TransferNotFound`.
    pub async fn transfer_view(&self, transfer_id: &str) -> Result<TransferView, AccountError> {
        let parts = self.transfer_parts(transfer_id).await?;
        TransferView::from_parts(transfer_id, &parts).ok_or(AccountError::TransferNotFound)
    }

    /// TRF-040 — removes every part of the transfer `transfer_id`, in every account holding
    /// one, together; a later transaction left short in the receiving account refuses it.
    pub async fn cancel_transfer(&self, transfer_id: &str) -> Result<(), AccountError> {
        info!(target: BACKEND, transfer_id = %transfer_id, "cancel_transfer");
        let account_ids = self.transfer_account_ids(transfer_id).await?;
        if account_ids.is_empty() {
            return Err(AccountError::TransferNotFound);
        }
        let mut accounts = Vec::with_capacity(account_ids.len());
        for account_id in &account_ids {
            let account = self.loaded(account_id).await?;
            // ACC-061A — every account is asked before any part is taken out.
            account.ensure_not_archived_at(end_of(&account, transfer_id))?;
            accounts.push(account);
        }
        for account in &mut accounts {
            account
                .remove_transfer_parts(transfer_id)
                .map_err(to_holding_tx_error)?;
        }
        let mut written: Vec<&mut Account> = accounts.iter_mut().collect();
        save_accounts(&*self.account_repo, &mut written).await?;
        self.emit_transaction_updated();
        Ok(())
    }

    /// AGT-065A — what recording a transfer would make of its two accounts: the checks of
    /// `record_transfer`, nothing written.
    #[allow(clippy::too_many_arguments, reason = "the fields of a transfer")]
    pub async fn preview_transfer(
        &self,
        from_account_id: &str,
        to_account_id: &str,
        asset_id: String,
        date: EntryDate,
        quantity_sent: i64,
        quantity_received: i64,
        exchange_rate: i64,
        note: Option<String>,
    ) -> Result<TransferPreview, AccountError> {
        let transfer_id = Uuid::new_v4().to_string();
        let staged = self
            .stage_transfer(
                &transfer_id,
                from_account_id,
                to_account_id,
                TransferFigures {
                    asset_id,
                    date,
                    quantity_sent,
                    quantity_received,
                    exchange_rate,
                    note,
                },
            )
            .await?;
        staged.into_preview(&*self.account_repo).await
    }

    /// Places the parts of `transfer_id` in both accounts from `figures` (TRF-020 to
    /// TRF-022, TRF-030) and writes both, with what re-costing follows (TRF-025).
    async fn place_transfer(
        &self,
        transfer_id: &str,
        from_account_id: &str,
        to_account_id: &str,
        figures: TransferFigures,
        mark: Option<&AgentRecording>,
    ) -> Result<Vec<Transaction>, AccountError> {
        let mut staged = self
            .stage_transfer(transfer_id, from_account_id, to_account_id, figures)
            .await?;
        let ids: Vec<String> = staged.parts.iter().map(|part| part.id.clone()).collect();
        let mut written = vec![&mut staged.sending, &mut staged.receiving];
        save_accounts_marked(
            &*self.account_repo,
            &mut written,
            mark.map(|mark| (ids.as_slice(), mark)),
        )
        .await?;
        Ok(staged.parts)
    }

    /// Both accounts with the parts of `transfer_id` placed from `figures`, checked and
    /// replayed (TRF-010 to TRF-022, TRF-030), nothing written.
    async fn stage_transfer(
        &self,
        transfer_id: &str,
        from_account_id: &str,
        to_account_id: &str,
        figures: TransferFigures,
    ) -> Result<StagedTransfer, AccountError> {
        let (sending, receiving) = self
            .loaded_transfer_ends(from_account_id, to_account_id)
            .await?;
        if from_account_id == to_account_id {
            return Err(AccountError::TransferToSameAccount);
        }
        stage_on(transfer_id, sending, receiving, figures)
    }
}

/// The figures a transfer is placed from (TRF entity).
pub(super) struct TransferFigures {
    pub(super) asset_id: String,
    pub(super) date: EntryDate,
    pub(super) quantity_sent: i64,
    pub(super) quantity_received: i64,
    pub(super) exchange_rate: i64,
    pub(super) note: Option<String>,
}

/// Both accounts, as loaded, with the parts of `transfer_id` placed from `figures`, checked
/// and replayed (TRF-010 to TRF-022, TRF-030), nothing written.
#[expect(clippy::too_many_lines, reason = "not cut yet")]
pub(super) fn stage_on(
    transfer_id: &str,
    mut sending: Account,
    mut receiving: Account,
    figures: TransferFigures,
) -> Result<StagedTransfer, AccountError> {
    // PFL-033 / PFL-051B — a transfer links two accounts of one profile: should another be
    // chosen between the two reads, the receiving account is an unknown one.
    if sending.profile_id != receiving.profile_id {
        return Err(AccountError::AccountNotFound {
            account_id: receiving.id,
        });
    }
    let (from_account_id, to_account_id) = (sending.id.clone(), receiving.id.clone());
    let (from_account_id, to_account_id) = (from_account_id.as_str(), to_account_id.as_str());
    let sending_before = sending.transactions.clone();
    let receiving_before = receiving.transactions.clone();
    let TransferFigures {
        asset_id,
        date,
        quantity_sent,
        quantity_received,
        exchange_rate,
        note,
    } = figures;
    if quantity_sent <= 0 || quantity_received <= 0 {
        return Err(AccountError::QuantityNotPositive);
    }
    if quantity_received > quantity_sent {
        return Err(AccountError::TransferReceivedAboveSent);
    }
    if sending.currency == receiving.currency && exchange_rate != 1_000_000 {
        return Err(AccountError::TransferRateNotOne);
    }
    let previous: Vec<Transaction> = sending
        .transfer_parts(transfer_id)
        .into_iter()
        .chain(receiving.transfer_parts(transfer_id))
        .cloned()
        .collect();
    let kept = |kind: TransactionType| {
        previous
            .iter()
            .find(|t| t.transaction_type == kind)
            .map(|t| (t.id.clone(), t.created_at.clone()))
    };
    // A correction keeps each part's identity (TRF-030); a new transfer has none yet.
    let side = |kind: TransactionType,
                account_id: &str,
                date: EntryDate,
                total_amount: i64,
                exchange_rate: i64| match kept(kind) {
        Some((id, created_at)) => Transaction::transfer_side_with_id(
            id,
            created_at,
            account_id.to_string(),
            asset_id.clone(),
            kind,
            date,
            quantity_received,
            total_amount,
            exchange_rate,
            note.clone(),
            transfer_id.to_string(),
        ),
        None => Transaction::new_transfer_side(
            account_id.to_string(),
            asset_id.clone(),
            kind,
            date,
            quantity_received,
            total_amount,
            exchange_rate,
            note.clone(),
            transfer_id.to_string(),
        ),
    };
    let mut sent_parts = Vec::new();
    if quantity_sent > quantity_received {
        let quantity = quantity_sent - quantity_received;
        let fee = match kept(TransactionType::WriteOff) {
            Some((id, created_at)) => Transaction::write_off_with_id(
                id,
                from_account_id.to_string(),
                asset_id.clone(),
                date,
                quantity,
                WriteOffReason::NetworkFee,
                note.clone(),
                created_at,
            ),
            None => Transaction::write_off(
                from_account_id.to_string(),
                asset_id.clone(),
                date,
                quantity,
                WriteOffReason::NetworkFee,
                note.clone(),
            ),
        }?
        .with_transfer_id(Some(transfer_id.to_string()));
        sent_parts.push(fee);
    }
    sent_parts.push(side(
        TransactionType::TransferOut,
        from_account_id,
        date,
        0,
        1_000_000,
    )?);
    let placed_out = sending
        .place_transfer_parts(transfer_id, &asset_id, sent_parts)
        .map_err(to_holding_tx_error)?;
    let (cost, lots) = placed_out
        .iter()
        .find(|t| t.transaction_type == TransactionType::TransferOut)
        .map(|t| (t.total_amount, t.carried_lots.clone()))
        .unwrap_or_default();
    // CBM-024 — the transfer in brings the lots the transfer out took, converted.
    let received = domain::converted_cost(cost, exchange_rate);
    let incoming = side(
        TransactionType::TransferIn,
        to_account_id,
        date,
        received,
        exchange_rate,
    )?
    .with_carried_lots(domain::received_lots(&lots, exchange_rate, received));
    let placed_in = receiving
        .place_transfer_parts(transfer_id, &asset_id, vec![incoming])
        .map_err(to_holding_tx_error)?;
    Ok(StagedTransfer {
        parts: placed_out.into_iter().chain(placed_in).collect(),
        sending,
        receiving,
        sending_before,
        receiving_before,
    })
}

/// A transfer placed in both accounts, not written yet.
pub(super) struct StagedTransfer {
    pub(super) parts: Vec<Transaction>,
    pub(super) sending: Account,
    pub(super) receiving: Account,
    pub(super) sending_before: Vec<Transaction>,
    pub(super) receiving_before: Vec<Transaction>,
}

impl StagedTransfer {
    /// What the staged transfer makes of its two accounts (AGT-065A, AGT-090), refused as
    /// writing it would be.
    pub(super) async fn into_preview(
        mut self,
        repo: &dyn AccountRepository,
    ) -> Result<TransferPreview, AccountError> {
        follow_and_check(repo, &mut [&mut self.sending, &mut self.receiving]).await?;
        Ok(TransferPreview {
            parts: self.parts,
            sending_before: self.sending_before,
            sending_after: self.sending.transactions,
            receiving_before: self.receiving_before,
            receiving_after: self.receiving.transactions,
        })
    }
}

/// TRF-025 — the accounts whose transfers in follow the transfers out `accounts` re-costed,
/// each re-costed in turn until no cost moves; the accounts already in `accounts` are
/// re-costed in place. A chain of transfers is followed to its end, at most once per
/// account and transfer.
pub(super) async fn follow_transfers(
    repo: &dyn AccountRepository,
    accounts: &mut [&mut Account],
) -> Result<Vec<Account>, AccountError> {
    let mut followers: Vec<Account> = Vec::new();
    // Each pass re-costs what the last one moved; a transfer's cost and lots move at most
    // once per pass (CBM-024), so the passes end — bounded all the same against a corrupt
    // ledger, which is logged.
    let mut settled = false;
    let mut left_without_lots: Vec<String> = Vec::new();
    for _ in 0..64 {
        let mut moved = Vec::new();
        // SHX-025 — an account's share exchanges follow its holdings first, so a transfer out
        // of an asset received follows them in turn.
        // SEL-039 / ROC-031 — its realized results follow them too.
        for account in accounts.iter_mut() {
            account.restate_share_exchanges();
            account.restate_realized_results();
            moved.extend(account.restate_transfers_out());
        }
        for account in followers.iter_mut() {
            account.restate_share_exchanges();
            account.restate_realized_results();
            moved.extend(account.restate_transfers_out());
        }
        moved.retain(|(transfer_id, _, _)| !left_without_lots.contains(transfer_id));
        if moved.is_empty() {
            settled = true;
            break;
        }
        for (transfer_id, cost, lots) in moved {
            let holders = repo.transfer_accounts(&transfer_id).await.map_err(|e| {
                tracing::error!(target: BACKEND, transfer_id = %transfer_id, err = ?e, "follow_transfers: repository failure");
                AccountError::DatabaseError
            })?;
            for holder in holders {
                if let Some(account) = accounts.iter_mut().find(|a| a.id == holder) {
                    account
                        .recost_transfer_in(&transfer_id, cost, &lots)
                        .map_err(to_holding_tx_error)?;
                } else if let Some(account) = followers.iter_mut().find(|a| a.id == holder) {
                    account
                        .recost_transfer_in(&transfer_id, cost, &lots)
                        .map_err(to_holding_tx_error)?;
                } else {
                    let mut account = load_account(repo, &holder).await?;
                    // ACC-061B — no cost moves: the transfer waits for the account to be
                    // unarchived to carry its lots (CBM-024 (f)).
                    if account.leaves_without_lots(&transfer_id, cost) {
                        left_without_lots.push(transfer_id.clone());
                        continue;
                    }
                    if account
                        .recost_transfer_in(&transfer_id, cost, &lots)
                        .map_err(to_holding_tx_error)?
                    {
                        // ACC-061B — its history may not move, even through a transfer.
                        account.ensure_not_archived_at(TransferEnd::Receiving)?;
                        followers.push(account);
                    }
                }
            }
        }
    }
    for account in accounts
        .iter_mut()
        .map(|account| &mut **account)
        .chain(followers.iter_mut())
    {
        account.forget_lots_of(&left_without_lots);
    }
    if !settled {
        tracing::error!(target: BACKEND, "follow_transfers: the transfers still moved after 64 passes");
    }
    Ok(followers)
}
