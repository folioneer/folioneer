//! AGT-066 — a management fee named by what an agent typed: the account and the asset found
//! by their names, the fee recorded through the rules of the window.

use crate::context::account::{AccountError, AgentRecording};
use crate::use_cases::shared::name_lookup::find_by_name;
use crate::use_cases::transaction::shared::{
    code_of, marked_by_agent, refusal_from_account, refusal_from_lookup, Recorded, Refusal,
};
use jiff::civil::Date;

use super::error::{ManagementFeeError, ManagementFeeTask};
use super::ManagementFeeUseCase;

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

impl ManagementFeeUseCase {
    /// AGT-066 — a management fee: the account and the asset found by what was typed, the
    /// fee recorded through the rules of the window, unless the holding's schedule already
    /// generated the fee of its period (AGT-067).
    pub async fn record_named(&self, fee: ManagementFee, today: Date) -> Result<Recorded, Refusal> {
        let found = find_by_name(
            &*self.account_service,
            &*self.asset_service,
            &fee.account,
            &fee.asset,
        )
        .await
        .map_err(|error| refusal_from_lookup(&error))?;
        let date = fee.date.unwrap_or(today);
        let generated = self
            .generated_on(&found.account_id, &found.asset_id, date)
            .await?;
        if generated {
            return Err(Refusal {
                code: "GeneratedFeeExists".to_string(),
                message: "the holding's fee schedule already generated the fee of this period: ask to change that fee with request_change instead".to_string(),
            });
        }
        self.record_management_fee_entry(
            &found.account_id,
            found.asset_id.clone(),
            date,
            fee.percent,
            fee.resulting_quantity,
            fee.note,
        )
        .await
        .map(|transaction| Recorded {
            transaction: Box::new(transaction),
            account_name: found.account_name,
            currency: found.currency,
            asset_reference: Some(found.asset_reference),
            zero_cost: false,
        })
        .map_err(|error| refusal_from_management_fee(&error))
    }

    /// AGT-066 — whether the holding's schedule generated the fee of `date`'s period, and the
    /// account still holds it.
    async fn generated_on(
        &self,
        account_id: &str,
        asset_id: &str,
        date: Date,
    ) -> Result<bool, Refusal> {
        let deduction = self
            .fee_schedules
            .deduction_id_on(account_id, asset_id, date)
            .await
            // Its only failure here is the database's, already logged.
            .map_err(|_| refusal_from_account(&AccountError::DatabaseError))?;
        let Some(id) = deduction else {
            return Ok(false);
        };
        self.account_service
            .get_transaction_by_id(&id)
            .await
            .map(|held| held.is_some())
            .map_err(|error| refusal_from_account(&error))
    }

    /// AGT-049 — `recorded`, a fee an agent named, marked with the agent and its session;
    /// undone when the mark cannot be written.
    pub async fn mark_by_agent(
        &self,
        recorded: Recorded,
        mark: &AgentRecording,
    ) -> Result<Recorded, Refusal> {
        marked_by_agent(&*self.account_service, &*self.asset_service, recorded, mark).await
    }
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
