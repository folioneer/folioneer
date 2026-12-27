use crate::context::account::domain::EntryDate;
use jiff::civil::Date;
use serde::Serialize;
use specta::Type;

use super::cost_basis::CarriedLot;
use super::transaction::{Transaction, TransactionType};
use crate::context::account::error::AccountError;
use crate::shared::domain::quantity::QUANTITY_UNIT;

const RATE_UNIT: i128 = 1_000_000;

/// A rate of one, in micros: what a share exchange within one currency takes (SHX-010,
/// SHX-011).
pub const RATE_OF_ONE: i64 = 1_000_000;

/// What a share exchange's parts are given from the cost given up (SHX-021, SHX-022): the
/// cash part's share of that cost and its realized result, and the cost the shares received
/// keep.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShareExchangeFigures {
    /// SHX-021 — the cash part's share of the cost given up; 0 without a cash part.
    pub cash_share: i64,
    /// SHX-021 — the cash credited minus its share of the cost; none without a cash part.
    pub cash_realized: Option<i64>,
    /// SHX-022 — the cost given up minus the cash part's share of it.
    pub cost_received: i64,
}

impl ShareExchangeFigures {
    /// SHX-021 / SHX-022 / SHX-024 — the figures of an exchange whose given side took
    /// `cost_given`, with the cash `cash` credited and the shares received worth `value`, both
    /// in the account's currency: the cash part takes `floor(cost × cash ÷ (cash + value))`.
    pub fn of(cost_given: i64, cash: Option<i64>, value: i64) -> Self {
        let Some(cash) = cash else {
            return Self {
                cash_share: 0,
                cash_realized: None,
                cost_received: cost_given,
            };
        };
        let whole = cash as i128 + value as i128;
        let share = if whole <= 0 {
            0
        } else {
            (cost_given as i128 * cash as i128 / whole) as i64
        };
        Self {
            cash_share: share,
            cash_realized: Some(cash - share),
            cost_received: cost_given - share,
        }
    }
}

/// SHX-021 — the value of the shares received in the account's currency: the value of one
/// share times the quantity received, rounded down, then converted at `rate`, rounded down,
/// as a purchase's total is (TRX-026).
pub fn value_of_shares_received(value_per_share: i64, quantity_received: i64, rate: i64) -> i64 {
    let value = value_per_share as i128 * quantity_received as i128 / QUANTITY_UNIT;
    crate::shared::domain::amount::saturate(value * rate as i128 / RATE_UNIT)
}

/// SHX-021 — the cash a cash part credits: the cash paid converted at `rate`, rounded down.
pub fn cash_credited(cash_paid: i64, rate: i64) -> i64 {
    crate::shared::domain::amount::saturate(cash_paid as i128 * rate as i128 / RATE_UNIT)
}

/// SHX-023 — the lots the shares received keep from the lots the given side took: each
/// lot's units scaled by the quantity received over the quantity given and its cost by the
/// cost received over the cost given up, both rounded down (a cost of 0 when the cost given
/// up is 0); a lot scaled to no unit is dropped, and what the roundings leave over goes to
/// the most recent lot, so the lots add up to the received side's quantity and cost.
pub fn lots_received(
    taken: &[CarriedLot],
    quantity_given: i64,
    quantity_received: i64,
    cost_given: i64,
    cost_received: i64,
) -> Vec<CarriedLot> {
    if taken.is_empty() || quantity_given <= 0 {
        return Vec::new();
    }
    let mut lots: Vec<CarriedLot> = taken
        .iter()
        .map(|lot| CarriedLot {
            quantity: (lot.quantity as i128 * quantity_received as i128 / quantity_given as i128)
                as i64,
            cost: if cost_given == 0 {
                0
            } else {
                (lot.cost as i128 * cost_received as i128 / cost_given as i128) as i64
            },
            ..lot.clone()
        })
        .collect();
    // A lot scaled to no unit leaves its cost to the most recent one.
    if lots.len() > 1 {
        let last = lots.pop();
        lots.retain(|lot| lot.quantity > 0);
        lots.extend(last);
    }
    let units: i128 = lots.iter().map(|lot| lot.quantity as i128).sum();
    let cost: i128 = lots.iter().map(|lot| lot.cost as i128).sum();
    if let Some(last) = lots.last_mut() {
        last.quantity = (last.quantity as i128 + quantity_received as i128 - units) as i64;
        last.cost = (last.cost as i128 + cost_received as i128 - cost) as i64;
    }
    lots
}

