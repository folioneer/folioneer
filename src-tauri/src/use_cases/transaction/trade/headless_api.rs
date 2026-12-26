//! The trade use case for the AI agent and the command line (CLI-011, CLI-012,
//! AGT-044, AGT-072): what `api.rs` is to the window, with the account and the asset by their
//! names.

use crate::context::account::EntryDate;
use jiff::civil::Date;

use super::error::{OpenHoldingError, OpenHoldingTask};
use super::{OpeningBalanceDraft, TradeUseCase};
use crate::context::account::TradeOp;
use crate::shared::domain::iso_date::iso_text;
use crate::use_cases::shared::by_name::ByName;
use crate::use_cases::transaction::shared::{
    code_of, refusal_from_account, Previewed, Recorded, Refusal,
};

/// What the user typed to name the account and the asset, and the shared values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    /// The account's name as typed.
    pub account: String,
    /// The asset's name or reference as typed.
    pub asset: String,
    /// The date, or `None` for today.
    pub date: Option<Date>,
    /// Quantity on the stored scale of a non-cash asset (TRX-024).
    pub quantity: i64,
}

/// A purchase or a sale's money side: a unit price or the broker's all-in total.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TradeAmount {
    /// Unit price in the asset's currency (micro-units).
    Price(i64),
    /// All-in total in the account's currency (micro-units).
    Total(i64),
}

/// A purchase or a sale as typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trade {
    /// Account, asset, date and quantity.
    pub target: Target,
    /// Unit price or total.
    pub amount: TradeAmount,
    /// Fees in the account's currency (micro-units).
    pub fees: i64,
    /// Exchange rate (micro-units), as given (TRX-014).
    pub rate: Option<i64>,
    /// Optional note.
    pub note: Option<String>,
}

/// An opening balance, a purchase or a sale as typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TradeAsked {
    /// An opening balance: quantity and total cost.
    Open {
        /// Account, asset, date and quantity.
        target: Target,
        /// What the position cost in all, in the account's currency (micro-units).
        total_cost: i64,
        /// Exchange rate (micro-units), as given (TRX-014).
        rate: Option<i64>,
    },
    /// A purchase.
    Buy(Trade),
    /// A sale.
    Sell(Trade),
}

impl TradeAsked {
    /// What names the account and the asset, the date and the quantity.
    fn target(&self) -> &Target {
        match self {
            Self::Open { target, .. } => target,
            Self::Buy(trade) | Self::Sell(trade) => &trade.target,
        }
    }
}

/// CLI-011 / CLI-012 — records an opening balance, a purchase or a sale of the asset named, in
/// the account named, through the rules of the window. `today` is the date used when none is
/// given.
pub async fn record_named_trade(
    by_name: &ByName,
    uc: &TradeUseCase,
    asked: TradeAsked,
    today: Date,
) -> Result<Recorded, Refusal> {
    let target = asked.target();
    let found = by_name
        .holding(&target.account, &target.asset, target.date, today)
        .await?;
    let account = found.account;
    // TRX-065 — the core says whether an opening balance calls for the warning.
    let zero_cost = match &asked {
        TradeAsked::Open {
            target,
            total_cost,
            rate,
        } => uc
            .validate_opening_balance_draft(&OpeningBalanceDraft {
                account_id: account.id.clone(),
                asset_id: found.asset_id.clone(),
                date: iso_text(account.date.date()),
                quantity: target.quantity,
                total_cost: Some(*total_cost),
                exchange_rate: *rate,
            })
            .await
            .is_ok_and(|preview| preview.zero_cost),
        TradeAsked::Buy(_) | TradeAsked::Sell(_) => false,
    };
    let transaction = match asked {
        TradeAsked::Open {
            target,
            total_cost,
            rate,
        } => uc
            .open_holding(
                &account.id,
                found.asset_id,
                account.date,
                target.quantity,
                total_cost,
                rate,
            )
            .await
            .map_err(|error| refusal_from_open(&error))?,
        TradeAsked::Buy(trade) => {
            let (unit_price, total) = split(&trade);
            uc.buy_holding(
                &account.id,
                found.asset_id,
                account.date,
                trade.target.quantity,
                unit_price,
                trade.rate,
                trade.fees,
                total,
                trade.note,
            )
            .await
            .map_err(|error| refusal_from_account(&error))?
        }
        TradeAsked::Sell(trade) => {
            let (unit_price, total) = split(&trade);
            uc.sell_holding(
                &account.id,
                found.asset_id,
                account.date,
                trade.target.quantity,
                unit_price,
                trade.rate,
                trade.fees,
                total,
                trade.note,
            )
            .await
            .map_err(|error| refusal_from_account(&error))?
        }
    };
    Ok(Recorded {
        transaction: Box::new(transaction),
        account_name: account.name,
        currency: account.currency,
        asset_reference: Some(found.asset_reference),
        zero_cost,
    })
}

