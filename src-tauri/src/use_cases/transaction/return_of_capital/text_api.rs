//! The return of capital's use case for a text surface, the AI agent (AGT-065I, AGT-072): what
//! `api.rs` is to the window, with the account and the asset by their names.

use jiff::civil::Date;

use super::error::{ReturnOfCapitalError, ReturnOfCapitalTask};
use super::ReturnOfCapitalUseCase;
use crate::use_cases::shared::by_name::ByName;
use crate::use_cases::transaction::shared::{
    code_of, refusal_from_account, Previewed, Recorded, Refusal,
};

/// A return of capital as typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReturnOfCapitalPaid {
    /// The account's name as typed.
    pub account: String,
    /// The name or reference, as typed, of the asset that paid it back.
    pub asset: String,
    /// The date, or `None` for today.
    pub date: Option<Date>,
    /// The total received (micro-units): in the asset's currency, or in the account's with a
    /// rate of one (ROC-010).
    pub amount: i64,
    /// Exchange rate from the total's currency to the account's (micro-units), as given
    /// (TRX-014).
    pub rate: Option<i64>,
    /// Optional note.
    pub note: Option<String>,
}

/// AGT-065I — records a return of capital of the asset named, on the account named.
pub async fn record_named_return_of_capital(
    by_name: &ByName,
    uc: &ReturnOfCapitalUseCase,
    paid: ReturnOfCapitalPaid,
    today: Date,
) -> Result<Recorded, Refusal> {
    let found = by_name
        .holding(&paid.account, &paid.asset, paid.date, today)
        .await?;
    let transaction = uc
        .record_return_of_capital(
            &found.account.id,
            found.asset_id,
            found.account.date,
            paid.amount,
            paid.rate,
            paid.note,
        )
        .await
        .map_err(|error| refusal_from_return_of_capital(&error))?;
    Ok(Recorded {
        transaction: Box::new(transaction),
        account_name: found.account.name,
        currency: found.account.currency,
        asset_reference: Some(found.asset_reference),
        zero_cost: false,
    })
}

/// AGT-072 — a return of capital previewed, as `record_named_return_of_capital` records it.
pub async fn preview_named_return_of_capital(
    by_name: &ByName,
    uc: &ReturnOfCapitalUseCase,
    paid: ReturnOfCapitalPaid,
    today: Date,
) -> Result<Previewed, Refusal> {
    let found = by_name
        .holding(&paid.account, &paid.asset, paid.date, today)
        .await?;
    let account = found.account;
    let previewed = uc
        .preview_return_of_capital(
            &account.id,
            found.asset_id,
            account.date,
            paid.amount,
            paid.rate,
            paid.note,
        )
        .await
        .map_err(|error| refusal_from_return_of_capital(&error))?;
    Ok(uc
        .told(previewed, account.name, account.currency, account.date)
        .await?)
}

/// A return of capital's rejection keeps its code; the sentence is the text surface's.
fn refusal_from_return_of_capital(error: &ReturnOfCapitalError) -> Refusal {
    match error {
        ReturnOfCapitalError::Account(error) => refusal_from_account(error),
        ReturnOfCapitalError::UseCase(task) => Refusal {
            code: code_of(task),
            message: match task {
                ReturnOfCapitalTask::AssetNotFound => "the asset no longer exists".to_string(),
                ReturnOfCapitalTask::ReturnOfCapitalOnCashAsset => {
                    "a return of capital cannot be recorded on cash".to_string()
                }
            },
        },
    }
}

#[cfg(test)]
#[path = "text_api_tests.rs"]
mod tests;
