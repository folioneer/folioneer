//! CBM — the cost of what a holding holds and of what leaves it, by the account's cost basis
//! method: one pool at its average cost, or lots taken the oldest first.

use super::country::CostBasisMethod;
use crate::shared::domain::amount::saturate;
use crate::shared::domain::quantity::QUANTITY_UNIT;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

/// A split's factor is in millionths.
pub(crate) const MICRO: i128 = 1_000_000;

/// `value × numerator / denominator`, rounded down, for figures of 0 or more, the numerator and
/// the denominator each within a stored amount or quantity: the product then never overflows,
/// a lot's cost running to 10²⁶ and its units to 10¹⁹.
pub(super) fn share_of(value: i128, numerator: i128, denominator: i128) -> i128 {
    let (whole, rest) = (value / denominator, value % denominator);
    whole * numerator + rest * numerator / denominator
}

/// CBM-020 — under FIFO, the units one transaction brought in, with their acquisition date
/// and cost.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Lot {
    /// The date of the transaction that brought the units in.
    pub(crate) acquired_on: Date,
    /// The units still held, in quantity units.
    pub(crate) quantity: i128,
    /// What those units cost, in money micro-units × `QUANTITY_UNIT`.
    pub(crate) cost: i128,
    /// CBM-034 — the units it brought in, rescaled by the splits since.
    pub(crate) acquired: i128,
    /// CBM-034 — what they cost when they came in, in money micro-units × `QUANTITY_UNIT`.
    pub(crate) acquired_cost: i128,
    /// CBM-034 — whether they came at no cost: free shares or interest (CBM-020).
    pub(crate) free: bool,
}

/// EXP-026 — what one removal took from one lot: the lot's acquisition date, the units taken
/// and their cost, and whether the lot came at no cost.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LotTake {
    /// The lot's acquisition date.
    pub(crate) acquired_on: Date,
    /// The units taken from it, in quantity units.
    pub(crate) quantity: i128,
    /// Their cost, in money micro-units × `QUANTITY_UNIT`.
    pub(crate) cost: i128,
    /// Whether the lot came from free shares or interest (CBM-020).
    pub(crate) free: bool,
}

/// CBM-024 — a lot a transfer moved, as each side carries it: the date the sending account
/// acquired it on, the units taken from it, their cost in the side's account currency and
/// whether it came at no cost.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CarriedLot {
    /// The date the sending account acquired it on.
    pub acquired_on: Date,
    /// The units moved, in quantity units.
    pub quantity: i64,
    /// Their cost, in money micro-units of the side's account currency.
    pub cost: i64,
    /// Whether it came from free shares or interest (CBM-020).
    pub free: bool,
}

impl CarriedLot {
    /// CBM-024 (a)(b) — the lots a transfer out took, adding up to the cost `total` it moved:
    /// each cost rounded down, what the roundings leave over going to the most recent lot.
    pub(crate) fn taken(takes: &[LotTake], total: i64) -> Vec<CarriedLot> {
        let lots = takes
            .iter()
            .map(|take| CarriedLot {
                acquired_on: take.acquired_on,
                quantity: take.quantity.clamp(0, i64::MAX as i128) as i64,
                cost: saturate(take.cost / QUANTITY_UNIT),
                free: take.free,
            })
            .collect();
        Self::adding_up(lots, total)
    }

    /// CBM-024 (b) — `lots` with each cost converted by `convert`, adding up to `total`, what
    /// the roundings leave over going to the most recent lot.
    pub(crate) fn converted(
        lots: &[CarriedLot],
        convert: impl Fn(i64) -> i64,
        total: i64,
    ) -> Vec<CarriedLot> {
        let lots = lots
            .iter()
            .map(|lot| CarriedLot {
                cost: convert(lot.cost),
                ..lot.clone()
            })
            .collect();
        Self::adding_up(lots, total)
    }

    fn adding_up(mut lots: Vec<CarriedLot>, total: i64) -> Vec<CarriedLot> {
        let sum: i128 = lots.iter().map(|lot| lot.cost as i128).sum();
        if let Some(last) = lots.last_mut() {
            last.cost = saturate(last.cost as i128 + total as i128 - sum);
        }
        lots
    }
}

/// What a removal took: the average price just before it, and the cost of what left.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Taken {
    /// The holding's average price just before the removal (SEL-024, TRX-040).
    pub average_before: i64,
    /// The cost of the units taken, in money micro-units (CBM-022, SEL-024).
    pub cost: i64,
}

