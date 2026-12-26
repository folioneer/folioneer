//! AGT-063, AGT-066 — the dividend and the interest an agent records, and the dividend it
//! previews (AGT-072): the account and the asset by their names, through the income use case.

use std::sync::Arc;

use serde_json::Value;

use crate::context::account::AmountPaid;
use crate::use_cases::transaction::income::{self, DividendAmount, InterestCredit};
use crate::use_cases::transaction::shared::Previewed;

use super::{
    amount, figure, note, optional_date, optional_text, quantity_as_written, text, today,
    AgentTools, Granted, Refusal,
};

/// DIV-029 — an amount an asset paid, the currency it is said in and its rate.
pub(super) fn paid(arguments: &Value) -> Result<AmountPaid, Refusal> {
    Ok(AmountPaid::new(
        amount(arguments, "amount")?,
        payment_currency(arguments)?,
        figure(arguments, "rate")?,
    ))
}

/// The currency an amount paid is said in, its letters' case ignored; none when it is not said.
pub(super) fn payment_currency(arguments: &Value) -> Result<Option<String>, Refusal> {
    Ok(optional_text(arguments, "currency")?.map(|said| said.trim().to_uppercase()))
}

/// A dividend: the account, the paying asset, what it paid and the date.
fn dividend_of(arguments: &Value) -> Result<DividendAmount, Refusal> {
    Ok(DividendAmount {
        account: text(arguments, "account")?.to_string(),
        asset: text(arguments, "asset")?.to_string(),
        date: optional_date(arguments, "date")?,
        paid: paid(arguments)?,
        note: note(arguments)?,
    })
}

/// AGT-066 — interest. Neither and both figures are refused by the window's rules (INT-021).
fn interest_of(arguments: &Value) -> Result<InterestCredit, Refusal> {
    let (percent, quantity) = (
        figure(arguments, "percent")?,
        quantity_as_written(arguments, "quantity")?,
    );
    Ok(InterestCredit {
        account: text(arguments, "account")?.to_string(),
        asset: optional_text(arguments, "asset")?,
        date: optional_date(arguments, "date")?,
        percent,
        quantity,
        note: note(arguments)?,
    })
}

impl AgentTools {
    /// AGT-044 — records the dividend the agent named, marked as the agent's (AGT-049).
    pub(super) async fn record_dividend(
        &self,
        granted: &Granted,
        arguments: &Value,
    ) -> Result<Value, Refusal> {
        let asked = dividend_of(arguments)?;
        let (by_name, uc) = (Arc::clone(&self.by_name), Arc::clone(&self.income));
        self.record_marked(granted, move |today| async move {
            income::record_named_dividend(&by_name, &uc, asked, today).await
        })
        .await
    }

    /// AGT-072 — the dividend previewed, recording nothing.
    pub(super) async fn preview_dividend(&self, inner: &Value) -> Result<Previewed, Refusal> {
        income::preview_named_dividend(&self.by_name, &self.income, dividend_of(inner)?, today())
            .await
            .map_err(Refusal::from)
    }

    /// AGT-066 — records the interest the agent named, marked as the agent's (AGT-049); it is
    /// not previewed (AGT-072).
    pub(super) async fn record_interest(
        &self,
        granted: &Granted,
        arguments: &Value,
    ) -> Result<Value, Refusal> {
        let asked = interest_of(arguments)?;
        let (by_name, uc) = (Arc::clone(&self.by_name), Arc::clone(&self.income));
        self.record_marked(granted, move |today| async move {
            income::record_named_interest(&by_name, &uc, asked, today).await
        })
        .await
    }
}
