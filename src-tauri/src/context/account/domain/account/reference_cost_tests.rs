use super::*;
use crate::shared::domain::iso_date::day;
use crate::shared::domain::quantity::from_surface;

const BEFORE_ANY_RATE: &str = "2023-05-02";
const AT_80: &str = "2024-02-05";
const AT_90: &str = "2024-07-01";
const LATER: &str = "2024-09-02";

fn units(n: i64) -> i64 {
    from_surface(n * 1_000_000)
}

/// What a dollar was worth in euros on or before a date: nothing recorded before 2024.
fn dollar(currency: &str, date: Date) -> Option<i64> {
    assert_eq!(currency, "USD");
    match date {
        date if date >= day(AT_90) => Some(900_000),
        date if date >= day("2024-01-01") => Some(800_000),
        _ => None,
    }
}

fn account(id: &str, currency: &str, method: CostBasisMethod) -> Account {
    let account = Account::restore(id.into(), id.into(), String::new(), currency.into(), false);
    account.with_cost_basis_method(method)
}

fn row(asset: &str, kind: TransactionType, date: &str, quantity: i64, total: i64) -> Transaction {
    Transaction::restore(
        format!("{asset}-{kind}-{date}"),
        "account".into(),
        asset.into(),
        kind,
        day(date),
        units(quantity),
        0,
        1_000_000,
        0,
        total * 1_000_000,
        None,
        None,
        format!("{date}T00:00:00Z"),
    )
}

fn bought(date: &str, quantity: i64, total: i64) -> Transaction {
    row("ARD", TransactionType::Purchase, date, quantity, total)
}

fn sold(date: &str, quantity: i64) -> Transaction {
    row("ARD", TransactionType::Sell, date, quantity, 0)
}

fn lot(date: &str, quantity: i64, cost: i64) -> CarriedLot {
    CarriedLot {
        acquired_on: day(date),
        quantity: units(quantity),
        cost: cost * 1_000_000,
        free: false,
    }
}

fn side(kind: TransactionType, date: &str, quantity: i64, total: i64) -> Transaction {
    row("ARD", kind, date, quantity, total).with_transfer_id(Some("moved".into()))
}

/// The cost in euros of `asset` held in `account`, in whole euros at a dollar worth 1, and
/// whether a part of it had no rate.
fn cost(ledger: &[(Account, Vec<Transaction>)], account: &str, asset: &str) -> (i64, bool) {
    let costs = reference_costs(ledger, "EUR", dollar);
    let cost = costs[&(account.to_string(), asset.to_string())];
    (cost.at(1_000_000) / 1_000_000, cost.is_partly_unrated())
}

// ACC-027C — free shares, a split and a management fee leave the whole cost; a write-off takes
// its share of it.
#[test]
fn acc_027c_only_a_removal_at_cost_takes_a_share_of_it() {
    let mut split = row("ARD", TransactionType::Split, LATER, 0, 0);
    split.split_factor = Some(2_000_000);
    let mut rows = vec![
        bought(AT_80, 10, 1_000),
        row("ARD", TransactionType::FreeShares, AT_90, 10, 0),
        split,
        row("ARD", TransactionType::ManagementFee, "2024-10-01", 8, 0),
    ];
    let held = |rows: &[Transaction]| {
        let broker = account("broker", "USD", CostBasisMethod::WeightedAverage);
        cost(&[(broker, rows.to_vec())], "broker", "ARD")
    };
    assert_eq!(held(&rows), (800, false));
    // 32 shares are left; half of them are written off.
    rows.push(row("ARD", TransactionType::WriteOff, "2024-11-04", 16, 0));
    assert_eq!(held(&rows), (400, false));
}