/// What a share exchange is recorded with once its value and rates are resolved (SHX-010,
/// SHX-011): figures in micro-units, quantities in hundred-millionths.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShareExchangeEntry {
    /// The asset given up.
    pub asset_given_id: String,
    /// The asset received.
    pub asset_received_id: String,
    /// The given asset's currency, the cash paid's (SHX-010).
    pub given_currency: String,
    /// The received asset's currency, the value's (SHX-011).
    pub received_currency: String,
    /// The day of the exchange (YYYY-MM-DD).
    pub date: EntryDate,
    /// The quantity given up.
    pub quantity_given: i64,
    /// The quantity received.
    pub quantity_received: i64,
    /// The cash paid in the given asset's currency, with its rate to the account's.
    pub cash_paid: Option<(i64, i64)>,
    /// The value of one share received in the received asset's currency, or none.
    pub value_received: Option<i64>,
    /// The rate of that value to the account's currency.
    pub value_rate: i64,
    /// Free text carried by every part.
    pub note: Option<String>,
    /// SHX-010B — a spin-off: the original is kept and no quantity is given up.
    pub spin_off: bool,
    /// SHX-010B — a spin-off's percentage of the original's cost moved, in millionths of a
    /// percent; none moves nothing.
    pub spin_off_percentage: Option<i64>,
    /// FRA-024 — the fraction of the shares received sold for cash, recorded with the exchange.
    pub fraction: Option<super::fraction::FractionPart>,
}

/// SHX-010B — 100 %, in millionths of a percent.
const HUNDRED_PERCENT: i64 = 100_000_000;

/// SHX-023A — the lots a spin-off brings under FIFO: one for each lot of the original, its
/// date and whether it came at no cost kept, `floor(its units × quantity received ÷ quantity
/// held)` units and the cost it gave (`given`, the given side's lots, each with its units held
/// and the cost it gave); what the roundings leave over goes to the most recent lot, so the
/// lots add up to the quantity received and the cost moved.
pub fn lots_of_a_spin_off(
    given: &[CarriedLot],
    quantity_received: i64,
    cost_moved: i64,
) -> Vec<CarriedLot> {
    let held: i128 = given.iter().map(|lot| lot.quantity as i128).sum();
    if held <= 0 {
        return Vec::new();
    }
    let mut lots: Vec<CarriedLot> = given
        .iter()
        .map(|lot| CarriedLot {
            acquired_on: lot.acquired_on,
            quantity: (lot.quantity as i128 * quantity_received as i128 / held) as i64,
            cost: lot.cost,
            free: lot.free,
        })
        .collect();
    let units: i64 = lots.iter().map(|lot| lot.quantity).sum();
    let cost: i64 = lots.iter().map(|lot| lot.cost).sum();
    if let Some(last) = lots.last_mut() {
        last.quantity += quantity_received - units;
        last.cost += cost_moved - cost;
    }
    lots
}

