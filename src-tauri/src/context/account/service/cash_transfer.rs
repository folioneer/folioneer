//! A cash transfer between two accounts: recorded, corrected and previewed as one (TRF-070 to
//! TRF-075), by the window or by an agent.

use super::transfer::StagedTransfer;
use super::transfer::TransferPreview;
use super::{save_accounts_marked, AccountService};
use crate::context::account::domain::EntryDate;
use crate::context::account::domain::{
    converted_cost, Account, AgentRecording, Transaction, TransactionType,
};
use crate::context::account::error::{to_holding_tx_error, AccountError};
use crate::core::logger::BACKEND;
use tracing::info;
use uuid::Uuid;

/// What a cash transfer is placed from (TRF-071), its rate resolved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CashTransferFigures {
    /// The day of the transfer.
    pub date: EntryDate,
    /// The amount sent, in the sending account's currency (micro-units).
    pub amount: i64,
    /// The rate from the sending account's currency to the receiving one's (micro-units);
    /// one between accounts of one currency.
    pub exchange_rate: i64,
    /// The note both sides carry.
    pub note: Option<String>,
}

impl CashTransferFigures {
    /// TRF-072 — what the receiving account gets: the amount at the rate, rounded down.
    pub fn received(&self) -> i64 {
        converted_cost(self.amount, self.exchange_rate)
    }
}

impl AccountService {
    /// TRF-070 to TRF-072A — records a cash transfer from one account to another: the
    /// transfer out debits the sending account's cash, the transfer in credits the receiving
    /// account's with the amount converted at the rate the caller resolved. Both accounts
    /// are written together and `TransactionUpdated` published once; returns the two sides.
    pub async fn record_cash_transfer(
        &self,
        from_account_id: &str,
        to_account_id: &str,
        figures: CashTransferFigures,
    ) -> Result<Vec<Transaction>, AccountError> {
        info!(target: BACKEND, from = %from_account_id, to = %to_account_id, "record_cash_transfer");
        let transfer_id = Uuid::new_v4().to_string();
        let sides = self
            .place_cash_transfer(&transfer_id, from_account_id, to_account_id, figures, None)
            .await?;
        self.emit_transaction_updated();
        Ok(sides)
    }

    /// AGT-045 / AGT-049 — records a cash transfer as `record_cash_transfer` does, both sides
    /// marked with the agent's session in the same write: a mark that cannot be written
    /// leaves nothing recorded.
    pub async fn record_cash_transfer_by_agent(
        &self,
        from_account_id: &str,
        to_account_id: &str,
        figures: CashTransferFigures,
        mark: &AgentRecording,
    ) -> Result<Vec<Transaction>, AccountError> {
        info!(target: BACKEND, from = %from_account_id, to = %to_account_id, "record_cash_transfer_by_agent");
        let transfer_id = Uuid::new_v4().to_string();
        let sides = self
            .place_cash_transfer(
                &transfer_id,
                from_account_id,
                to_account_id,
                figures,
                Some(mark),
            )
            .await?;
        self.emit_transaction_updated();
        Ok(sides)
    }

    /// TRF-074 — corrects the cash transfer `transfer_id` as one operation: its date, amount,
    /// rate and note, checked again on the history without it; its sides keep their identity
    /// and its accounts stay. An unknown transfer, one that lost a side (TRF-075A) and a
    /// transfer of another asset are `TransferNotFound`.
    pub async fn correct_cash_transfer(
        &self,
        transfer_id: &str,
        figures: CashTransferFigures,
    ) -> Result<Vec<Transaction>, AccountError> {
        info!(target: BACKEND, transfer_id = %transfer_id, "correct_cash_transfer");
        let (from, to) = self.cash_transfer_accounts(transfer_id).await?;
        let sides = self
            .place_cash_transfer(transfer_id, &from, &to, figures, None)
            .await?;
        self.emit_transaction_updated();
        Ok(sides)
    }

    /// TRF-072B / AGT-065H — what a cash transfer of `figures` would make of its two accounts,
    /// with the checks of recording it (TRF-071 to TRF-073); nothing written or published.
    pub async fn preview_cash_transfer(
        &self,
        from_account_id: &str,
        to_account_id: &str,
        figures: CashTransferFigures,
    ) -> Result<TransferPreview, AccountError> {
        let transfer_id = Uuid::new_v4().to_string();
        let staged = self
            .stage_cash_transfer(&transfer_id, from_account_id, to_account_id, figures)
            .await?;
        staged.into_preview(&*self.account_repo).await
    }

