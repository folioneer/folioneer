//! The transfer for the AI agent (AGT-065A, AGT-065E, AGT-072): what `api.rs` is to the window,
//! with the two accounts and the asset by their names.

use crate::context::account::EntryDate;
use jiff::civil::Date;

use super::{
    AgentTransferError, AskedReplacement, CashReplacement, CashTransferEntry, Replacement,
    ReplacementError, TransferError, TransferFigures, TransferTask, TransferUseCase,
};
use crate::context::account::{
    Account, AgentRecording, Transaction, TransferPreview, TransferView,
};
use crate::use_cases::shared::by_name::ByName;
use crate::use_cases::shared::name_lookup::NamedTarget;
use crate::use_cases::transaction::shared::{code_of, refusal_from_account, Refusal};

/// AGT-065A — a transfer as typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransferByName {
    /// The sending account's name as typed.
    pub from: String,
    /// The receiving account's name as typed.
    pub to: String,
    /// The asset's name or reference as typed.
    pub asset: String,
    /// The date, or `None` for today.
    pub date: Option<Date>,
    /// The quantity sent, on the stored scale (TRX-024).
    pub quantity: i64,
    /// The quantity received, or `None` for the quantity sent (TRF-021).
    pub received: Option<i64>,
    /// The rate between the accounts' currencies, or `None` for the one TRF-022 takes.
    pub rate: Option<i64>,
    /// Optional note.
    pub note: Option<String>,
}

/// AGT-065E — a cash transfer as typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CashTransferByName {
    /// The sending account's name as typed.
    pub from: String,
    /// The receiving account's name as typed.
    pub to: String,
    /// The date, or `None` for today.
    pub date: Option<Date>,
    /// The amount in the sending account's currency (micro-units).
    pub amount: i64,
    /// The rate between the accounts' currencies, or `None` for the one TRF-022 takes.
    pub rate: Option<i64>,
    /// Optional note.
    pub note: Option<String>,
}

/// One of the two accounts of a transfer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransferSide {
    /// The account's id.
    pub account_id: String,
    /// The account's name as stored.
    pub account_name: String,
    /// The account's currency.
    pub currency: String,
}

impl From<Account> for TransferSide {
    fn from(account: Account) -> Self {
        Self {
            account_id: account.id,
            account_name: account.name,
            currency: account.currency,
        }
    }
}

impl From<NamedTarget> for TransferSide {
    fn from(target: NamedTarget) -> Self {
        Self {
            account_id: target.account_id,
            account_name: target.account_name,
            currency: target.currency,
        }
    }
}

/// What a transfer did or would do, with what it was asked by name.
#[derive(Debug)]
pub struct NamedTransfer<T> {
    /// What was recorded, or the preview.
    pub outcome: T,
    /// The sending account.
    pub sending: TransferSide,
    /// The receiving account.
    pub receiving: TransferSide,
    /// The asset's reference; `None` for cash.
    pub asset_reference: Option<String>,
    /// The date typed, or today.
    pub date: Date,
}

/// AGT-065A — records the transfer under the agent's mark, each part marked.
pub async fn record_named_transfer(
    by_name: &ByName,
    uc: &TransferUseCase,
    asked: TransferByName,
    today: Date,
    mark: &AgentRecording,
) -> Result<NamedTransfer<Vec<Transaction>>, Refusal> {
    let (sending, receiving, figures) = holding_transfer(by_name, asked, today).await?;
    let date = figures.date;
    let outcome = uc
        .record_transfer_by_agent(
            &sending.account_id,
            &receiving.account_id,
            sending.asset_id.clone(),
            figures,
            mark,
        )
        .await
        .map_err(|error| refusal_from_agent_transfer(&error))?;
    Ok(NamedTransfer {
        outcome,
        asset_reference: Some(sending.asset_reference.clone()),
        sending: sending.into(),
        receiving,
        date: date.date(),
    })
}

/// AGT-072 — the transfer previewed as `record_named_transfer` records it, nothing written.
pub async fn preview_named_transfer(
    by_name: &ByName,
    uc: &TransferUseCase,
    asked: TransferByName,
    today: Date,
) -> Result<NamedTransfer<TransferPreview>, Refusal> {
    let (sending, receiving, figures) = holding_transfer(by_name, asked, today).await?;
    let date = figures.date;
    let outcome = uc
        .preview_transfer(
            &sending.account_id,
            &receiving.account_id,
            sending.asset_id.clone(),
            figures,
        )
        .await
        .map_err(|error| refusal_from_transfer(&error))?;
    Ok(NamedTransfer {
        outcome,
        asset_reference: Some(sending.asset_reference.clone()),
        sending: sending.into(),
        receiving,
        date: date.date(),
    })
}

/// AGT-065E — records the cash transfer under the agent's mark, both sides marked.
pub async fn record_named_cash_transfer(
    by_name: &ByName,
    uc: &TransferUseCase,
    asked: CashTransferByName,
    today: Date,
    mark: &AgentRecording,
) -> Result<NamedTransfer<Vec<Transaction>>, Refusal> {
    let (sending, receiving, entry) = cash_transfer(by_name, asked, today).await?;
    let date = entry.date;
    let outcome = uc
        .record_cash_transfer_by_agent(&sending.account_id, &receiving.account_id, entry, mark)
        .await
        .map_err(|error| refusal_from_agent_transfer(&error))?;
    Ok(NamedTransfer {
        outcome,
        sending,
        receiving,
        asset_reference: None,
        date: date.date(),
    })
}

