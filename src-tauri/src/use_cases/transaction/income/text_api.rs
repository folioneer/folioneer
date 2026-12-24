//! The income use case for a text surface, the AI agent and the command line (AGT-063, AGT-066,
//! AGT-072): what `api.rs` is to the window, with the account and the asset by their names.

use jiff::civil::Date;

use super::error::{DividendError, DividendTask, InterestError, InterestTask};
use super::IncomeUseCase;
use crate::shared::domain::quantity::stored_quantity;
use crate::use_cases::shared::by_name::ByName;
use crate::use_cases::transaction::shared::{
    code_of, refusal_from_account, Previewed, Recorded, Refusal,
};

const MICRO: i64 = 1_000_000;

/// A dividend as typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DividendAmount {
    /// The account's name as typed.
    pub account: String,
    /// The paying asset's name or reference as typed.
    pub asset: String,
    /// The date, or `None` for today.
    pub date: Option<Date>,
    /// The amount received, in the asset's currency (micro-units).
    pub amount: i64,
    /// Exchange rate from the asset's currency to the account's (micro-units), or `None`
    /// for 1 (CLI-014).
    pub rate: Option<i64>,
    /// Optional note.
    pub note: Option<String>,
}

/// Interest as typed: a credit to a held asset, or to the account's cash when no asset is
/// named (INT-023); exactly one of the two figures is given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InterestCredit {
    /// The account's name as typed.
    pub account: String,
    /// The asset's name or reference as typed; `None` for the account's cash.
    pub asset: Option<String>,
    /// The date, or `None` for today.
    pub date: Option<Date>,
    /// The share of what is held credited (micro-percent, INT-022).
    pub percent: Option<i64>,
    /// The quantity credited, as decimal text (TRX-024B).
    pub quantity: Option<String>,
    /// Optional note.
    pub note: Option<String>,
}

/// `command-line.md § holding dividend` — records a dividend of the paying asset named, on the
/// account named.
pub async fn record_named_dividend(
    by_name: &ByName,
    uc: &IncomeUseCase,
    dividend: DividendAmount,
    today: Date,
) -> Result<Recorded, Refusal> {
    let found = by_name
        .holding(&dividend.account, &dividend.asset, dividend.date, today)
        .await?;
    let transaction = uc
        .record_dividend(
            &found.account.id,
            found.asset_id,
            found.account.date,
            dividend.amount,
            dividend.rate.unwrap_or(MICRO),
            dividend.note,
        )
        .await
        .map_err(|error| refusal_from_dividend(&error))?;
    Ok(Recorded {
        transaction: Box::new(transaction),
        account_name: found.account.name,
        currency: found.account.currency,
        asset_reference: Some(found.asset_reference),
        zero_cost: false,
    })
}

/// AGT-072 — a dividend previewed, as `record_named_dividend` records it.
pub async fn preview_named_dividend(
    by_name: &ByName,
    uc: &IncomeUseCase,
    dividend: DividendAmount,
    today: Date,
) -> Result<Previewed, Refusal> {
    let found = by_name
        .holding(&dividend.account, &dividend.asset, dividend.date, today)
        .await?;
    let account = found.account;
    let previewed = uc
        .preview_dividend(
            &account.id,
            found.asset_id,
            account.date,
            dividend.amount,
            dividend.rate.unwrap_or(MICRO),
            dividend.note,
        )
        .await
        .map_err(|error| refusal_from_dividend(&error))?;
    Ok(uc
        .told(previewed, account.name, account.currency, account.date)
        .await?)
}

/// AGT-066 — records interest on the asset named, or on the account's cash when none is
/// (INT-023).
pub async fn record_named_interest(
    by_name: &ByName,
    uc: &IncomeUseCase,
    interest: InterestCredit,
    today: Date,
) -> Result<Recorded, Refusal> {
    let (account, asset_id, asset_reference) = match &interest.asset {
        Some(asset) => {
            let found = by_name
                .holding(&interest.account, asset, interest.date, today)
                .await?;
            (found.account, found.asset_id, Some(found.asset_reference))
        }
        None => {
            let account = by_name
                .account(&interest.account, interest.date, today)
                .await?;
            let cash = uc
                .cash_line(&account.id, &account.currency)
                .await
                .map_err(|error| refusal_from_account(&error))?;
            (account, cash, None)
        }
    };
    // INT-023 — on the account's cash line the credit is money, in its own scale.
    let credited = interest
        .quantity
        .as_deref()
        .map(|text| stored_quantity(&asset_id, text))
        .transpose()
        .map_err(|error| refusal_from_account(&error.into()))?;
    let transaction = uc
        .record_interest(
            &account.id,
            asset_id,
            account.date,
            interest.percent,
            credited,
            interest.note,
        )
        .await
        .map_err(|error| refusal_from_interest(&error))?;
    Ok(Recorded {
        transaction: Box::new(transaction),
        account_name: account.name,
        currency: account.currency,
        asset_reference,
        zero_cost: false,
    })
}

/// CLI-021 — a dividend's rejection keeps its code; the sentence is the command line's.
fn refusal_from_dividend(error: &DividendError) -> Refusal {
    match error {
        DividendError::Account(error) => refusal_from_account(error),
        DividendError::UseCase(task) => Refusal {
            code: code_of(task),
            message: match task {
                DividendTask::AssetNotFound => "the asset no longer exists".to_string(),
                DividendTask::AssetNotHeld => {
                    "the asset was not held in the account on that date".to_string()
                }
                DividendTask::DividendOnCashAsset => {
                    "a dividend cannot be recorded on cash".to_string()
                }
            },
        },
    }
}

/// AGT-066 — a rejection of interest keeps its code.
fn refusal_from_interest(error: &InterestError) -> Refusal {
    match error {
        InterestError::Account(error) => refusal_from_account(error),
        InterestError::UseCase(task) => Refusal {
            code: code_of(task),
            message: match task {
                InterestTask::AssetNotFound => "the asset no longer exists".to_string(),
                // AGT-066A — the refusal says how to fix it.
                InterestTask::InterestNotEligible => {
                    "the asset bears no interest: the owner marks it interest-bearing when editing the asset in the window, or the interest goes to the cash".to_string()
                }
                InterestTask::AssetNotHeld => {
                    "nothing of this asset is held in the account".to_string()
                }
            },
        },
    }
}

#[cfg(test)]
#[path = "text_api_tests.rs"]
mod tests;