    /// TRF-072B / AGT-065H — what correcting the cash transfer `transfer_id` to `figures`
    /// would make of its two accounts, with the checks of correcting it (TRF-074); nothing
    /// written or published.
    pub async fn preview_cash_transfer_correction(
        &self,
        transfer_id: &str,
        figures: CashTransferFigures,
    ) -> Result<TransferPreview, AccountError> {
        let (from, to) = self.cash_transfer_accounts(transfer_id).await?;
        let staged = self
            .stage_cash_transfer(transfer_id, &from, &to, figures)
            .await?;
        staged.into_preview(&*self.account_repo).await
    }

    /// The sending and the receiving account of the cash transfer `transfer_id`; a transfer
    /// unknown, left without a side or of another asset is not found (TRF-074).
    pub async fn cash_transfer_accounts(
        &self,
        transfer_id: &str,
    ) -> Result<(String, String), AccountError> {
        let (from, to, asset_id) = self.transfer_sides(transfer_id).await?;
        if !crate::core::cash::is_cash_asset(&asset_id) {
            return Err(AccountError::TransferNotFound);
        }
        Ok((from, to))
    }

    /// Places the sides of the cash transfer `transfer_id` in both accounts from `figures`
    /// (TRF-072, TRF-074) and writes both.
    async fn place_cash_transfer(
        &self,
        transfer_id: &str,
        from_account_id: &str,
        to_account_id: &str,
        figures: CashTransferFigures,
        mark: Option<&AgentRecording>,
    ) -> Result<Vec<Transaction>, AccountError> {
        let mut staged = self
            .stage_cash_transfer(transfer_id, from_account_id, to_account_id, figures)
            .await?;
        let ids: Vec<String> = staged.parts.iter().map(|side| side.id.clone()).collect();
        let mut written = vec![&mut staged.sending, &mut staged.receiving];
        save_accounts_marked(
            &*self.account_repo,
            &mut written,
            mark.map(|mark| (ids.as_slice(), mark)),
        )
        .await?;
        Ok(staged.parts)
    }

    /// AGT-095 — what replacing the withdrawal and the deposit `replaced` with a cash
    /// transfer of `figures`, the receiving account getting `received`, would make of its two
    /// accounts: the checks of `replace_with_cash_transfer`, nothing written.
    pub async fn preview_cash_replacement(
        &self,
        replaced: &[String],
        from_account_id: &str,
        to_account_id: &str,
        figures: CashTransferFigures,
        received: i64,
    ) -> Result<TransferPreview, AccountError> {
        let (staged, _) = self
            .stage_cash_replacement(replaced, from_account_id, to_account_id, figures, received)
            .await?;
        staged.into_preview(&*self.account_repo).await
    }

    /// AGT-096 / AGT-097 — replaces the withdrawal and the deposit `shown` with a cash
    /// transfer in one write, as `stage_cash_replacement` stages it, only while each stands as
    /// it was shown; `None` when not, nothing written. With `mark`, the transfer's sides are
    /// an agent's, marked in the same write (AGT-045).
    pub async fn replace_with_cash_transfer(
        &self,
        shown: &[Transaction],
        from_account_id: &str,
        to_account_id: &str,
        figures: CashTransferFigures,
        received: i64,
        mark: Option<&AgentRecording>,
    ) -> Result<Option<Vec<Transaction>>, AccountError> {
        info!(target: BACKEND, from = %from_account_id, to = %to_account_id, "replace_with_cash_transfer");
        let replaced: Vec<String> = shown.iter().map(|t| t.id.clone()).collect();
        let (mut staged, stored) = self
            .stage_cash_replacement(&replaced, from_account_id, to_account_id, figures, received)
            .await?;
        let stands = stored
            .iter()
            .zip(shown)
            .all(|(stored, shown)| stored.stands_as(shown));
        if !stands {
            return Ok(None);
        }
        let ids: Vec<String> = staged.parts.iter().map(|side| side.id.clone()).collect();
        let mut written = vec![&mut staged.sending, &mut staged.receiving];
        save_accounts_marked(
            &*self.account_repo,
            &mut written,
            mark.map(|mark| (ids.as_slice(), mark)),
        )
        .await?;
        self.emit_transaction_updated();
        Ok(Some(staged.parts))
    }

