//! AGT-065E to AGT-065H — a cash transfer an agent records, previews and corrects: cash moved
//! from one account's cash to another's (TRF-070), its two sides as one.

use std::sync::Arc;

use serde_json::{json, Value};

use crate::context::account::{Account, Transaction, TransactionView, WriteOffReason};
use crate::core::BACKEND;
use crate::use_cases::transaction::holding_transaction::{ensure_taken, Change};
use crate::use_cases::transfer::CashTransferEntry;

use super::transfer::{marked_by, previewed_on_both, refusal_from_agent_transfer, Side};
use super::{
    amount, as_json, figure, note, optional_text, portfolio_unreadable, refusal_from_transfer,
    session_limit_reached, spawn_until_recorded, text, today, AgentTools, Granted, Refusal,
};

impl From<Account> for Side {
    fn from(account: Account) -> Self {
        Self {
            account_id: account.id,
            account_name: account.name,
            currency: account.currency,
        }
    }
}

impl AgentTools {
    /// AGT-065E / AGT-065F — records a cash transfer through the window's (TRF-070 to
    /// TRF-073), both sides marked with the agent and its session.
    pub(super) async fn record_cash_transfer(
        &self,
        granted: &Granted,
        arguments: &Value,
    ) -> Result<Value, Refusal> {
        // AGT-065F — each side takes a place of the session's limit.
        if !granted.may_record(2) {
            return Err(session_limit_reached());
        }
        let (sending, receiving, entry) = self.cash_transfer_named(arguments).await?;
        let mark = marked_by(granted);
        let transfer = Arc::clone(&self.transfer);
        let (from_id, to_id) = (sending.account_id.clone(), receiving.account_id.clone());
        // AGT-049 — once started, the transfer and its marks run to their end.
        let sides = spawn_until_recorded(async move {
            transfer
                .record_cash_transfer_by_agent(&from_id, &to_id, entry, &mark)
                .await
        })
        .await
        .map_err(|error| {
            tracing::error!(target: BACKEND, err = ?error, "agent cash transfer: the task ended early");
            portfolio_unreadable()
        })?
        .map_err(|error| refusal_from_agent_transfer(&error))?;
        for _ in &sides {
            granted.count_marked_transaction();
        }
        self.tell_recordings(granted).await;
        tracing::info!(target: BACKEND, session = granted.session_id, "agent recorded a cash transfer");
        as_json(&json!({
            "status": "recorded",
            "transactions": shown(&sides),
            "from": sending.account_name,
            "from_currency": sending.currency,
            "to": receiving.account_name,
            "to_currency": receiving.currency,
        }))
    }

    /// AGT-065H — what `record_cash_transfer` would do, nothing written: the two sides with no
    /// id and each account on the evening of the date without the transfer and with it.
    pub(super) async fn preview_cash_transfer(&self, arguments: &Value) -> Result<Value, Refusal> {
        let (sending, receiving, entry) = self.cash_transfer_named(arguments).await?;
        let date = entry.date.clone();
        let previewed = self
            .transfer
            .preview_cash_transfer_on_accounts(&sending.account_id, &receiving.account_id, entry)
            .await
            .map_err(|error| refusal_from_transfer(&error))?;
        previewed_on_both(
            &self.recorder,
            previewed,
            &sending,
            &receiving,
            &date,
            false,
        )
        .await
    }

    /// AGT-065G — corrects both sides of the cash transfer `transfer_id` (TRF-074): what
    /// `change` does not give stays as recorded.
    pub(super) async fn correct_cash_transfer(
        &self,
        granted: &Granted,
        transfer_id: String,
        change: Change,
        reason: Option<WriteOffReason>,
    ) -> Result<Value, Refusal> {
        let (_, _, entry) = self.changed(&transfer_id, change, reason).await?;
        let transfer = Arc::clone(&self.transfer);
        let sides = spawn_until_recorded(async move {
            transfer.correct_cash_transfer(&transfer_id, entry).await
        })
        .await
        .map_err(|error| {
            tracing::error!(target: BACKEND, err = ?error, "agent correcting a cash transfer: the task ended early");
            portfolio_unreadable()
        })?
        .map_err(|error| refusal_from_transfer(&error))?;
        self.tell_recordings(granted).await;
        tracing::info!(target: BACKEND, session = granted.session_id, "agent corrected a cash transfer");
        as_json(&json!({ "status": "corrected", "transactions": shown(&sides) }))
    }

    /// AGT-065H — what `correct_cash_transfer` would do, nothing written: the two sides as
    /// corrected, their ids kept, and each account as it stands and with the correction.
    pub(super) async fn preview_cash_transfer_correction(
        &self,
        transfer_id: &str,
        change: Change,
        reason: Option<WriteOffReason>,
    ) -> Result<Value, Refusal> {
        let (from_id, to_id, entry) = self.changed(transfer_id, change, reason).await?;
        let (sending, receiving) = (self.side(&from_id).await?, self.side(&to_id).await?);
        let date = entry.date.clone();
        let previewed = self
            .transfer
            .preview_cash_transfer_correction_on_accounts(transfer_id, entry)
            .await
            .map_err(|error| refusal_from_transfer(&error))?;
        previewed_on_both(&self.recorder, previewed, &sending, &receiving, &date, true).await
    }

    /// The cash transfer `transfer_id` with what `change` gives in place of what is recorded,
    /// the rate included (AGT-055, AGT-065G), and its sending and receiving accounts.
    async fn changed(
        &self,
        transfer_id: &str,
        change: Change,
        reason: Option<WriteOffReason>,
    ) -> Result<(String, String, CashTransferEntry), Refusal> {
        ensure_taken(&change, reason, &["amount", "rate"])?;
        let recorded = self
            .transfer
            .get_transfer(transfer_id)
            .await
            .map_err(|error| refusal_from_transfer(&error))?;
        let entry = CashTransferEntry {
            date: change.correction.date.unwrap_or(recorded.date),
            amount: change.amount.unwrap_or(recorded.quantity_sent),
            exchange_rate: Some(change.correction.rate.unwrap_or(recorded.exchange_rate)),
            note: change.correction.note.or(recorded.note),
        };
        Ok((recorded.from_account_id, recorded.to_account_id, entry))
    }

    /// The account `account_id` as a preview names it.
    async fn side(&self, account_id: &str) -> Result<Side, Refusal> {
        match self.account_service.get_by_id(account_id).await {
            Ok(Some(account)) => Ok(account.into()),
            unread => {
                tracing::error!(target: BACKEND, account_id = %account_id, err = ?unread.err(), "cash transfer preview: the account could not be read");
                Err(portfolio_unreadable())
            }
        }
    }

    /// AGT-065E — a cash transfer read as `record_cash_transfer` reads it, its two accounts
    /// found by name.
    async fn cash_transfer_named(
        &self,
        arguments: &Value,
    ) -> Result<(Side, Side, CashTransferEntry), Refusal> {
        let (from, to) = (text(arguments, "from")?, text(arguments, "to")?);
        let entry = CashTransferEntry {
            date: optional_text(arguments, "date")?.unwrap_or_else(today),
            amount: amount(arguments, "amount")?,
            exchange_rate: figure(arguments, "rate")?,
            note: note(arguments)?,
        };
        let (sending, receiving) = self.recorder.find_accounts_by_name(from, to).await?;
        Ok((sending.into(), receiving.into(), entry))
    }
}

/// The two sides as an agent reads a transaction.
fn shown(sides: &[Transaction]) -> Vec<TransactionView> {
    sides.iter().map(TransactionView::from).collect()
}