/// ROC-050 — what a return of capital found and took at its place in the replay.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PaidBack {
    /// The quantity held at its place, in quantity units.
    pub quantity_held: i128,
    /// The holding's cost just before it, in money micro-units.
    pub cost_before: i64,
    /// The cost it took, in money micro-units.
    pub cost_lowered: i64,
    /// ROC-021 — what the cost could not absorb, in money micro-units.
    pub beyond_cost: i64,
}

/// A holding's cost as its transactions are replayed: the quantity and its cost, and under
/// FIFO the lots that make them up.
#[derive(Debug, Clone)]
pub(crate) struct CostBasis {
    method: CostBasisMethod,
    quantity: i128,
    /// Σ cost, in money micro-units × `QUANTITY_UNIT` — the VWAP numerator (TRX-030).
    cost: i128,
    lots: Vec<Lot>,
    /// CBM-034 — the lots taken whole, in the order they were, kept to be shown.
    spent: Vec<Lot>,
    /// EXP-026 — what the last removal took, lot by lot; empty under the weighted average.
    last_takes: Vec<LotTake>,
}

impl CostBasis {
    pub(crate) fn new(method: CostBasisMethod) -> Self {
        Self {
            method,
            quantity: 0,
            cost: 0,
            lots: Vec::new(),
            spent: Vec::new(),
            last_takes: Vec::new(),
        }
    }

    fn fifo(&self) -> bool {
        self.method == CostBasisMethod::Fifo
    }

    pub(crate) fn quantity(&self) -> i128 {
        self.quantity
    }

    /// TRX-030 / CBM-027 — the cost divided by the quantity; none with nothing held. Held at
    /// i64's end, never wrapped, so a figure past the limit is refused as one (TRX-020).
    pub(crate) fn average_price(&self) -> Option<i64> {
        (self.quantity > 0).then(|| saturate(self.cost / self.quantity))
    }

    /// CBM-020 / CBM-021 — units brought in on `acquired_on` at `total_amount` (zero for
    /// free shares and interest), after every lot acquired on or before that date.
    pub(crate) fn acquire(&mut self, acquired_on: Date, quantity: i64, total_amount: i64) {
        self.acquire_lot(acquired_on, quantity, total_amount, false);
    }

    /// CBM-024 (a)(d) — the lots a transfer in brings, each placed by its acquisition date.
    pub(crate) fn acquire_carried(&mut self, lots: &[CarriedLot]) {
        for lot in lots {
            self.acquire_lot(lot.acquired_on, lot.quantity, lot.cost, lot.free);
        }
    }

    /// CBM-020 — free shares or interest: units in at no cost, a lot named as such.
    pub(crate) fn acquire_free(&mut self, acquired_on: Date, quantity: i64) {
        self.acquire_lot(acquired_on, quantity, 0, true);
    }

    fn acquire_lot(&mut self, acquired_on: Date, quantity: i64, total_amount: i64, free: bool) {
        let cost = total_amount as i128 * QUANTITY_UNIT;
        self.quantity += quantity as i128;
        self.cost += cost;
        if self.fifo() {
            let at = self
                .lots
                .iter()
                .position(|lot| lot.acquired_on > acquired_on)
                .unwrap_or(self.lots.len());
            self.lots.insert(
                at,
                Lot {
                    acquired_on,
                    quantity: quantity as i128,
                    cost,
                    acquired: quantity as i128,
                    acquired_cost: cost,
                    free,
                },
            );
        }
    }

    /// CBM-022 / SEL-024 — `quantity` leaving: at the average price under the weighted
    /// average, from the oldest lots under FIFO.
    pub(crate) fn take(&mut self, quantity: i64) -> Taken {
        let average_before = self.average_price().unwrap_or(0);
        let wanted = quantity as i128;
        let taken = if self.fifo() {
            self.take_oldest(wanted)
        } else {
            average_before as i128 * wanted
        };
        self.quantity -= wanted;
        self.cost -= taken;
        Taken {
            average_before,
            cost: saturate(taken / QUANTITY_UNIT),
        }
    }

