use super::*;
use crate::shared::domain::iso_date::day;
use crate::shared::domain::quantity::from_surface;

fn units(n: i64) -> i64 {
    from_surface(n * 1_000_000)
}

fn row(id: &str, kind: TransactionType, date: &str, quantity: i64, total: i64) -> Transaction {
    Transaction::restore(
        id.into(),
        "acc".into(),
        "asset".into(),
        kind,
        day(date),
        quantity,
        0,
        1_000_000,
        0,
        total,
        None,
        None,
        format!("{date}T00:00:00Z"),
    )
}

fn lot(date: &str, quantity: i64, cost: i64) -> CarriedLot {
    CarriedLot {
        acquired_on: day(date),
        quantity,
        cost,
        free: false,
    }
}

// EXP-026A / CBM-024 — a sale after a transfer in takes the lots it carried, each named
// by the date the sending account acquired it on; one carrying none is one lot dated
// the transfer, as is one whose lots do not add up to it.
#[test]
fn exp_026a_a_lot_a_transfer_in_brought_keeps_its_date() {
    let carried = vec![
        lot("2024-02-01", units(10), 1_000),
        lot("2024-03-01", units(5), 1_000),
    ];
    let dates = |transfer_in: Transaction| {
        let sale = row(
            "sale",
            TransactionType::Sell,
            "2024-05-01",
            units(12),
            3_000,
        );
        Account::removal_lots_in(&[transfer_in, sale], CostBasisMethod::Fifo)
            .into_iter()
            .map(|l| (l.acquired_on, l.quantity, l.cost))
            .collect::<Vec<_>>()
    };
    let transfer_in = || {
        row(
            "in",
            TransactionType::TransferIn,
            "2024-04-01",
            units(15),
            2_000,
        )
    };
    assert_eq!(
        dates(transfer_in().with_carried_lots(carried.clone())),
        [
            (day("2024-02-01"), units(10), 1_000),
            (day("2024-03-01"), units(2), 400),
        ]
    );
    assert_eq!(
        dates(transfer_in()),
        [(day("2024-04-01"), units(12), 1_600)]
    );
    let short = vec![lot("2024-02-01", units(10), 1_000)];
    assert_eq!(
        dates(transfer_in().with_carried_lots(short)),
        [(day("2024-04-01"), units(12), 1_600)]
    );
}

// CBM-024 (b) — converted lots add up to the converted cost, what the roundings leave
// over going to the most recent lot.
#[test]
fn cbm_024_converted_lots_add_up_to_the_cost_received() {
    let lots = vec![
        lot("2024-01-01", 1, 1),
        lot("2024-02-01", 1, 1),
        lot("2024-03-01", 1, 1),
    ];
    let received = converted_cost(3, 1_500_000);
    let costs: Vec<i64> = received_lots(&lots, 1_500_000, received)
        .iter()
        .map(|l| l.cost)
        .collect();
    assert_eq!((received, costs), (4, vec![1, 1, 2]));
}