// ACC-027C — a return of capital takes from the cost in the reference currency the share it
// takes from the cost (ROC-021, ROC-022).
#[test]
fn acc_027c_a_return_of_capital_takes_its_share_of_the_cost() {
    for method in [CostBasisMethod::WeightedAverage, CostBasisMethod::Fifo] {
        let rows = vec![
            bought(AT_80, 10, 1_000),
            row("ARD", TransactionType::ReturnOfCapital, AT_90, 0, 250),
        ];
        let ledger = [(account("broker", "USD", method), rows)];
        assert_eq!(cost(&ledger, "broker", "ARD"), (600, false), "{method:?}");
    }
}

// ACC-027F — an unrated cost sold whole is gone, whatever the average price rounds, and shares
// bought again at a recorded rate are not partly unrated.
#[test]
fn acc_027f_nothing_unrated_is_left_once_everything_is_sold() {
    for method in [CostBasisMethod::WeightedAverage, CostBasisMethod::Fifo] {
        let rows = vec![
            bought(BEFORE_ANY_RATE, 3, 1_000),
            sold(AT_80, 3),
            bought(AT_90, 10, 1_000),
        ];
        let ledger = [(account("broker", "USD", method), rows)];
        assert_eq!(cost(&ledger, "broker", "ARD"), (900, false), "{method:?}");
    }
}

// ACC-027D — a spin-off moves the percentage of the cost it gives, at the rate it was paid.
#[test]
fn acc_027d_a_spin_off_shares_the_cost_between_the_two_assets() {
    let part = |asset: &str, kind, quantity, total| {
        let mut part = row(asset, kind, AT_90, quantity, total);
        part.share_exchange_id = Some("spun off".into());
        part
    };
    let mut given = part("ARD", TransactionType::ShareExchangeGiven, 0, 200);
    given.spin_off_percentage = Some(20_000_000);
    let received = part("BOR", TransactionType::ShareExchangeReceived, 5, 200);
    for method in [CostBasisMethod::WeightedAverage, CostBasisMethod::Fifo] {
        let rows = vec![bought(AT_80, 10, 1_000), given.clone(), received.clone()];
        let ledger = [(account("broker", "USD", method), rows)];
        assert_eq!(cost(&ledger, "broker", "ARD"), (640, false), "{method:?}");
        assert_eq!(cost(&ledger, "broker", "BOR"), (160, false), "{method:?}");
    }
}

/// Ten shares at 100 with a dollar at 0.80 and ten more at 0.90, all moved to the bank under
/// `method`, `received` being the side it holds, then ten sold there.
fn moved_then_half_sold(method: CostBasisMethod, received: Transaction) -> (i64, bool) {
    let sent = vec![
        bought(AT_80, 10, 1_000),
        bought(AT_90, 10, 1_000),
        side(TransactionType::TransferOut, LATER, 20, 2_000),
    ];
    // The bank comes first: its side waits for the broker's.
    let ledger = [
        (
            account("bank", "USD", method),
            vec![received, sold("2024-10-01", 10)],
        ),
        (account("broker", "USD", CostBasisMethod::Fifo), sent),
    ];
    cost(&ledger, "bank", "ARD")
}

// ACC-027D — each lot moved keeps its own cost; without its lots, or in an account at the
// average cost, the whole is what moves.
#[test]
fn acc_027d_the_lots_moved_keep_their_own_costs() {
    let whole = || side(TransactionType::TransferIn, LATER, 20, 2_000);
    let by_lots = || whole().with_carried_lots(vec![lot(AT_80, 10, 1_000), lot(AT_90, 10, 1_000)]);
    let fifo = CostBasisMethod::Fifo;
    let average = CostBasisMethod::WeightedAverage;
    assert_eq!(moved_then_half_sold(fifo, by_lots()), (900, false));
    assert_eq!(moved_then_half_sold(fifo, whole()), (850, false));
    assert_eq!(moved_then_half_sold(average, by_lots()), (850, false));
}

