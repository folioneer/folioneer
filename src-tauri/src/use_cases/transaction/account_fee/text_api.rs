//! The account fee use case for a text surface, the AI agent (AGT-060, AGT-072): what `api.rs`
//! is to the window, with the account by its name.

use jiff::civil::Date;

use super::AccountFeeUseCase;
use crate::use_cases::shared::by_name::{ByName, Refusal};
use crate::use_cases::transaction::shared::{Previewed, Recorded};

/// An Account Fee as typed: cash of the account, so no asset and no quantity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeeAmount {
    /// The account's name as typed.
    pub account: String,
    /// The date, or `None` for today.
    pub date: Option<Date>,
    /// The amount debited, in the account's currency (micro-units).
    pub amount: i64,
    /// Which fee it is; optional.
    pub note: Option<String>,
}

/// AGT-060 — records an Account Fee on the account named.
pub async fn record_named_fee(
    by_name: &ByName,
    uc: &AccountFeeUseCase,
    fee: FeeAmount,
    today: Date,
) -> Result<Recorded, Refusal> {
    let account = by_name.account(&fee.account, fee.date, today).await?;
    let transaction = uc
        .record_account_fee(&account.id, account.date, fee.amount, fee.note)
        .await?;
    Ok(Recorded {
        transaction: Box::new(transaction),
        account_name: account.name,
        currency: account.currency,
        asset_reference: None,
        zero_cost: false,
    })
}

/// AGT-072 — an Account Fee previewed on the account named, as `record_named_fee` records it.
pub async fn preview_named_fee(
    by_name: &ByName,
    uc: &AccountFeeUseCase,
    fee: FeeAmount,
    today: Date,
) -> Result<Previewed, Refusal> {
    let account = by_name.account(&fee.account, fee.date, today).await?;
    let previewed = uc
        .preview_account_fee(&account.id, account.date, fee.amount, fee.note)
        .await?;
    Ok(uc
        .told(previewed, account.name, account.currency, account.date)
        .await?)
}
