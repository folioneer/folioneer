//! The cash use case for a text surface, the AI agent and the command line (CLI-027, AGT-044,
//! AGT-072): what `api.rs` is to the window, with the account by its name.

use jiff::civil::Date;

use super::CashUseCase;
use crate::context::account::RecordingOp;
use crate::use_cases::shared::by_name::{ByName, Refusal};
use crate::use_cases::transaction::shared::{Previewed, Recorded};

/// A deposit or a withdrawal as typed: cash of the account, so no asset and no quantity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CashAmount {
    /// The account's name as typed.
    pub account: String,
    /// The date, or `None` for today.
    pub date: Option<Date>,
    /// The amount in the account's currency (micro-units).
    pub amount: i64,
    /// Optional note.
    pub note: Option<String>,
}

/// Which way cash moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cash {
    /// A deposit (CSH-022).
    PaidIn,
    /// A withdrawal (CSH-032).
    TakenOut,
}

/// CLI-027 — records a deposit or a withdrawal on the account named.
pub async fn record_cash(
    by_name: &ByName,
    uc: &CashUseCase,
    cash: CashAmount,
    way: Cash,
    today: Date,
) -> Result<Recorded, Refusal> {
    let account = by_name.account(&cash.account, cash.date, today).await?;
    let transaction = match way {
        Cash::PaidIn => {
            uc.record_deposit(&account.id, account.date, cash.amount, cash.note)
                .await?
        }
        Cash::TakenOut => {
            uc.record_withdrawal(&account.id, account.date, cash.amount, cash.note)
                .await?
        }
    };
    Ok(Recorded {
        transaction: Box::new(transaction),
        account_name: account.name,
        currency: account.currency,
        asset_reference: None,
        zero_cost: false,
    })
}

/// AGT-072 — a deposit or a withdrawal previewed on the account named, as `record_cash`
/// records it.
pub async fn preview_cash(
    by_name: &ByName,
    uc: &CashUseCase,
    cash: CashAmount,
    way: Cash,
    today: Date,
) -> Result<Previewed, Refusal> {
    let account = by_name.account(&cash.account, cash.date, today).await?;
    let date = account.date;
    let (amount, note) = (cash.amount, cash.note);
    let op = match way {
        Cash::PaidIn => RecordingOp::Deposit { date, amount, note },
        Cash::TakenOut => RecordingOp::Withdrawal { date, amount, note },
    };
    let previewed = uc.preview_cash(&account.id, op).await?;
    Ok(uc
        .told(previewed, account.name, account.currency, date)
        .await?)
}
