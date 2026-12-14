//! A cash transfer between two accounts: recorded, corrected and previewed as one (TRF-070 to
//! TRF-075), by the window or by an agent.

use super::*;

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
        Ok(staged.into_preview())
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
        Ok(staged.into_preview())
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

    /// Both accounts with the sides of the cash transfer `transfer_id` placed from
    /// `figures`, checked and their cash replayed (TRF-071 to TRF-074), nothing written.
    async fn stage_cash_transfer(
        &self,
        transfer_id: &str,
        from_account_id: &str,
        to_account_id: &str,
        figures: CashTransferFigures,
    ) -> Result<StagedTransfer, AccountError> {
        if from_account_id == to_account_id {
            return Err(AccountError::TransferToSameAccount);
        }
        let sending = load_account(&*self.account_repo, from_account_id).await?;
        let receiving = load_account(&*self.account_repo, to_account_id).await?;
        stage_cash_on(transfer_id, sending, receiving, figures)
    }
}

/// Both accounts, as loaded, with the sides of the cash transfer `transfer_id` placed from
/// `figures`, checked and their cash replayed under the guard (TRF-071 to TRF-074), nothing
/// written. A correction keeps each side's identity.
fn stage_cash_on(
    transfer_id: &str,
    mut sending: Account,
    mut receiving: Account,
    figures: CashTransferFigures,
) -> Result<StagedTransfer, AccountError> {
    // PFL-033 — a transfer links two accounts of one profile.
    if sending.profile_id != receiving.profile_id {
        return Err(AccountError::TransferAcrossProfiles);
    }
    let received_amount = figures.received();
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
            date.clone(),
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