// ACC-027E — the other side gone, each lot takes the rate of the day it was acquired.
#[test]
fn acc_027e_the_other_side_gone_each_lot_takes_the_rate_of_its_day() {
    let received = side(TransactionType::TransferIn, LATER, 20, 2_000)
        .with_carried_lots(vec![lot(AT_80, 10, 1_000), lot(AT_90, 10, 1_000)]);
    let bank = account("bank", "USD", CostBasisMethod::Fifo);
    let ledger = [(bank, vec![received, sold("2024-10-01", 10)])];
    assert_eq!(cost(&ledger, "bank", "ARD"), (900, false));
}

// ACC-027E — an average holds no lot: whatever lots the transfer brought, its own date gives the
// rate.
#[test]
fn acc_027e_the_other_side_gone_an_average_takes_the_rate_of_the_transfers_day() {
    let received = side(TransactionType::TransferIn, LATER, 20, 2_000)
        .with_carried_lots(vec![lot(AT_80, 10, 1_000), lot(AT_90, 10, 1_000)]);
    let bank = account("bank", "USD", CostBasisMethod::WeightedAverage);
    let ledger = [(bank, vec![received])];
    assert_eq!(cost(&ledger, "bank", "ARD"), (1_800, false));
}

// ACC-027C — the share that leaves is right up to the largest amount recorded, under both
// methods, and nothing is left once everything is sold.
#[test]
fn acc_027c_a_large_cost_leaves_by_the_same_share_as_a_small_one() {
    const LARGEST: i64 = i64::MAX / 1_000_000 / 10 * 10;
    for method in [CostBasisMethod::WeightedAverage, CostBasisMethod::Fifo] {
        for total in [200_000, 3_000_000, LARGEST] {
            let held = |sales: &[Transaction]| {
                let mut rows = vec![bought(AT_90, 10, total)];
                rows.extend_from_slice(sales);
                cost(&[(account("broker", "USD", method), rows)], "broker", "ARD")
            };
            let whole = total / 10 * 9;
            assert_eq!(held(&[]), (whole, false), "{method:?} {total}");
            let part = sold(LATER, 4);
            let left = held(std::slice::from_ref(&part)).0;
            let expected = whole / 10 * 6;
            assert!((left - expected).abs() <= 10, "{method:?} {total}: {left}");
            let rest = sold("2024-10-01", 6);
            assert_eq!(held(&[part, rest]), (0, false), "{method:?} {total}");
        }
    }
}

// ACC-027F — an unrated cost moved to an account in another currency stays unrated, in that
// currency.
#[test]
fn acc_027f_an_unrated_cost_stays_so_in_the_account_it_moves_to() {
    let ledger = [
        (
            account("broker", "USD", CostBasisMethod::WeightedAverage),
            vec![
                bought(BEFORE_ANY_RATE, 10, 1_000),
                side(TransactionType::TransferOut, LATER, 10, 1_000),
            ],
        ),
        (
            account("bank", "GBP", CostBasisMethod::WeightedAverage),
            vec![side(TransactionType::TransferIn, LATER, 10, 750)],
        ),
    ];
    assert_eq!(cost(&ledger, "bank", "ARD"), (750, true));
    assert_eq!(cost(&ledger, "broker", "ARD"), (0, false));
}

// ACC-027A / ACC-027F — the value at the read date's rate less each cost in the reference
// currency; what had no rate counts at the read date's, and marks the figure.
#[test]
fn acc_027a_the_pnl_is_the_value_at_the_days_rate_less_the_costs() {
    let rated = ReferenceCost {
        converted: 800_000_000 * QUANTITY_UNIT,
        unrated: 0,
    };
    let unrated = ReferenceCost {
        converted: 0,
        unrated: 1_000_000_000 * QUANTITY_UNIT,
    };
    let pnl = ReferencePnl::of(1_000_000_000, 900_000, &[rated]);
    assert_eq!((pnl.amount, pnl.partly_unrated), (100_000_000, false));
    let pnl = ReferencePnl::of(2_200_000_000, 900_000, &[rated, unrated]);
    assert_eq!((pnl.amount, pnl.partly_unrated), (280_000_000, true));
}
