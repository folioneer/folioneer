//! CBM — the cost of what a holding holds and of what leaves it, by the account's cost basis
//! method: one pool at its average cost, or lots taken the oldest first.

use super::country::CostBasisMethod;
use crate::shared::domain::amount::saturate;
use crate::shared::domain::quantity::QUANTITY_UNIT;
use serde::{Deserialize, Serialize};

/// A split's factor is in millionths.
pub(crate) const MICRO: i128 = 1_000_000;

/// `value × numerator / denominator`, rounded down, for `0 ≤ numerator ≤ denominator`,
/// without the product overflowing: a lot's cost runs to 10²⁶ and its units to 10¹⁹.
fn share_of(value: i128, numerator: i128, denominator: i128) -> i128 {
    let (whole, rest) = (value / denominator, value % denominator);
    whole * numerator + rest * numerator / denominator
}

/// CBM-020 — under FIFO, the units one transaction brought in, with their acquisition date
/// and cost.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Lot {
    /// The date of the transaction that brought the units in.
    pub(crate) acquired_on: String,
    /// The units still held, in quantity units.
    pub(crate) quantity: i128,
    /// What those units cost, in money micro-units × `QUANTITY_UNIT`, so a lot taken in part
    /// keeps the rest of its cost exactly.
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
    pub(crate) acquired_on: String,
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
    pub acquired_on: String,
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
                acquired_on: take.acquired_on.clone(),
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

/// A holding's cost as its transactions are replayed: the quantity and its cost, and under
/// FIFO the lots that make them up.
#[derive(Debug, Clone)]
pub(crate) struct CostBasis {
    method: CostBasisMethod,
    quantity: i128,
    /// Σ cost, in money micro-units × `QUANTITY_UNIT` — the VWAP numerator (TRX-030).
    cost: i128,
    lots: Vec<Lot>,
    /// CBM-034 — the lots taken whole, oldest first, kept to be shown.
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
    /// i64's end, never wrapped, so a figure past the limit is refused as one (SYN-034).
    pub(crate) fn average_price(&self) -> Option<i64> {
        (self.quantity > 0).then(|| saturate(self.cost / self.quantity))
    }

    /// CBM-020 / CBM-021 — units brought in on `acquired_on` at `total_amount` (zero for
    /// free shares and interest), after every lot acquired on or before that date.
    pub(crate) fn acquire(&mut self, acquired_on: &str, quantity: i64, total_amount: i64) {
        self.acquire_lot(acquired_on, quantity, total_amount, false);
    }

    /// CBM-024 (a)(d) — the lots a transfer in brings, each placed by its acquisition date.
    pub(crate) fn acquire_carried(&mut self, lots: &[CarriedLot]) {
        for lot in lots {
            self.acquire_lot(&lot.acquired_on, lot.quantity, lot.cost, lot.free);
        }
    }

    /// CBM-020 — free shares or interest: units in at no cost, a lot named as such.
    pub(crate) fn acquire_free(&mut self, acquired_on: &str, quantity: i64) {
        self.acquire_lot(acquired_on, quantity, 0, true);
    }