impl Transaction {
    /// Factory (SHX entity, SHX-010, SHX-011): the parts of the share exchange
    /// `share_exchange_id` in `account_id` — the given side, the received side and, with cash
    /// paid, the cash part. Their costs are the replay's (SHX-020 to SHX-022); the cash part
    /// credits the cash paid converted at its rate.
    #[expect(clippy::too_many_lines, reason = "not cut yet")]
    pub fn share_exchange_parts(
        share_exchange_id: &str,
        account_id: &str,
        entry: ShareExchangeEntry,
    ) -> Result<Vec<Transaction>, AccountError> {
        Transaction::validate_date(entry.date)?;
        if entry.spin_off {
            // SHX-010B — a spin-off gives up nothing, has no cash part, and its percentage is
            // above 0, at most 100, with at most four decimals.
            if entry.quantity_given != 0 {
                return Err(AccountError::SpinOffWithQuantityGiven);
            }
            if entry.cash_paid.is_some() {
                return Err(AccountError::SpinOffWithCash);
            }
            if let Some(percentage) = entry.spin_off_percentage {
                if percentage <= 0 || percentage > HUNDRED_PERCENT || percentage % 100 != 0 {
                    return Err(AccountError::SpinOffPercentageOutOfRange);
                }
            }
        } else {
            if entry.spin_off_percentage.is_some() {
                return Err(AccountError::SpinOffPercentageWithoutSpinOff);
            }
            Transaction::ensure_quantity(entry.quantity_given)?;
        }
        Transaction::ensure_quantity(entry.quantity_received)?;
        if entry.asset_given_id == entry.asset_received_id {
            return Err(AccountError::ShareExchangeSameAsset);
        }
        if entry.value_rate <= 0 {
            return Err(AccountError::ExchangeRateNotPositive);
        }
        Transaction::ensure_amount(entry.value_rate)?;
        if let Some(value) = entry.value_received {
            if value <= 0 {
                return Err(AccountError::UnitPriceNegative);
            }
            Transaction::ensure_amount(value)?;
            if value_of_shares_received(value, entry.quantity_received, entry.value_rate) <= 0 {
                return Err(AccountError::ShareExchangeValueConvertsToNothing);
            }
        }
        let cash = match entry.cash_paid {
            None => None,
            Some((paid, rate)) => {
                if paid <= 0 {
                    return Err(AccountError::TotalAmountNotPositive);
                }
                if rate <= 0 {
                    return Err(AccountError::ExchangeRateNotPositive);
                }
                Transaction::ensure_amount(paid)?;
                Transaction::ensure_amount(rate)?;
                if entry.value_received.is_none() {
                    return Err(AccountError::ShareExchangeValueMissing);
                }
                let credited = cash_credited(paid, rate);
                if credited <= 0 {
                    return Err(AccountError::ShareExchangeCashConvertsToNothing);
                }
                Transaction::ensure_amount(credited)?;
                Some((paid, rate, credited))
            }
        };
        // The parts are entered a microsecond apart, the given side first and the received
        // side last, so the order a session's recordings are read in is theirs (AGT-065B).
        let entered = chrono::Utc::now();
        let entered_at = |offset: i64| {
            (entered + chrono::Duration::microseconds(offset))
                .format("%Y-%m-%dT%H:%M:%S%.6fZ")
                .to_string()
        };
        // B7 — fresh parts, built here once their figures are checked; the replay costs them.
        let part = |kind: TransactionType, asset_id: &str, quantity: i64| Transaction {
            id: uuid::Uuid::new_v4().to_string(),
            account_id: account_id.to_string(),
            asset_id: asset_id.to_string(),
            transaction_type: kind,
            date: entry.date.date(),
            quantity,
            unit_price: 0,
            exchange_rate: RATE_OF_ONE,
            fees: 0,
            total_amount: 0,
            note: entry.note.clone(),
            realized_pnl: None,
            created_at: entered_at(match kind {
                TransactionType::ShareExchangeGiven => 0,
                TransactionType::ShareExchangeCash => 1,
                _ => 2,
            }),
            write_off_reason: None,
            transfer_id: None,
            added_deposit: false,
            split_factor: None,
            dividend_amount: None,
            dividend_currency: None,
            received_amount: None,
            received_currency: None,
            carried_lots: Vec::new(),
            share_exchange_id: Some(share_exchange_id.to_string()),
            value_received: None,
            spin_off_percentage: None,
            operation_group_id: None,
        };
        let mut received = part(
            TransactionType::ShareExchangeReceived,
            &entry.asset_received_id,
            entry.quantity_received,
        );
        received.exchange_rate = entry.value_rate;
        received.value_received = entry.value_received;
        let mut given = part(
            TransactionType::ShareExchangeGiven,
            &entry.asset_given_id,
            if entry.spin_off {
                0
            } else {
                entry.quantity_given
            },
        );
        if entry.spin_off {
            given.spin_off_percentage = entry.spin_off_percentage;
        }
        let mut parts = vec![given, received];
        if let Some((paid, rate, credited)) = cash {
            let mut cash = part(TransactionType::ShareExchangeCash, &entry.asset_given_id, 0);
            cash.unit_price = paid;
            cash.exchange_rate = rate;
            cash.total_amount = credited;
            parts.push(cash);
        }
        Ok(parts)
    }

