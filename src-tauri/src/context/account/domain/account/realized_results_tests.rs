use super::*;
use crate::context::account::domain::entered;
use crate::shared::domain::quantity::from_surface;

const ARDENT: &str = "asset-ardent";
const RATE: i64 = 1_000_000;

fn micro(v: i64) -> i64 {
    v * 1_000_000
}

fn buy(acc: &mut Account, date: &str, price: i64) {
    acc.buy_holding(TradeOp {
        asset_id: ARDENT.to_string(),
        date: entered(date),
        quantity: from_surface(micro(10)),
        unit_price: micro(price),
        exchange_rate: RATE,
        fees: 0,
        total_amount: None,
        note: None,
    })
    .expect("a purchase");
}

/// 10 shares bought at 20.00 on 10 June and 5 sold at 30.00 on 1 September, read back as
/// stored; the sale's id.
fn stored_account(method: CostBasisMethod) -> (Account, String) {
    let empty = Account::restore_with_positions(
        "acc-1".to_string(),
        "Broker".to_string(),
        String::new(),
        "EUR".to_string(),
        false,
        vec![],
        vec![],
    );
    let mut acc = empty.with_cost_basis_method(method);
    acc.record_deposit(entered("2020-01-01"), micro(1_000), None)
        .expect("a deposit");
    buy(&mut acc, "2024-06-10", 20);
    let sale = acc
        .sell_holding(TradeOp {
            asset_id: ARDENT.to_string(),
            date: entered("2024-09-01"),
            quantity: from_surface(micro(5)),
            unit_price: micro(30),
            exchange_rate: RATE,
            fees: 0,
            total_amount: None,
            note: None,
        })
        .expect("a sale")
        .id
        .clone();
    let stored = Account::restore_with_positions(
        "acc-1".to_string(),
        "Broker".to_string(),
        String::new(),
        "EUR".to_string(),
        false,
        acc.holdings.clone(),
        acc.transactions.clone(),
    )
    .with_cost_basis_method(method);
    (stored, sale)
}

/// What is queued for the sale, once an old purchase at 10.00 is recorded and the results
/// restated.
fn queued_for_the_sale(method: CostBasisMethod, purchased_on: &str) -> Vec<Option<i64>> {
    let (mut acc, sale) = stored_account(method);
    buy(&mut acc, purchased_on, 10);
    acc.restate_realized_results();
    acc.pending_changes()
        .iter()
        .filter_map(|change| match change {
            AccountChange::TransactionUpdated(tx) if tx.id == sale => Some(tx.realized_pnl),
            _ => None,
        })
        .collect()
}

// SEL-039 — the sale is queued with its new result: on average its shares cost 15.00, and
// under FIFO it takes the old purchase's, at 10.00.
#[test]
fn sel_039_a_sale_whose_cost_moved_is_queued_with_its_result() {
    let method = CostBasisMethod::WeightedAverage;
    assert_eq!(queued_for_the_sale(method, "2024-05-02"), [Some(micro(75))]);
    let method = CostBasisMethod::Fifo;
    assert_eq!(
        queued_for_the_sale(method, "2024-05-02"),
        [Some(micro(100))]
    );
}

// SEL-039 — a purchase after the sale leaves it out of the write.
#[test]
fn sel_039_a_sale_whose_cost_stays_is_not_written() {
    let method = CostBasisMethod::WeightedAverage;
    assert!(queued_for_the_sale(method, "2024-10-01").is_empty());
}