    fn acquire_lot(&mut self, acquired_on: &str, quantity: i64, total_amount: i64, free: bool) {
        let cost = total_amount as i128 * QUANTITY_UNIT;
        self.quantity += quantity as i128;
        self.cost += cost;
        if self.fifo() {
            let at = self
                .lots
                .iter()
                .position(|lot| lot.acquired_on.as_str() > acquired_on)
                .unwrap_or(self.lots.len());
            self.lots.insert(
                at,
                Lot {
                    acquired_on: acquired_on.to_string(),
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

    /// CBM-022 / CBM-028 — takes `wanted` units from the oldest lots and returns their cost; a
    /// lot with no units left gives up its cost to the first units taken after it.
    fn take_oldest(&mut self, mut wanted: i128) -> i128 {
        let mut taken = 0;
        self.last_takes.clear();
        while let Some(lot) = self.lots.first_mut() {
            if lot.quantity <= wanted {
                wanted -= lot.quantity;
                taken += lot.cost;
                self.last_takes.push(LotTake {
                    acquired_on: lot.acquired_on.clone(),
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
                let part = share_of(lot.cost, wanted, lot.quantity);
                self.last_takes.push(LotTake {
                    acquired_on: lot.acquired_on.clone(),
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
    /// every lot loses the same share of its units.
    pub(crate) fn shrink(&mut self, quantity: i64) {
        let left = self.quantity - quantity as i128;
        if self.fifo() && self.quantity > 0 {
            let before = self.quantity;
            self.rescale_lots(|units| share_of(units, left.max(0), before), left.max(0));
        }
        self.quantity = left;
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
        // A percentage synced from elsewhere is held to its bounds (SHX-010B): never a cost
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
                    acquired_on: lot.acquired_on.clone(),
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

    /// The lots held, oldest first; empty under the weighted average.
    #[cfg(test)]
    pub(crate) fn lots(&self) -> &[Lot] {
        &self.lots
    }

    /// EXP-026 — what the last removal took, lot by lot, oldest first; empty under the
    /// weighted average.
    pub(crate) fn last_takes(&self) -> &[LotTake] {
        &self.last_takes
    }

    /// CBM-034 — every lot, those taken whole included, oldest first; none under the
    /// weighted average. A lot taken whole is always older than the lots still held.
    pub(crate) fn history(&self) -> Vec<Lot> {
        self.spent.iter().chain(self.lots.iter()).cloned().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // SHX-020A — under the weighted average a spin-off moves the percentage of the cost and
    // keeps every unit.
    #[test]
    fn shx_020a_the_average_keeps_its_units_and_gives_its_percentage() {
        let mut basis = CostBasis::new(CostBasisMethod::WeightedAverage);
        basis.acquire("2024-01-01", 120 * QUANTITY_UNIT as i64, 5_424_000_000);
        let taken = basis.lower(12_500_000);
        assert_eq!(taken.cost, 678_000_000);
        assert_eq!(basis.quantity(), 120 * QUANTITY_UNIT);
        assert_eq!(basis.average_price(), Some(39_550_000));
        assert!(basis.last_takes().is_empty());
    }

    // SHX-020A — under FIFO each lot gives its percentage and keeps its units; the leftover
    // of the roundings comes from the most recent lot.
    #[test]
    fn shx_020a_each_lot_gives_its_percentage_the_leftover_from_the_most_recent() {
        let mut basis = CostBasis::new(CostBasisMethod::Fifo);
        basis.acquire("2024-01-01", QUANTITY_UNIT as i64, 1_000_001);
        basis.acquire("2024-02-01", QUANTITY_UNIT as i64, 1_000_001);
        let taken = basis.lower(50_000_000);
        // 2 000 002 × 50 % = 1 000 001; each lot gives 500 000, the most recent one more.
        assert_eq!(taken.cost, 1_000_001);
        let gives: Vec<i128> = basis
            .last_takes()
            .iter()
            .map(|t| t.cost / QUANTITY_UNIT)
            .collect();
        assert_eq!(gives, vec![500_000, 500_001]);
        assert!(basis
            .last_takes()
            .iter()
            .all(|t| t.quantity == QUANTITY_UNIT));
        assert_eq!(basis.quantity(), 2 * QUANTITY_UNIT);
    }

    // SHX-020A — a lot at no cost gives nothing: the leftover comes from the next most recent.
    #[test]
    fn shx_020a_a_lot_at_no_cost_stops_at_zero() {
        let mut basis = CostBasis::new(CostBasisMethod::Fifo);
        basis.acquire("2024-01-01", QUANTITY_UNIT as i64, 3);
        basis.acquire_free("2024-02-01", QUANTITY_UNIT as i64);
        let taken = basis.lower(100_000_000);
        assert_eq!(taken.cost, 3);
        let gives: Vec<i128> = basis
            .last_takes()
            .iter()
            .map(|t| t.cost / QUANTITY_UNIT)
            .collect();
        assert_eq!(gives, vec![3, 0]);
    }
    use crate::shared::domain::quantity::from_surface;
    use CostBasisMethod::*;

    fn units(n: i64) -> i64 {
        from_surface(n * 1_000_000)
    }

    fn money(n: i64) -> i64 {
        n * 1_000_000
    }

    fn two_lots(method: CostBasisMethod) -> CostBasis {
        let mut basis = CostBasis::new(method);
        basis.acquire("2024-01-01", units(10), money(1_000));
        basis.acquire("2024-02-01", units(10), money(2_000));
        basis
    }

    // CBM-022 — a sale across two lots takes the oldest whole and the next in part; the
    // weighted average takes every unit at the average.
    #[test]
    fn a_sale_takes_the_oldest_lots_first() {
        let mut fifo = two_lots(Fifo);
        assert_eq!(fifo.take(units(15)).cost, money(2_000));
        assert_eq!(fifo.lots().len(), 1);
        assert_eq!(fifo.lots()[0].quantity, units(5) as i128);
        assert_eq!(fifo.average_price(), Some(money(200)));
        let mut average = two_lots(WeightedAverage);
        let taken = average.take(units(15));
        assert_eq!(
            (taken.average_before, taken.cost),
            (money(150), money(2_250))
        );
    }

    // CBM-021 — a lot acquired earlier than the last one is taken before it.
    #[test]
    fn lots_are_ordered_by_acquisition_date() {
        let mut basis = CostBasis::new(Fifo);
        basis.acquire("2024-03-01", units(1), money(300));
        basis.acquire("2024-01-01", units(1), money(100));
        basis.acquire("2024-03-01", units(1), money(301));
        let dates: Vec<&str> = basis
            .lots()
            .iter()
            .map(|l| l.acquired_on.as_str())
            .collect();
        assert_eq!(dates, ["2024-01-01", "2024-03-01", "2024-03-01"]);
        assert_eq!(basis.take(units(2)).cost, money(400));
    }

    // CBM-020 — free shares are a lot at no cost, taken in their turn.
    #[test]
    fn free_shares_are_a_lot_at_no_cost() {
        let mut basis = CostBasis::new(Fifo);
        basis.acquire("2024-01-01", units(10), money(1_000));
        basis.acquire("2024-02-01", units(10), 0);
        assert_eq!(basis.take(units(15)).cost, money(1_000));
        assert_eq!(basis.average_price(), Some(0));
    }

    // CBM-022 — a lot taken in part keeps the rest of its cost, so taking it all in thirds
    // costs exactly what it cost.
    #[test]
    fn a_lot_taken_in_parts_costs_exactly_its_cost() {
        let mut basis = CostBasis::new(Fifo);
        basis.acquire("2024-01-01", units(3), money(100));
        let costs: i64 = (0..3).map(|_| basis.take(units(1)).cost).sum();
        assert!((money(100) - costs).abs() <= 2, "{costs}");
        assert_eq!(basis.lots().len(), 0);
    }

    // CBM-023 — a fee shrinks every lot by the same share, the cost kept; the units rounding
    // leaves go to the most recent lot.
    #[test]
    fn a_fee_shrinks_every_lot() {
        let mut basis = two_lots(Fifo);
        basis.shrink(units(2));
        let left: Vec<i128> = basis.lots().iter().map(|l| l.quantity).collect();
        assert_eq!(left, [units(9) as i128, units(9) as i128]);
        assert_eq!(basis.quantity(), units(18) as i128);
        assert_eq!(basis.take(units(9)).cost, money(1_000));
        let mut odd = CostBasis::new(Fifo);
        odd.acquire("2024-01-01", 3, 0);
        odd.acquire("2024-01-02", 3, 0);
        odd.shrink(1);
        assert_eq!(odd.lots().iter().map(|l| l.quantity).sum::<i128>(), 5);
    }

    // CBM-025 — a split rescales every lot, the cost kept.
    #[test]
    fn a_split_rescales_every_lot() {
        let mut basis = two_lots(Fifo);
        basis.split(2_000_000);
        assert_eq!(basis.quantity(), units(40) as i128);
        assert_eq!(basis.take(units(25)).cost, money(1_500));
    }

    // CBM-028 — a cost left with no units leaves with the first units taken next under FIFO.
    #[test]
    fn a_cost_with_no_units_leaves_with_the_next_units() {
        let mut basis = CostBasis::new(Fifo);
        basis.acquire("2024-01-01", units(1), money(100));
        basis.shrink(units(1));
        basis.acquire("2024-02-01", units(1), money(50));
        assert_eq!(basis.average_price(), Some(money(150)));
        assert_eq!(basis.take(units(1)).cost, money(150));
    }

    // CBM-022 — a lot at the ceiling of what is recorded is taken in part without
    // overflowing: a cost of a trillion units of money for 10¹⁰ units.
    #[test]
    fn a_lot_at_the_ceiling_is_taken_in_part() {
        let mut basis = CostBasis::new(Fifo);
        let quantity = 10_000_000_000 * QUANTITY_UNIT as i64;
        basis.acquire("2024-01-01", quantity, 1_000_000_000_000_000_000);
        let taken = basis.take(quantity / 3);
        assert_eq!(taken.cost, 333_333_333_333_333_333);
        assert_eq!(
            basis.take(quantity - quantity / 3).cost,
            666_666_666_666_666_667
        );
    }

    // CBM-034 — the history keeps a lot taken whole, with what it brought in and cost; a split
    // rescales what each brought in; free shares are named.
    #[test]
    fn the_history_keeps_every_lot() {
        let mut basis = two_lots(Fifo);
        basis.acquire_free("2024-03-15", units(2));
        basis.take(units(12));
        basis.split(2_000_000);
        let history = basis.history();
        let seen: Vec<(i128, i128, i128, bool)> = history
            .iter()
            .map(|l| {
                (
                    l.acquired,
                    l.quantity,
                    l.acquired_cost / QUANTITY_UNIT,
                    l.free,
                )
            })
            .collect();
        assert_eq!(
            seen,
            [
                (units(20) as i128, 0, money(1_000) as i128, false),
                (
                    units(20) as i128,
                    units(16) as i128,
                    money(2_000) as i128,
                    false
                ),
                (units(4) as i128, units(4) as i128, 0, true),
            ]
        );
        assert!(CostBasis::new(WeightedAverage).history().is_empty());
    }

    // EXP-026 — a removal names the lots it took: one taken whole, then one in part.
    #[test]
    fn a_removal_names_the_lots_it_took() {
        let mut basis = two_lots(Fifo);
        basis.take(units(15));
        let takes: Vec<(&str, i128, i128)> = basis
            .last_takes()
            .iter()
            .map(|t| (t.acquired_on.as_str(), t.quantity, t.cost / QUANTITY_UNIT))
            .collect();
        assert_eq!(
            takes,
            [
                ("2024-01-01", units(10) as i128, money(1_000) as i128),
                ("2024-02-01", units(5) as i128, money(1_000) as i128),
            ]
        );
        let mut average = two_lots(WeightedAverage);
        average.take(units(15));
        assert!(average.last_takes().is_empty());
    }

    // CBM-024 (a)(b) — the lots a transfer out took add up to the cost it moved, what the
    // roundings leave over going to the most recent lot.
    #[test]
    fn carried_lots_add_up_to_the_cost_moved() {
        let half = QUANTITY_UNIT / 2;
        let take = |date: &str| LotTake {
            acquired_on: date.into(),
            quantity: 1,
            cost: 10 * QUANTITY_UNIT + half,
            free: false,
        };
        let lots = CarriedLot::taken(&[take("2024-01-01"), take("2024-02-01")], 21);
        let costs: Vec<i64> = lots.iter().map(|l| l.cost).collect();
        assert_eq!(costs, [10, 11]);
        assert!(CarriedLot::taken(&[], 21).is_empty());
    }

    // CBM-026 — the quantity is the same under either method.
    #[test]
    fn the_quantity_does_not_depend_on_the_method() {
        let run = |method| {
            let mut basis = two_lots(method);
            basis.take(units(3));
            basis.shrink(units(1));
            basis.split(1_500_000);
            basis.acquire("2024-01-15", units(2), 0);
            basis.quantity()
        };
        assert_eq!(run(Fifo), run(WeightedAverage));
    }
}
