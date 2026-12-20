use super::*;
use crate::shared::domain::iso_date::day;
use crate::shared::domain::quantity::from_surface;
use CostBasisMethod::*;

// SHX-020A — under the weighted average a spin-off moves the percentage of the cost and
// keeps every unit.
#[test]
fn shx_020a_the_average_keeps_its_units_and_gives_its_percentage() {
    let mut basis = CostBasis::new(CostBasisMethod::WeightedAverage);
    basis.acquire(day("2024-01-01"), 120 * QUANTITY_UNIT as i64, 5_424_000_000);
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
    basis.acquire(day("2024-01-01"), QUANTITY_UNIT as i64, 1_000_001);
    basis.acquire(day("2024-02-01"), QUANTITY_UNIT as i64, 1_000_001);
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
    basis.acquire(day("2024-01-01"), QUANTITY_UNIT as i64, 3);
    basis.acquire_free(day("2024-02-01"), QUANTITY_UNIT as i64);
    let taken = basis.lower(100_000_000);
    assert_eq!(taken.cost, 3);
    let gives: Vec<i128> = basis
        .last_takes()
        .iter()
        .map(|t| t.cost / QUANTITY_UNIT)
        .collect();
    assert_eq!(gives, vec![3, 0]);
}

fn units(n: i64) -> i64 {
    from_surface(n * 1_000_000)
}

fn money(n: i64) -> i64 {
    n * 1_000_000
}

fn two_lots(method: CostBasisMethod) -> CostBasis {
    let mut basis = CostBasis::new(method);
    basis.acquire(day("2024-01-01"), units(10), money(1_000));
    basis.acquire(day("2024-02-01"), units(10), money(2_000));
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
    basis.acquire(day("2024-03-01"), units(1), money(300));
    basis.acquire(day("2024-01-01"), units(1), money(100));
    basis.acquire(day("2024-03-01"), units(1), money(301));
    let dates: Vec<String> = basis
        .lots()
        .iter()
        .map(|l| l.acquired_on.to_string())
        .collect();
    assert_eq!(dates, ["2024-01-01", "2024-03-01", "2024-03-01"]);
    assert_eq!(basis.take(units(2)).cost, money(400));
}

// CBM-020 — free shares are a lot at no cost, taken in their turn.
#[test]
fn free_shares_are_a_lot_at_no_cost() {
    let mut basis = CostBasis::new(Fifo);
    basis.acquire(day("2024-01-01"), units(10), money(1_000));
    basis.acquire(day("2024-02-01"), units(10), 0);
    assert_eq!(basis.take(units(15)).cost, money(1_000));
    assert_eq!(basis.average_price(), Some(0));
}

// CBM-022 (b) — a part's cost is rounded down and what is left over stays with the units
// still held, so a lot taken in thirds costs exactly what it cost.
#[test]
fn a_lot_taken_in_parts_costs_exactly_its_cost() {
    let mut basis = CostBasis::new(Fifo);
    basis.acquire(day("2024-01-01"), units(3), money(100));
    let costs: Vec<i64> = (0..3).map(|_| basis.take(units(1)).cost).collect();
    assert_eq!(costs, [33_333_333, 33_333_333, 33_333_334]);
    assert_eq!(costs.iter().sum::<i64>(), money(100));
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
    odd.acquire(day("2024-01-01"), 3, 0);
    odd.acquire(day("2024-01-02"), 3, 0);
    odd.shrink(1);
    let left: Vec<i128> = odd.lots().iter().map(|l| l.quantity).collect();
    assert_eq!(left, [2, 3]);
}

// CBM-027 — the average price is rounded down, and a fee returns the one it found.
#[test]
fn a_fee_returns_the_average_price_it_found() {
    let mut basis = CostBasis::new(Fifo);
    basis.acquire(day("2024-01-01"), units(1), 100);
    basis.acquire(day("2024-01-02"), units(2), 100);
    assert_eq!(basis.shrink(units(3)), 66);
    assert_eq!(basis.average_price(), None);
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
    basis.acquire(day("2024-01-01"), units(1), money(100));
    basis.shrink(units(1));
    basis.acquire(day("2024-02-01"), units(1), money(50));
    assert_eq!(basis.average_price(), Some(money(150)));
    assert_eq!(basis.take(units(1)).cost, money(150));
}

// CBM-022 — a lot at the ceiling of what is recorded is taken in part without
// overflowing: a cost of a trillion units of money for 10¹⁰ units.
#[test]
fn a_lot_at_the_ceiling_is_taken_in_part() {
    let mut basis = CostBasis::new(Fifo);
    let quantity = 10_000_000_000 * QUANTITY_UNIT as i64;
    basis.acquire(day("2024-01-01"), quantity, 1_000_000_000_000_000_000);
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
    basis.acquire_free(day("2024-03-15"), units(2));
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

// CBM-034 / CBM-021 (#1042) — the history reads in acquisition order: a lot a transfer carries
// in can be older than a lot already taken whole; the same day, in the order of the replay.
#[test]
fn the_history_reads_in_acquisition_order() {
    let mut basis = CostBasis::new(Fifo);
    basis.acquire(day("2024-03-01"), units(5), money(500));
    basis.take(units(5));
    let carried = |acquired_on: &str, quantity: i64| CarriedLot {
        acquired_on: day(acquired_on),
        quantity: units(quantity),
        cost: money(100),
        free: false,
    };
    basis.acquire_carried(&[carried("2024-02-01", 2), carried("2024-03-01", 3)]);

    let history = basis.history();
    let seen: Vec<(String, i128)> = history
        .iter()
        .map(|lot| (lot.acquired_on.to_string(), lot.acquired))
        .collect();
    assert_eq!(
        seen,
        [
            ("2024-02-01".to_string(), units(2) as i128),
            ("2024-03-01".to_string(), units(5) as i128),
            ("2024-03-01".to_string(), units(3) as i128),
        ]
    );
}

// EXP-026 — a removal names the lots it took: one taken whole, then one in part.
#[test]
fn a_removal_names_the_lots_it_took() {
    let mut basis = two_lots(Fifo);
    basis.take(units(15));
    let takes: Vec<(String, i128, i128)> = basis
        .last_takes()
        .iter()
        .map(|t| {
            (
                t.acquired_on.to_string(),
                t.quantity,
                t.cost / QUANTITY_UNIT,
            )
        })
        .collect();
    assert_eq!(
        takes,
        [
            (
                "2024-01-01".to_string(),
                units(10) as i128,
                money(1_000) as i128
            ),
            (
                "2024-02-01".to_string(),
                units(5) as i128,
                money(1_000) as i128
            ),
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
        acquired_on: day(date),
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
        basis.acquire(day("2024-01-15"), units(2), 0);
        basis.quantity()
    };
    assert_eq!(run(Fifo), run(WeightedAverage));
}