    /// Both accounts without the transactions `replaced`, with the sides of a new cash
    /// transfer placed from `figures` and `received`, checked and their cash replayed on
    /// every day (TRF-071 to TRF-073), nothing written; and the transactions as stored.
    async fn stage_cash_replacement(
        &self,
        replaced: &[String],
        from_account_id: &str,
        to_account_id: &str,
        figures: CashTransferFigures,
        received: i64,
    ) -> Result<(StagedTransfer, Vec<Transaction>), AccountError> {
        let (mut sending, mut receiving) = self
            .loaded_transfer_ends(from_account_id, to_account_id)
            .await?;
        if from_account_id == to_account_id {
            return Err(AccountError::TransferToSameAccount);
        }
        let stored = replaced
            .iter()
            .map(|id| {
                sending
                    .transactions
                    .iter()
                    .chain(&receiving.transactions)
                    .find(|t| &t.id == id)
                    .cloned()
                    .ok_or(AccountError::TransactionNotFound)
            })
            .collect::<Result<Vec<_>, _>>()?;
        let (sending_before, receiving_before) =
            (sending.transactions.clone(), receiving.transactions.clone());
        let ids_in = |account_id: &str| -> Vec<String> {
            stored
                .iter()
                .filter(|t| t.account_id == account_id)
                .map(|t| t.id.clone())
                .collect()
        };
        sending
            .take_out(&ids_in(from_account_id))
            .map_err(to_holding_tx_error)?;
        receiving
            .take_out(&ids_in(to_account_id))
            .map_err(to_holding_tx_error)?;
        let transfer_id = Uuid::new_v4().to_string();
        let mut staged = stage_cash_received(&transfer_id, sending, receiving, figures, received)?;
        staged.sending_before = sending_before;
        staged.receiving_before = receiving_before;
        Ok((staged, stored))
    }

    /// Both accounts with the sides of the cash transfer `transfer_id` placed from
    /// `figures`, checked and their cash replayed (TRF-071 to TRF-074), nothing written.
    async fn stage_cash_transfer(
        &self,
        transfer_id: &str,
        from_account_id: &str,
        to_account_id: &str,
        figures: CashTransferFigures,
    ) -> Result<StagedTransfer, AccountError> {
        let (sending, receiving) = self
            .loaded_transfer_ends(from_account_id, to_account_id)
            .await?;
        if from_account_id == to_account_id {
            return Err(AccountError::TransferToSameAccount);
        }
        stage_cash_on(transfer_id, sending, receiving, figures)
    }
}

/// Both accounts, as loaded, with the sides of the cash transfer `transfer_id` placed from
/// `figures`, checked and their cash replayed under the guard (TRF-071 to TRF-074), nothing
/// written. A correction keeps each side's identity.
fn stage_cash_on(
    transfer_id: &str,
    sending: Account,
    receiving: Account,
    figures: CashTransferFigures,
) -> Result<StagedTransfer, AccountError> {
    let received_amount = figures.received();
    stage_cash_received(transfer_id, sending, receiving, figures, received_amount)
}

/// As `stage_cash_on`, the receiving account getting `received_amount` (micro-units) and
/// not the amount converted at the rate: what a replaced deposit brought in (AGT-095).
fn stage_cash_received(
    transfer_id: &str,
    mut sending: Account,
    mut receiving: Account,
    figures: CashTransferFigures,
    received_amount: i64,
) -> Result<StagedTransfer, AccountError> {
    // PFL-033 / PFL-051B — a transfer links two accounts of one profile: should another be
    // chosen between the two reads, the receiving account is an unknown one.
    if sending.profile_id != receiving.profile_id {
        return Err(AccountError::AccountNotFound {
            account_id: receiving.id,
        });
    }
    let CashTransferFigures {
        date,
        amount,
        exchange_rate,
        note,
    } = figures;
    // TRF-071 — the rate is named before what it would give the receiving account.
    if exchange_rate <= 0 {
        return Err(AccountError::ExchangeRateNotPositive);
    }
    Transaction::ensure_amount(exchange_rate)?;
    if sending.currency == receiving.currency && exchange_rate != 1_000_000 {
        return Err(AccountError::TransferRateNotOne);
    }
    let sending_before = sending.transactions.clone();
    let receiving_before = receiving.transactions.clone();
    let side = |account: &Account, kind: TransactionType, amount: i64, exchange_rate: i64| {
        Transaction::new_cash_transfer_side(
            account.id.clone(),
            account.cash_asset_id(),
            kind,
            date,
            amount,
            exchange_rate,
            note.clone(),
            transfer_id.to_string(),
        )
    };
    let sent = side(&sending, TransactionType::TransferOut, amount, 1_000_000)?;
    // TRF-072 — the receiving account gets the amount, converted and rounded down.
    let received = side(
        &receiving,
        TransactionType::TransferIn,
        received_amount,
        exchange_rate,
    )?;
    let sent = sending.place_cash_transfer_side(transfer_id, sent)?;
    let received = receiving.place_cash_transfer_side(transfer_id, received)?;
    Ok(StagedTransfer {
        parts: vec![sent, received],
        sending,
        receiving,
        sending_before,
        receiving_before,
    })
}
