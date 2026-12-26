//! A management fee for the AI agent (AGT-066): what `api.rs` is to the window, with the account
//! and the asset by their names.

use jiff::civil::Date;

use super::{AgentManagementFeeError, ManagementFeeError, ManagementFeeTask, ManagementFeeUseCase};
use crate::use_cases::shared::by_name::ByName;
use crate::use_cases::transaction::shared::{code_of, refusal_from_account, Recorded, Refusal};

/// A management fee as typed; exactly one of the two figures is given (FEE-021).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManagementFee {
    /// The account's name as typed.
    pub account: String,
    /// The charged asset's name or reference as typed.
    pub asset: String,
    /// The date, or `None` for today.
    pub date: Option<Date>,
    /// The share of what is held removed (micro-percent, FEE-022).
    pub percent: Option<i64>,
    /// What the holding holds after the fee, on the stored scale (TRX-024, FEE-028).
    pub resulting_quantity: Option<i64>,
    /// Optional note.
    pub note: Option<String>,
}

/// AGT-066 — a management fee on the holding named, recorded through the rules of the window,
/// unless the holding's schedule already generated the fee of its period (AGT-067).
pub async fn record_named_management_fee(
    by_name: &ByName,
    uc: &ManagementFeeUseCase,
    fee: ManagementFee,
    today: Date,
) -> Result<Recorded, Refusal> {
    let found = by_name
        .holding(&fee.account, &fee.asset, fee.date, today)
        .await?;
    let account = found.account;
    uc.record_by_agent(
        &account.id,
        found.asset_id,
        account.date,
        fee.percent,
        fee.resulting_quantity,
        fee.note,
    )
    .await
    .map(|transaction| Recorded {
        transaction: Box::new(transaction),
        account_name: account.name,
        currency: account.currency,
        asset_reference: Some(found.asset_reference),
        zero_cost: false,
    })
    .map_err(|error| match error {
        AgentManagementFeeError::Refused(error) => refusal_from_management_fee(&error),
        AgentManagementFeeError::GeneratedFeeExists => Refusal {
            code: "GeneratedFeeExists".to_string(),
            message: "the holding's fee schedule already generated the fee of this period: ask to change that fee with request_change instead".to_string(),
        },
    })
}

/// AGT-066 — a rejection of a management fee keeps its code.
fn refusal_from_management_fee(error: &ManagementFeeError) -> Refusal {
    match error {
        ManagementFeeError::Account(error) => refusal_from_account(error),
        ManagementFeeError::UseCase(task) => Refusal {
            code: code_of(task),
            message: match task {
                ManagementFeeTask::AssetNotFound => "the asset no longer exists".to_string(),
                ManagementFeeTask::AssetNotHeld => {
                    "nothing of this asset is held in the account".to_string()
                }
                ManagementFeeTask::ManagementFeeOnCashAsset => {
                    "a management fee cannot be taken from cash".to_string()
                }
            },
        },
    }
}
