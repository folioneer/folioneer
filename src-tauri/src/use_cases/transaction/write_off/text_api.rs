//! The write-off use case for a text surface, the AI agent (AGT-065, AGT-072): what `api.rs` is
//! to the window, with the account and the asset by their names.

use jiff::civil::Date;

use super::error::{WriteOffError, WriteOffTask};
use super::WriteOffUseCase;
use crate::context::account::WriteOffReason;
use crate::use_cases::shared::by_name::ByName;
use crate::use_cases::transaction::shared::{
    code_of, refusal_from_account, Previewed, Recorded, Refusal,
};

/// A write-off as typed: a quantity that left a holding without proceeds (WOF-020).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WriteOff {
    /// The account's name as typed.
    pub account: String,
    /// The asset's name or reference as typed.
    pub asset: String,
    /// The date, or `None` for today.
    pub date: Option<Date>,
    /// The quantity that left, on the stored scale of a non-cash asset (TRX-024).
    pub quantity: i64,
    /// Why it left.
    pub reason: WriteOffReason,
    /// Optional note.
    pub note: Option<String>,
}

/// AGT-065 — records a write-off of the asset named, in the account named.
pub async fn record_named_write_off(
    by_name: &ByName,
    uc: &WriteOffUseCase,
    write_off: WriteOff,
    today: Date,
) -> Result<Recorded, Refusal> {
    let found = by_name
        .holding(&write_off.account, &write_off.asset, write_off.date, today)
        .await?;
    let transaction = uc
        .record_write_off(
            &found.account.id,
            found.asset_id,
            found.account.date,
            write_off.quantity,
            write_off.reason,
            write_off.note,
        )
        .await
        .map_err(|error| refusal_from_write_off(&error))?;
    Ok(Recorded {
        transaction: Box::new(transaction),
        account_name: found.account.name,
        currency: found.account.currency,
        asset_reference: Some(found.asset_reference),
        zero_cost: false,
    })
}

/// AGT-072 — a write-off previewed, as `record_named_write_off` records it.
pub async fn preview_named_write_off(
    by_name: &ByName,
    uc: &WriteOffUseCase,
    write_off: WriteOff,
    today: Date,
) -> Result<Previewed, Refusal> {
    let found = by_name
        .holding(&write_off.account, &write_off.asset, write_off.date, today)
        .await?;
    let account = found.account;
    let previewed = uc
        .preview_write_off(
            &account.id,
            found.asset_id,
            account.date,
            write_off.quantity,
            write_off.reason,
            write_off.note,
        )
        .await
        .map_err(|error| refusal_from_write_off(&error))?;
    Ok(uc
        .told(previewed, account.name, account.currency, account.date)
        .await?)
}

/// AGT-065 — a rejection of a write-off keeps its code.
fn refusal_from_write_off(error: &WriteOffError) -> Refusal {
    match error {
        WriteOffError::Account(error) => refusal_from_account(error),
        WriteOffError::UseCase(task) => Refusal {
            code: code_of(task),
            message: match task {
                WriteOffTask::AssetNotFound => "the asset no longer exists".to_string(),
                WriteOffTask::ArchivedAsset => {
                    "the asset is archived: unarchive it to write it off".to_string()
                }
            },
        },
    }
}