    /// SHX-030 — this fresh part with the identity of the stored part of its type, when there
    /// is one: a correction keeps each part's id and the moment it was entered.
    pub fn keeping_the_identity_of(mut self, stored: &[Transaction]) -> Self {
        // FRA-031 — every part, a cash part the correction adds included, keeps the group.
        self.operation_group_id = stored.iter().find_map(|t| t.operation_group_id.clone());
        if let Some(part) = stored
            .iter()
            .find(|t| t.transaction_type == self.transaction_type)
        {
            self.id = part.id.clone();
            self.created_at = part.created_at.clone();
        }
        self
    }
}

/// A share exchange read as one from its parts (SHX-050): it is not stored on its own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct ShareExchangeView {
    /// Identifies the operation.
    pub share_exchange_id: String,
    /// The account holding both assets.
    pub account_id: String,
    /// The asset given up.
    pub asset_given_id: String,
    /// The asset received.
    pub asset_received_id: String,
    /// The day of the exchange.
    #[specta(type = String)]
    pub date: Date,
    /// The quantity given up (TRX-024).
    #[serde(serialize_with = "crate::shared::domain::quantity::as_text")]
    #[specta(type = String)]
    pub quantity_given: i64,
    /// The quantity received (TRX-024).
    #[serde(serialize_with = "crate::shared::domain::quantity::as_text")]
    #[specta(type = String)]
    pub quantity_received: i64,
    /// The cost given up, in the account's currency (micro-units).
    pub cost_given: i64,
    /// The cost the shares received keep, in the account's currency (micro-units).
    pub cost_received: i64,
    /// The cash paid, in the given asset's currency (micro-units); none without a cash part.
    pub cash_paid: Option<i64>,
    /// The rate of the cash paid to the account's currency (micros); none without cash.
    pub cash_rate: Option<i64>,
    /// The cash credited, in the account's currency; none without a cash part.
    pub cash_credited: Option<i64>,
    /// The cash part's share of the cost given up, in the account's currency (SHX-021); none
    /// without cash.
    pub cash_share: Option<i64>,
    /// The cash part's realized result, in the account's currency; none without cash.
    pub cash_realized: Option<i64>,
    /// The value of one share received, in the received asset's currency (micro-units).
    pub value_received: Option<i64>,
    /// The rate of that value to the account's currency (micros).
    pub value_rate: i64,
    /// The exchange's note.
    pub note: Option<String>,
    /// SHX-052A — whether this is a spin-off (its given side gives up no quantity).
    pub spin_off: bool,
    /// SHX-052A — a spin-off's percentage (millionths of a percent); none on an exchange that
    /// gives up shares, and on a spin-off given none.
    pub spin_off_percentage: Option<i64>,
    /// FRA-025 — in a preview, the Fraction recorded with it; none when it is read (SHX-050).
    pub fraction: Option<super::fraction::FractionView>,
}

