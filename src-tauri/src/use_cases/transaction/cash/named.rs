//! A deposit or a withdrawal named by what a person typed (CLI-027, AGT-044, AGT-072): the
//! account found by its name, the cash moved or previewed through the rules of the window.

use crate::context::account::{AgentRecording, RecordingOp};
use crate::use_cases::transaction::shared::{
    find_account_by_name, marked_by_agent, refusal_from_account, refusal_from_lookup, told,
    Previewed, Recorded, Refusal,
};

use super::CashUseCase;

/// A deposit or a withdrawal as typed: cash of the account, so no asset and no quantity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CashAmount {
    /// The account's name as typed.
    pub account: String,
    /// The date, or `None` for today.
    pub date: Option<String>,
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

impl CashUseCase {
    /// CLI-027 — a deposit or a withdrawal: the account found by its name, the cash moved
    /// through the rules of the window.
    pub async fn record_named(
        &self,
        cash: CashAmount,
        way: Cash,
        today: &str,
    ) -> Result<Recorded, Refusal> {
        let account = find_account_by_name(&*self.account_service, &cash.account)
            .await
            .map_err(|error| refusal_from_lookup(&error))?;
        let date = cash.date.unwrap_or_else(|| today.to_string());
        let recorded = match way {
            Cash::PaidIn => {
                self.record_deposit(&account.id, date, cash.amount, cash.note)
                    .await
            }
            Cash::TakenOut => {
                self.record_withdrawal(&account.id, date, cash.amount, cash.note)
                    .await
            }
        };
        recorded
            .map(|transaction| Recorded {
                transaction: Box::new(transaction),
                account_name: account.name,
                currency: account.currency,
                asset_reference: None,
                zero_cost: false,
            })
            .map_err(|error| refusal_from_account(&error))
    }

    /// AGT-072 — a deposit or a withdrawal previewed on the account named, as `record_named`
    /// records it.
    pub async fn preview_named(
        &self,
        cash: CashAmount,
        way: Cash,
        today: &str,
    ) -> Result<Previewed, Refusal> {
        let account = find_account_by_name(&*self.account_service, &cash.account)
            .await
            .map_err(|error| refusal_from_lookup(&error))?;
        let date = cash.date.unwrap_or_else(|| today.to_string());
        let op = match way {
            Cash::PaidIn => RecordingOp::Deposit {
                date: date.clone(),
                amount: cash.amount,
                note: cash.note,
            },
            Cash::TakenOut => RecordingOp::Withdrawal {
                date: date.clone(),
                amount: cash.amount,
                note: cash.note,
            },
        };
        let previewed = self
            .preview_cash(&account.id, op)
            .await
            .map_err(|error| refusal_from_account(&error))?;
        Ok(told(
            &*self.account_service,
            &*self.asset_service,
            previewed,
            account.name,
            account.currency,
            date,
        )
        .await)
    }

    /// AGT-049 — `recorded`, a deposit or a withdrawal an agent named, marked with the agent
    /// and its session; undone when the mark cannot be written.
    pub async fn mark_by_agent(
        &self,
        recorded: Recorded,
        mark: &AgentRecording,
    ) -> Result<Recorded, Refusal> {
        marked_by_agent(&*self.account_service, &*self.asset_service, recorded, mark).await
    }
}
