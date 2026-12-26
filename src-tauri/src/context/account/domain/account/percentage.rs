//! What a management fee takes from a holding and what an interest adds to it (FEE-021 to
//! FEE-029, INT-021, INT-022): a percentage of what is held on the day, or a quantity.

use crate::context::account::domain::EntryDate;
use jiff::civil::Date;
use serde::Serialize;
use specta::Type;

use super::{Account, Transaction};
use crate::context::account::error::AccountError;

/// 100 %, in micro-percent.
const HUNDRED_PERCENT: i64 = 100_000_000;

/// FEE-021 / INT-021 — a percentage above 0 and at most 100, in micro-percent
/// (1% = 1_000_000).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Percentage(i64);

impl Percentage {
    /// The percentage of `micros`; one out of its bounds is refused.
    pub fn new(micros: i64) -> Result<Self, AccountError> {
        if micros <= 0 {
            return Err(AccountError::PercentageNotPositive);
        }
        if micros > HUNDRED_PERCENT {
            return Err(AccountError::PercentageAboveHundred);
        }
        Ok(Self(micros))
    }

    /// FEE-022a / FEE-041 / INT-022 — `floor(quantity × percentage ÷ periods)`: one division,
    /// so one flooring. A whole percentage is one period.
    fn share_of(self, quantity: i64, periods: i64) -> i64 {
        (quantity as i128 * self.0 as i128 / (HUNDRED_PERCENT as i128 * periods.max(1) as i128))
            as i64
    }
}

/// INT-021 — how an interest is entered: a percentage of what is held, or the units credited.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InterestAmount {
    /// A percentage of what the account holds on the day.
    Percent(Percentage),
    /// The units credited (micro-units).
    Quantity(i64),
}

impl InterestAmount {
    /// INT-021 — exactly one of the two given, each within its bounds.
    pub fn entered(
        percent_micros: Option<i64>,
        quantity_micros: Option<i64>,
    ) -> Result<Self, AccountError> {
        match (percent_micros, quantity_micros) {
            (Some(percent_micros), None) => Percentage::new(percent_micros).map(Self::Percent),
            (None, Some(quantity)) if quantity <= 0 => Err(AccountError::QuantityNotPositive),
            (None, Some(quantity)) => Ok(Self::Quantity(quantity)),
            _ => Err(AccountError::InterestAmountInvalid),
        }
    }
}

/// What a one-off management fee entered by its resulting quantity removes (FEE-028/029).
/// Quantities read as decimal text (TRX-024B); the percentage is in micro-percent
/// (1% = 1_000_000), floored.
#[derive(Debug, Serialize, Clone, PartialEq, Eq, Type)]
pub struct ManagementFeeRemoval {
    /// Quantity held as of the fee's date.
    #[serde(serialize_with = "crate::shared::domain::quantity::as_text")]
    #[specta(type = String)]
    pub held_quantity: i64,
    /// Quantity the fee removes: held minus resulting, exactly.
    #[serde(serialize_with = "crate::shared::domain::quantity::as_text")]
    #[specta(type = String)]
    pub removed_quantity: i64,
    /// Share of the holding the removal represents.
    pub percent_micros: i64,
}

impl Account {
    /// FEE-022 / FEE-041 — the units a fee of `percentage` over `periods` removes from the
    /// holding of `asset_id` on `date`.
    pub(crate) fn management_fee_share(
        &self,
        asset_id: &str,
        date: Date,
        percentage: Percentage,
        periods: i64,
    ) -> i64 {
        percentage.share_of(self.holding_quantity_as_of(asset_id, date), periods)
    }

    /// FEE-028 — what a one-off management fee removes when it is entered as the quantity
    /// `asset_id` should hold after it, as of `date`: the held quantity minus the resulting
    /// one, exactly. Rejects a date outside the transaction bounds (TRX-020) before
    /// replaying, then a resulting quantity below zero or not strictly below the held
    /// quantity.
    pub fn management_fee_removal(
        &self,
        asset_id: &str,
        date: EntryDate,
        resulting_quantity: i64,
    ) -> Result<ManagementFeeRemoval, AccountError> {
        Transaction::validate_date(date)?;
        if resulting_quantity < 0 {
            return Err(AccountError::ResultingQuantityNegative);
        }
        let held_quantity = self.holding_quantity_as_of(asset_id, date.date());
        if resulting_quantity >= held_quantity {
            return Err(AccountError::ResultingQuantityNotBelowHeld { held_quantity });
        }
        let removed_quantity = held_quantity - resulting_quantity;
        let percent_micros =
            (removed_quantity as i128 * HUNDRED_PERCENT as i128 / held_quantity as i128) as i64;
        Ok(ManagementFeeRemoval {
            held_quantity,
            removed_quantity,
            percent_micros,
        })
    }

    /// INT-022 — the units an interest of `amount` credits to `asset_id` on `date`.
    pub(crate) fn interest_credited(
        &self,
        asset_id: &str,
        date: Date,
        amount: InterestAmount,
    ) -> i64 {
        match amount {
            InterestAmount::Quantity(quantity) => quantity,
            // The cash line's balance moves with Purchase/Sell/Dividend transactions
            // whose asset_id is NOT the cash asset, so its percent base comes from the
            // dedicated cash replay, not the per-asset holding replay (INT-023).
            InterestAmount::Percent(percentage) if crate::core::cash::is_cash_asset(asset_id) => {
                percentage.share_of(Self::cash_balance_as_of(&self.transactions, date), 1)
            }
            InterestAmount::Percent(percentage) => {
                percentage.share_of(self.holding_quantity_as_of(asset_id, date), 1)
            }
        }
    }
}

#[cfg(test)]
#[path = "percentage_tests.rs"]
mod tests;