impl ShareExchangeView {
    /// SHX-050 — the exchange `share_exchange_id` read from its parts; none when its given or
    /// its received side is missing.
    pub fn from_parts(share_exchange_id: &str, parts: &[Transaction]) -> Option<Self> {
        let of = |kind: TransactionType| {
            parts.iter().find(|part| {
                part.transaction_type == kind
                    && part.share_exchange_id.as_deref() == Some(share_exchange_id)
            })
        };
        let given = of(TransactionType::ShareExchangeGiven)?;
        let received = of(TransactionType::ShareExchangeReceived)?;
        let cash = of(TransactionType::ShareExchangeCash);
        Some(Self {
            share_exchange_id: share_exchange_id.to_string(),
            account_id: given.account_id.clone(),
            asset_given_id: given.asset_id.clone(),
            asset_received_id: received.asset_id.clone(),
            date: given.date,
            quantity_given: given.quantity,
            quantity_received: received.quantity,
            cost_given: given.total_amount,
            cost_received: received.total_amount,
            cash_paid: cash.map(|c| c.unit_price),
            cash_rate: cash.map(|c| c.exchange_rate),
            cash_credited: cash.map(|c| c.total_amount),
            // SHX-021 / SHX-022 — the cash part took what the received side does not keep.
            cash_share: cash.map(|_| given.total_amount - received.total_amount),
            cash_realized: cash.and_then(|c| c.realized_pnl),
            value_received: received.value_received,
            value_rate: received.exchange_rate,
            note: given.note.clone(),
            spin_off: given.is_spin_off_given(),
            spin_off_percentage: given.spin_off_percentage,
            fraction: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::account::domain::entered;
    use crate::shared::domain::iso_date::day;

    // SHX-023A — the roundings of a spin-off's lots go to the most recent lot, units and cost.
    #[test]
    fn shx_023a_the_roundings_go_to_the_most_recent_lot() {
        let given = [
            lot("2024-01-01", 100_000_000, 100 * EUR),
            lot("2024-02-01", 200_000_000, 201 * EUR),
        ];
        // 3 held, 2 received: 0.666… and 1.333… units, rounded down, the leftover last.
        let lots = lots_of_a_spin_off(&given, 200_000_000, 301 * EUR + 1);
        assert_eq!(lots[0].quantity, 66_666_666);
        assert_eq!(lots.iter().map(|l| l.quantity).sum::<i64>(), 200_000_000);
        assert_eq!(lots.iter().map(|l| l.cost).sum::<i64>(), 301 * EUR + 1);
        assert_eq!(lots[1].acquired_on, day("2024-02-01"));
    }

    const EUR: i64 = 1_000_000;

    fn lot(on: &str, quantity: i64, cost: i64) -> CarriedLot {
        CarriedLot {
            acquired_on: day(on),
            quantity,
            cost,
            free: false,
        }
    }

    // SHX-024 — without cash, the shares received keep the whole cost and nothing is realized.
    #[test]
    fn shx_024_without_cash_the_whole_cost_moves() {
        let figures = ShareExchangeFigures::of(1_000 * EUR, None, 0);
        assert_eq!(figures.cost_received, 1_000 * EUR);
        assert_eq!(figures.cash_share, 0);
        assert_eq!(figures.cash_realized, None);
    }

    // SHX-021 — the cash part takes cost × cash ÷ (cash + value), rounded down, and realizes
    // the rest; the shares received keep what is left of the cost.
    #[test]
    fn shx_021_the_cash_part_takes_its_share_of_the_cost() {
        // cost 1 000, cash 300, shares worth 900: share = floor(1 000 × 300 ÷ 1 200) = 250.
        let figures = ShareExchangeFigures::of(1_000 * EUR, Some(300 * EUR), 900 * EUR);
        assert_eq!(figures.cash_share, 250 * EUR);
        assert_eq!(figures.cash_realized, Some(50 * EUR));
        assert_eq!(figures.cost_received, 750 * EUR);
    }

    // SHX-021 — the value is floor(value × quantity) converted at its rate, rounded down.
    #[test]
    fn shx_021_the_value_received_is_rounded_down_twice() {
        // 3 shares at 10.000001 USD, at 0.5: floor(30.000003) × 0.5 = 15.0000015 → 15.000001.
        let value = value_of_shares_received(10_000_001, 300_000_000, 500_000);
        assert_eq!(value, 15_000_001);
        assert_eq!(cash_credited(3_333_333, 300_000), 999_999);
    }

    // SHX-023 — the lots keep their dates, are scaled, and the roundings go to the most recent.
    #[test]
    fn shx_023_the_lots_received_add_up_to_the_received_side() {
        let taken = [
            lot("2024-01-01", 100_000_000, 100 * EUR),
            lot("2025-01-01", 200_000_000, 300 * EUR),
        ];
        // 3 shares given for 2 received; cost 400 given, 350 received.
        let lots = lots_received(&taken, 300_000_000, 200_000_000, 400 * EUR, 350 * EUR);
        assert_eq!(lots[0].acquired_on, day("2024-01-01"));
        assert_eq!(lots[0].quantity, 66_666_666);
        assert_eq!(lots[0].cost, 87_500_000);
        assert_eq!(
            lots.iter().map(|l| l.quantity).sum::<i64>(),
            200_000_000,
            "the units add up"
        );
        assert_eq!(
            lots.iter().map(|l| l.cost).sum::<i64>(),
            350 * EUR,
            "the costs add up"
        );
    }

    fn entry(cash_paid: Option<(i64, i64)>, value_received: Option<i64>) -> ShareExchangeEntry {
        ShareExchangeEntry {
            asset_given_id: "a".into(),
            asset_received_id: "b".into(),
            given_currency: "EUR".into(),
            received_currency: "EUR".into(),
            date: entered("2024-06-01"),
            quantity_given: 100_000_000,
            quantity_received: 100_000_000,
            cash_paid,
            value_received,
            value_rate: EUR,
            note: None,
            spin_off: false,
            spin_off_percentage: None,
            fraction: None,
        }
    }

    // SHX-010A / SHX-011B — a cash paid, or a value, that converts to nothing is refused, and
    // so is cash paid with no value.
    #[test]
    fn shx_010_what_converts_to_nothing_is_refused() {
        let parts = |cash, value| Transaction::share_exchange_parts("x", "acc", entry(cash, value));
        assert!(matches!(
            parts(Some((3, 300_000)), Some(EUR)),
            Err(AccountError::ShareExchangeCashConvertsToNothing)
        ));
        assert!(matches!(
            parts(Some((EUR, EUR)), None),
            Err(AccountError::ShareExchangeValueMissing)
        ));
        let tiny = ShareExchangeEntry {
            quantity_received: 1,
            ..entry(None, Some(1))
        };
        assert!(matches!(
            Transaction::share_exchange_parts("x", "acc", tiny),
            Err(AccountError::ShareExchangeValueConvertsToNothing)
        ));
        let placed = parts(Some((EUR, EUR)), Some(EUR)).expect("three parts");
        assert_eq!(placed.len(), 3);
        assert!(placed
            .iter()
            .all(|p| p.share_exchange_id.as_deref() == Some("x")));
    }

    // SHX-023 — a cost given up of 0 gives lots at 0.
    #[test]
    fn shx_023_lots_of_a_free_holding_cost_nothing() {
        let taken = [lot("2024-01-01", 100_000_000, 0)];
        let lots = lots_received(&taken, 100_000_000, 100_000_000, 0, 0);
        assert_eq!(lots[0].cost, 0);
        assert_eq!(lots[0].quantity, 100_000_000);
    }
}