/// AGT-065H — the cash transfer previewed as `record_named_cash_transfer` records it, nothing
/// written.
pub async fn preview_named_cash_transfer(
    by_name: &ByName,
    uc: &TransferUseCase,
    asked: CashTransferByName,
    today: Date,
) -> Result<NamedTransfer<TransferPreview>, Refusal> {
    let (sending, receiving, entry) = cash_transfer(by_name, asked, today).await?;
    let date = entry.date;
    let outcome = uc
        .preview_cash_transfer_on_accounts(&sending.account_id, &receiving.account_id, entry)
        .await
        .map_err(|error| refusal_from_transfer(&error))?;
    Ok(NamedTransfer {
        outcome,
        sending,
        receiving,
        asset_reference: None,
        date: date.date(),
    })
}

/// AGT-065G — the transfer recorded, both its sides.
pub async fn recorded_transfer(
    uc: &TransferUseCase,
    transfer_id: &str,
) -> Result<TransferView, TransferError> {
    uc.get_transfer(transfer_id).await
}

/// AGT-065G — corrects both sides of a cash transfer (TRF-074).
pub async fn correct_recorded_cash_transfer(
    uc: &TransferUseCase,
    transfer_id: &str,
    entry: CashTransferEntry,
) -> Result<Vec<Transaction>, TransferError> {
    uc.correct_cash_transfer(transfer_id, entry).await
}

/// AGT-065H — what `correct_recorded_cash_transfer` would do, nothing written.
pub async fn preview_recorded_cash_transfer(
    uc: &TransferUseCase,
    transfer_id: &str,
    entry: CashTransferEntry,
) -> Result<TransferPreview, TransferError> {
    uc.preview_cash_transfer_correction_on_accounts(transfer_id, entry)
        .await
}

/// AGT-090 — the transfer four transactions stand for, checked, nothing written.
pub async fn transfer_in_place_of(
    uc: &TransferUseCase,
    four: Vec<Transaction>,
    rate: Option<i64>,
) -> Result<Replacement, ReplacementError> {
    uc.ask_replacement(four, rate).await
}

/// AGT-096 — the cash transfer a withdrawal and a deposit stand for, checked, nothing written.
pub async fn cash_transfer_in_place_of(
    uc: &TransferUseCase,
    two: Vec<Transaction>,
) -> Result<CashReplacement, ReplacementError> {
    uc.ask_cash_replacement(two).await
}

/// AGT-091, AGT-093 — writes the transfer in place of the transactions `asked` names, marked
/// when an agent replaces its own; `None` when one of them changed since.
pub async fn replace_with_asked(
    uc: &TransferUseCase,
    asked: &AskedReplacement,
    mark: Option<&AgentRecording>,
) -> Result<Option<Vec<Transaction>>, TransferError> {
    uc.replace_asked(asked, mark).await
}

/// AGT-065A — the sending account with the asset, the receiving account, and the figures the
/// transfer takes.
async fn holding_transfer(
    by_name: &ByName,
    asked: TransferByName,
    today: Date,
) -> Result<(NamedTarget, TransferSide, TransferFigures), Refusal> {
    let sending = by_name.holding_named(&asked.from, &asked.asset).await?;
    let receiving = by_name.account_named(&asked.to).await?;
    let figures = TransferFigures {
        date: EntryDate::new(asked.date.unwrap_or(today), today),
        quantity_sent: asked.quantity,
        quantity_received: asked.received.unwrap_or(asked.quantity),
        exchange_rate: asked.rate,
        note: asked.note,
    };
    Ok((sending, receiving.into(), figures))
}

/// AGT-065E — the two accounts, and the entry the cash transfer takes.
async fn cash_transfer(
    by_name: &ByName,
    asked: CashTransferByName,
    today: Date,
) -> Result<(TransferSide, TransferSide, CashTransferEntry), Refusal> {
    let sending = by_name.account_named(&asked.from).await?;
    let receiving = by_name.account_named(&asked.to).await?;
    let entry = CashTransferEntry {
        date: EntryDate::new(asked.date.unwrap_or(today), today),
        amount: asked.amount,
        exchange_rate: asked.rate,
        note: asked.note,
    };
    Ok((sending.into(), receiving.into(), entry))
}

/// AGT-049 — a transfer refused, or not written with its marks.
fn refusal_from_agent_transfer(error: &AgentTransferError) -> Refusal {
    match error {
        AgentTransferError::Refused(error) => refusal_from_transfer(error),
        AgentTransferError::NotRecorded => Refusal {
            code: "NotRecorded".to_string(),
            message:
                "the transfer could not be recorded and marked as an agent's, so nothing was recorded: try again"
                    .to_string(),
        },
    }
}

/// AGT-065A / AGT-090 — the transfer's refusals keep their codes (CLI-021).
pub fn refusal_from_transfer(error: &TransferError) -> Refusal {
    match error {
        TransferError::Account(error) => refusal_from_account(error),
        TransferError::UseCase(task) => Refusal {
            code: code_of(task),
            message: match task {
                TransferTask::AssetNotFound => "the asset no longer exists".to_string(),
                TransferTask::ArchivedAsset => {
                    "the asset is archived: unarchive it to transfer it".to_string()
                }
                TransferTask::TransferOfCash => {
                    "cash is moved with record_cash_transfer".to_string()
                }
            },
        },
    }
}
