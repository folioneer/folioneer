//! AGT-065E to AGT-065H — a cash transfer an agent records, previews and corrects: cash moved
//! from one account's cash to another's (TRF-070), its two sides as one.

use crate::context::account::EntryDate;
use std::sync::Arc;

use serde_json::{json, Value};

use crate::context::account::{account_by_id, Transaction, TransactionView, WriteOffReason};
use crate::core::BACKEND;
use crate::use_cases::transaction::correction::{ensure_taken, Change};
use crate::use_cases::transaction::transfer::{
    correct_recorded_cash_transfer, preview_named_cash_transfer, preview_recorded_cash_transfer,
    record_named_cash_transfer, recorded_transfer, refusal_from_transfer, CashTransferByName,
    CashTransferEntry, NamedTransfer, TransferSide,
};

use super::transfer::{marked_by, previewed_on_both};
use super::{
    amount, as_json, figure, note, optional_date, portfolio_unreadable, session_limit_reached,
    spawn_until_recorded, text, today, AgentTools, Granted, Refusal,
};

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
        let asked = cash_transfer_of(arguments)?;
        let mark = marked_by(granted);
        let (by_name, transfer) = (Arc::clone(&self.by_name), Arc::clone(&self.transfer));
        // AGT-049 — once started, the transfer and its marks run to their end.
        let NamedTransfer {
            outcome: sides,
            sending,
            receiving,
            ..
        } = spawn_until_recorded(async move {
            record_named_cash_transfer(&by_name, &transfer, asked, today(), &mark).await
        })
        .await
        .map_err(|error| {
            tracing::error!(target: BACKEND, err = ?error, "agent cash transfer: the task ended early");
            portfolio_unreadable()
        })??;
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
        let asked = cash_transfer_of(arguments)?;
        let previewed =
            preview_named_cash_transfer(&self.by_name, &self.transfer, asked, today()).await?;
        previewed_on_both(self, previewed, false).await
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
            correct_recorded_cash_transfer(&transfer, &transfer_id, entry).await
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
        let date = entry.date;
        let previewed = preview_recorded_cash_transfer(&self.transfer, transfer_id, entry)
            .await
            .map_err(|error| refusal_from_transfer(&error))?;
        let previewed = NamedTransfer {
            outcome: previewed,
            sending,
            receiving,
            asset_reference: None,
            date: date.date(),
        };
        previewed_on_both(self, previewed, true).await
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
        let recorded = recorded_transfer(&self.transfer, transfer_id)
            .await
            .map_err(|error| refusal_from_transfer(&error))?;
        let entry = CashTransferEntry {
            date: EntryDate::new(change.correction.date.unwrap_or(recorded.date), today()),
            amount: change.amount.unwrap_or(recorded.quantity_sent),
            exchange_rate: Some(change.correction.rate.unwrap_or(recorded.exchange_rate)),
            note: change.correction.note.or(recorded.note),
        };
        Ok((recorded.from_account_id, recorded.to_account_id, entry))
    }

    /// The account `account_id` as a preview names it.
    async fn side(&self, account_id: &str) -> Result<TransferSide, Refusal> {
        match account_by_id(&self.account_service, account_id).await {
            Ok(Some(account)) => Ok(account.into()),
            unread => {
                tracing::error!(target: BACKEND, account_id = %account_id, err = ?unread.err(), "cash transfer preview: the account could not be read");
                Err(portfolio_unreadable())
            }
        }
    }
}

/// AGT-065E — a cash transfer read as `record_cash_transfer` reads it.
fn cash_transfer_of(arguments: &Value) -> Result<CashTransferByName, Refusal> {
    Ok(CashTransferByName {
        from: text(arguments, "from")?.to_string(),
        to: text(arguments, "to")?.to_string(),
        date: optional_date(arguments, "date")?,
        amount: amount(arguments, "amount")?,
        rate: figure(arguments, "rate")?,
        note: note(arguments)?,
    })
}

/// The two sides as an agent reads a transaction.
fn shown(sides: &[Transaction]) -> Vec<TransactionView> {
    sides.iter().map(TransactionView::from).collect()
}