    /// CBM-022 / CBM-028 — takes `wanted` units from the oldest lots and returns their cost, a
    /// part's in whole money micro-units, the rest left to the units still held; a lot with no
    /// units left gives up its cost to the first units taken after it.
    fn take_oldest(&mut self, mut wanted: i128) -> i128 {
        let mut taken = 0;
        self.last_takes.clear();
        while let Some(lot) = self.lots.first_mut() {
            if lot.quantity <= wanted {
                wanted -= lot.quantity;
                taken += lot.cost;
                self.last_takes.push(LotTake {
                    acquired_on: lot.acquired_on,
                    quantity: lot.quantity,
                    cost: lot.cost,
                    free: lot.free,
                });
                let mut spent = self.lots.remove(0);
                spent.quantity = 0;
                spent.cost = 0;
                self.spent.push(spent);
                if wanted == 0 && self.lots.first().is_none_or(|next| next.quantity > 0) {
                    break;
                }
            } else {
                let part = share_of(lot.cost / QUANTITY_UNIT, wanted, lot.quantity) * QUANTITY_UNIT;
                self.last_takes.push(LotTake {
                    acquired_on: lot.acquired_on,
                    quantity: wanted,
                    cost: part,
                    free: lot.free,
                });
                lot.cost -= part;
                lot.quantity -= wanted;
                taken += part;
                break;
            }
        }
        taken
    }

    /// CBM-023 / FEE-023 — a fee in units: the quantity falls, the cost stays; under FIFO
    /// every lot loses the same share of its units. Returns the average price before it, which
    /// a holding the fee empties keeps (CBM-027).
    pub(crate) fn shrink(&mut self, quantity: i64) -> i64 {
        let average_before = self.average_price().unwrap_or(0);
        let left = self.quantity - quantity as i128;
        if self.fifo() && self.quantity > 0 {
            let before = self.quantity;
            self.rescale_lots(|units| share_of(units, left.max(0), before), left.max(0));
        }
        self.quantity = left;
        average_before
    }

    /// CBM-025 / SPL-020 — a split: the quantity rescales by `factor` (in millionths), the
    /// cost stays; under FIFO every lot rescales.
    pub(crate) fn split(&mut self, factor: i64) {
        let rescaled = self.quantity * factor as i128 / MICRO;
        if self.fifo() {
            self.rescale_lots(|units| units * factor as i128 / MICRO, rescaled.max(0));
            for lot in self.lots.iter_mut().chain(self.spent.iter_mut()) {
                lot.acquired = lot.acquired * factor as i128 / MICRO;
            }
        }
        self.quantity = rescaled;
    }

    /// Rescales every lot's units by `rescale`, the units rounding leaves over going to the
    /// most recent lot so the lots add up to `total` (CBM-023, CBM-025, CBM-026).
    fn rescale_lots(&mut self, rescale: impl Fn(i128) -> i128, total: i128) {
        let mut sum = 0;
        for lot in &mut self.lots {
            lot.quantity = rescale(lot.quantity);
            sum += lot.quantity;
        }
        if let Some(last) = self.lots.last_mut() {
            last.quantity += total - sum;
        }
    }

    /// SHX-020A — a spin-off's given side: no unit leaves, and `floor(cost × percentage ÷ 100)`
    /// of the cost moves, `percentage` in millionths of a percent. Under FIFO each lot gives
    /// `floor(its cost × percentage ÷ 100)` and keeps its units, what the cost moved leaves
    /// over taken from the most recent lot, a lot's cost stopping at 0 and the rest taken from
    /// the next most recent; `last_takes` holds each lot with its units and the cost it gave.
    pub(crate) fn lower(&mut self, percentage: i64) -> Taken {
        const HUNDRED_PERCENT: i128 = 100_000_000;
        // The percentage is held to its bounds (SHX-010B): never a cost
        // gained, never more than the whole cost moved.
        let percentage = percentage.clamp(0, HUNDRED_PERCENT as i64);
        let average_before = self.average_price().unwrap_or(0);
        let moved = (self.cost / QUANTITY_UNIT) * percentage as i128 / HUNDRED_PERCENT;
        self.last_takes.clear();
        if self.fifo() {
            let mut gives: Vec<i128> = self
                .lots
                .iter()
                .map(|lot| (lot.cost / QUANTITY_UNIT) * percentage as i128 / HUNDRED_PERCENT)
                .collect();
            let mut left = moved - gives.iter().sum::<i128>();
            for (give, lot) in gives.iter_mut().zip(&self.lots).rev() {
                if left <= 0 {
                    break;
                }
                let room = (lot.cost / QUANTITY_UNIT - *give).max(0);
                let more = left.min(room);
                *give += more;
                left -= more;
            }
            for (lot, give) in self.lots.iter_mut().zip(&gives) {
                lot.cost -= give * QUANTITY_UNIT;
                // CBM-034 — the lot shows the cost it now carries, as a split rescales its
                // units.
                lot.acquired_cost = (lot.acquired_cost - give * QUANTITY_UNIT).max(0);
                self.last_takes.push(LotTake {
                    acquired_on: lot.acquired_on,
                    quantity: lot.quantity,
                    cost: give * QUANTITY_UNIT,
                    free: lot.free,
                });
            }
        }
        self.cost -= moved * QUANTITY_UNIT;
        Taken {
            average_before,
            cost: saturate(moved),
        }
    }

