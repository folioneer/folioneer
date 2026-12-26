//! The share exchange for the AI agent (AGT-065B, AGT-072): what `api.rs` is to the window, with
//! the account and the two assets by their names.

use crate::context::account::EntryDate;
use jiff::civil::Date;

use super::{
    AgentShareExchangeError, ShareExchangeError, ShareExchangeRequest, ShareExchangeTask,
    ShareExchangeUseCase,
};
use crate::context::account::{AgentRecording, FractionPart, ShareExchangePreview, Transaction};
use crate::use_cases::shared::by_name::ByName;
use crate::use_cases::shared::name_lookup::NamedTarget;
use crate::use_cases::transaction::shared::{code_of, refusal_from_account, Refusal};

/// A share exchange as typed.
#[derive(Debug, Clone)]
pub struct ShareExchangeByName {
    /// The account's name as typed.
    pub account: String,
    /// The name or reference of the asset given up, as typed.
    pub given: String,
    /// The name or reference of the asset received, as typed.
    pub received: String,
    /// The date, or `None` for today.
    pub date: Option<Date>,
    /// The quantity given up, on the stored scale (TRX-024).
    pub quantity_given: i64,
    /// The quantity received, on the stored scale (TRX-024).
    pub quantity_received: i64,
    /// The cash paid with the shares, if any (SHX-021).
    pub cash: Option<i64>,
    /// The rate of the cash to the account's currency.
    pub cash_rate: Option<i64>,
    /// The value of the shares received, if given (SHX-021).
    pub value: Option<i64>,
    /// The rate of that value to the account's currency.
    pub value_rate: Option<i64>,
    /// Optional note.
    pub note: Option<String>,
    /// SHX-010B — a spin-off: the original kept, no quantity given up.
    pub spin_off: bool,
    /// SHX-010B — a spin-off's percentage of the original's cost (millionths of a percent).
    pub spin_off_percentage: Option<i64>,
    /// FRA-024 — a fraction of the shares received sold for cash, recorded with it.
    pub fraction: Option<FractionPart>,
}

/// What a share exchange did or would do, with what it was asked by name.
#[derive(Debug)]
pub struct NamedShareExchange<T> {
    /// What was recorded, or the preview.
    pub outcome: T,
    /// The account, with the asset given up.
    pub given: NamedTarget,
    /// The account, with the asset received.
    pub received: NamedTarget,
    /// The date typed, or today.
    pub date: Date,
}

/// AGT-065B — records the share exchange under the agent's mark, each part marked.
pub async fn record_named_share_exchange(
    by_name: &ByName,
    uc: &ShareExchangeUseCase,
    asked: ShareExchangeByName,
    today: Date,
    mark: &AgentRecording,
) -> Result<NamedShareExchange<Vec<Transaction>>, Refusal> {
    let (given, received, request) = named(by_name, asked, today).await?;
    let date = request.date;
    let outcome = uc
        .record_share_exchange_by_agent(&given.account_id, request, mark)
        .await
        .map_err(|error| refusal_from_agent_share_exchange(&error))?;
    Ok(NamedShareExchange {
        outcome,
        given,
        received,
        date: date.date(),
    })
}

/// AGT-072 — the share exchange previewed as `record_named_share_exchange` records it, nothing
/// written.
pub async fn preview_named_share_exchange(
    by_name: &ByName,
    uc: &ShareExchangeUseCase,
    asked: ShareExchangeByName,
    today: Date,
) -> Result<NamedShareExchange<ShareExchangePreview>, Refusal> {
    let (given, received, request) = named(by_name, asked, today).await?;
    let date = request.date;
    let outcome = uc
        .preview_share_exchange(&given.account_id, request)
        .await
        .map_err(|error| refusal_from_share_exchange(&error))?;
    Ok(NamedShareExchange {
        outcome,
        given,
        received,
        date: date.date(),
    })
}

/// The account and the two assets found by name, and the request the exchange takes.
async fn named(
    by_name: &ByName,
    asked: ShareExchangeByName,
    today: Date,
) -> Result<(NamedTarget, NamedTarget, ShareExchangeRequest), Refusal> {
    let given = by_name.holding_named(&asked.account, &asked.given).await?;
    let received = by_name
        .holding_named(&asked.account, &asked.received)
        .await?;
    let request = ShareExchangeRequest {
        asset_given_id: given.asset_id.clone(),
        asset_received_id: received.asset_id.clone(),
        date: EntryDate::new(asked.date.unwrap_or(today), today),
        quantity_given: asked.quantity_given,
        quantity_received: asked.quantity_received,
        cash_paid: asked.cash,
        cash_rate: asked.cash_rate,
        value_received: asked.value,
        value_rate: asked.value_rate,
        note: asked.note,
        spin_off: asked.spin_off,
        spin_off_percentage: asked.spin_off_percentage,
        fraction: asked.fraction,
    };
    Ok((given, received, request))
}

/// AGT-049 — a share exchange refused, or not written with its marks.
fn refusal_from_agent_share_exchange(error: &AgentShareExchangeError) -> Refusal {
    match error {
        AgentShareExchangeError::Refused(error) => refusal_from_share_exchange(error),
        AgentShareExchangeError::NotRecorded => Refusal {
            code: "NotRecorded".to_string(),
            message:
                "the share exchange could not be recorded and marked as an agent's, so nothing was recorded: try again"
                    .to_string(),
        },
    }
}

/// AGT-065B — the share exchange's refusals keep their codes (CLI-021).
fn refusal_from_share_exchange(error: &ShareExchangeError) -> Refusal {
    match error {
        ShareExchangeError::Account(error) => refusal_from_account(error),
        ShareExchangeError::UseCase(task) => Refusal {
            code: code_of(task),
            message: match task {
                ShareExchangeTask::AssetNotFound => "the asset no longer exists".to_string(),
                ShareExchangeTask::ArchivedAsset => {
                    "the asset is archived: unarchive it to exchange it".to_string()
                }
                ShareExchangeTask::ShareExchangeOfCash => {
                    "cash is not exchanged: give the cash paid as cash".to_string()
                }
            },
        },
    }
}