/// AGT-072 — what `record_named_trade` would do, nothing written: the same lookups and checks,
/// and the account on the evening of the date without the recording and with it.
pub async fn preview_named_trade(
    by_name: &ByName,
    uc: &TradeUseCase,
    asked: TradeAsked,
    today: Date,
) -> Result<Previewed, Refusal> {
    let target = asked.target();
    let found = by_name
        .holding(&target.account, &target.asset, target.date, today)
        .await?;
    let account = found.account;
    let previewed = match asked {
        TradeAsked::Open {
            target,
            total_cost,
            rate,
        } => uc
            .preview_opening(
                &account.id,
                found.asset_id,
                account.date,
                target.quantity,
                total_cost,
                rate,
            )
            .await
            .map_err(|error| refusal_from_open(&error))?,
        TradeAsked::Buy(trade) => uc
            .preview_buy(&account.id, &found.asset_id, trade.rate, |rate| {
                trade_op(&trade, &found.asset_id, account.date, rate)
            })
            .await
            .map_err(|error| refusal_from_account(&error))?,
        TradeAsked::Sell(trade) => uc
            .preview_sell(&account.id, &found.asset_id, trade.rate, |rate| {
                trade_op(&trade, &found.asset_id, account.date, rate)
            })
            .await
            .map_err(|error| refusal_from_account(&error))?,
    };
    Ok(uc
        .told(previewed, account.name, account.currency, account.date)
        .await?)
}

/// A purchase or a sale as the account records it, at `date` on `asset_id` and at the rate
/// checked.
fn trade_op(trade: &Trade, asset_id: &str, date: EntryDate, exchange_rate: i64) -> TradeOp {
    let (unit_price, total_amount) = split(trade);
    TradeOp {
        asset_id: asset_id.to_string(),
        date,
        quantity: trade.target.quantity,
        unit_price,
        exchange_rate,
        fees: trade.fees,
        total_amount,
        note: trade.note.clone(),
    }
}

/// The unit price and the typed total the recording command takes: a total leaves the unit
/// price to the core (TRX-060, SEL-050).
fn split(trade: &Trade) -> (i64, Option<i64>) {
    match trade.amount {
        TradeAmount::Price(price) => (price, None),
        TradeAmount::Total(total) => (0, Some(total)),
    }
}

/// CLI-021 — an opening balance's rejection keeps its code; the sentence is the command line's.
fn refusal_from_open(error: &OpenHoldingError) -> Refusal {
    match error {
        OpenHoldingError::Account(error) => refusal_from_account(error),
        OpenHoldingError::UseCase(task) => Refusal {
            code: code_of(task),
            message: match task {
                OpenHoldingTask::AssetNotFound => "the asset no longer exists".to_string(),
                OpenHoldingTask::ArchivedAsset => "the asset is archived".to_string(),
                OpenHoldingTask::OpeningBalanceOnCashAsset => {
                    "an opening balance cannot be recorded on cash".to_string()
                }
            },
        },
    }
}

#[cfg(test)]
#[path = "headless_api_tests.rs"]
mod tests;