    /// ROC-021 / ROC-022 — a return of capital of `cash`: no unit leaves and the cost falls by
    /// it, never below 0. Under FIFO each lot holding units gives `floor(cash × its units ÷
    /// quantity held)`, what the roundings leave over asked of the most recent one, a lot's
    /// cost stopping at 0; `last_takes` holds each lot, in order, with the cost it gave. With
    /// no unit held nothing moves, and all of `cash` is beyond cost.
    pub(crate) fn pay_back(&mut self, cash: i64) -> PaidBack {
        let cost_before = saturate(self.cost / QUANTITY_UNIT);
        self.last_takes.clear();
        let cash = cash.max(0);
        let lowered = if self.quantity <= 0 {
            0
        } else if self.fifo() {
            self.pay_back_by_lot(cash as i128)
        } else {
            (cash as i128).min(cost_before as i128)
        };
        // Under the weighted average a cost wholly paid back leaves nothing, not even what
        // the average price rounded.
        self.cost = if !self.fifo() && self.quantity > 0 && cash as i128 > lowered {
            0
        } else {
            self.cost - lowered * QUANTITY_UNIT
        };
        PaidBack {
            quantity_held: self.quantity.max(0),
            cost_before,
            cost_lowered: saturate(lowered),
            beyond_cost: saturate(cash as i128 - lowered),
        }
    }

    /// ROC-022 — `cash` spread over the lots holding units, by their units; returns what
    /// their costs took, in money micro-units.
    fn pay_back_by_lot(&mut self, cash: i128) -> i128 {
        let held = self.quantity;
        let mut asked: Vec<i128> = self
            .lots
            .iter()
            .map(|lot| share_of(cash, lot.quantity.max(0), held))
            .collect();
        let left_over = cash - asked.iter().sum::<i128>();
        let most_recent = self.lots.iter().rposition(|lot| lot.quantity > 0);
        if let Some(asked) = most_recent.and_then(|at| asked.get_mut(at)) {
            *asked += left_over;
        }
        let mut lowered = 0;
        for (lot, asked) in self.lots.iter_mut().zip(asked) {
            let gives = asked.min(lot.cost / QUANTITY_UNIT).max(0);
            lot.cost -= gives * QUANTITY_UNIT;
            // CBM-034 — the lot shows the cost it now carries.
            lot.acquired_cost = (lot.acquired_cost - gives * QUANTITY_UNIT).max(0);
            self.last_takes.push(LotTake {
                acquired_on: lot.acquired_on,
                quantity: 0,
                cost: gives * QUANTITY_UNIT,
                free: lot.free,
            });
            lowered += gives;
        }
        lowered
    }

    /// The cost of what is held, in money micro-units × `QUANTITY_UNIT`.
    pub(super) fn cost(&self) -> i128 {
        self.cost
    }

    /// The lots held, oldest first; empty under the weighted average.
    pub(crate) fn lots(&self) -> &[Lot] {
        &self.lots
    }

    /// EXP-026 — what the last removal took, lot by lot, oldest first; empty under the
    /// weighted average.
    pub(crate) fn last_takes(&self) -> &[LotTake] {
        &self.last_takes
    }

    /// CBM-034 — every lot, those taken whole included, oldest first; none under the
    /// weighted average. A lot carried in can be older than one taken whole; the same day, the
    /// lots keep the order of the replay (CBM-021): one taken whole came before one held.
    pub(crate) fn history(&self) -> Vec<Lot> {
        let mut lots: Vec<Lot> = self.spent.iter().chain(&self.lots).cloned().collect();
        lots.sort_by_key(|one| one.acquired_on);
        lots
    }
}

#[cfg(test)]
#[path = "cost_basis_tests.rs"]
mod tests;
