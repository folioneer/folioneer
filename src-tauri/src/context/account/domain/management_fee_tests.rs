//! A management fee taken in units, through the account (FEE-023, FEE-027, CBM-027).

use super::*;
use crate::context::account::domain::entered;
use crate::shared::domain::quantity::from_surface;

fn micro(v: i64) -> i64 {
    v * 1_000_000
}

fn cash_seeded_account() -> Account {
    let mut acc = Account::restore_with_positions(
        "acc-1".to_string(),
        "Test".to_string(),
        String::new(),
        "EUR".to_string(),
        true,
        Vec::new(),
        Vec::new(),
    );
    acc.record_deposit(entered("2020-01-01"), 1_000_000_000_000, None)
        .unwrap();
    acc
}

fn buy(acc: &mut Account, date: &str, units: i64, price: i64) -> String {
    acc.buy_holding(TradeOp {
        asset_id: "asset-xyz".to_string(),
        date: entered(date),
        quantity: from_surface(micro(units)),
        unit_price: micro(price),
        exchange_rate: micro(1),
        fees: 0,
        total_amount: None,
        note: None,
    })
    .unwrap()
    .id
    .clone()
}

// CBM-027 — a fee that takes every unit leaves the average price it found, as a sale does, and
// not the one a sale before it found: 5 units left at 100, then 5 more at 200.
#[test]
fn cbm_027_a_holding_emptied_by_a_fee_keeps_its_average_price() {
    for method in [CostBasisMethod::WeightedAverage, CostBasisMethod::Fifo] {
        let mut acc = cash_seeded_account().with_cost_basis_method(method);
        buy(&mut acc, "2024-01-01", 10, 100);
        acc.sell_holding(TradeOp {
            asset_id: "asset-xyz".to_string(),
            date: entered("2024-02-01"),
            quantity: from_surface(micro(5)),
            unit_price: micro(300),
            exchange_rate: micro(1),
            fees: 0,
            total_amount: None,
            note: None,
        })
        .unwrap();
        buy(&mut acc, "2024-03-01", 5, 200);

        let fee = Transaction::management_fee(
            acc.id.clone(),
            "asset-xyz".to_string(),
            entered("2024-06-01"),
            from_surface(micro(10)),
            None,
        )
        .unwrap();
        acc.apply_management_fee(fee).unwrap();

        let holding = acc
            .holdings
            .iter()
            .find(|h| h.asset_id == "asset-xyz")
            .expect("the closed holding");
        assert_eq!(
            (holding.quantity, holding.average_price),
            (0, micro(150)),
            "{method:?}"
        );
    }
}

// FEE-027 — a replay that reaches a management fee with fewer shares than it removes is
// refused as a downstream oversell, whatever was changed before it: buy 100, a fee
// removes 10, cancelling the purchase leaves the fee nothing to remove.
#[test]
fn fee_027_a_fee_left_without_its_shares_is_a_cascading_oversell() {
    let mut acc = cash_seeded_account();
    let purchase_id = buy(&mut acc, "2024-01-01", 100, 1);
    let fee = Transaction::management_fee(
        acc.id.clone(),
        "asset-xyz".to_string(),
        entered("2024-06-01"),
        from_surface(micro(10)),
        None,
    )
    .unwrap();
    acc.apply_management_fee(fee).unwrap();

    let err = acc.cancel_transaction(&purchase_id).unwrap_err();

    assert!(
        matches!(
            err.downcast_ref::<AccountError>(),
            Some(AccountError::CascadingOversell)
        ),
        "expected CascadingOversell, got: {err}"
    );
}

#[test]
fn fee_023_correct_management_fee_transaction_updates_holding() {
    // FEE-023 — like FreeShares, a ManagementFee correction keeps total_amount = 0
    // by routing through the dedicated management_fee_with_id branch (not the
    // generic validator, which rejects total_amount = 0).
    let mut acc = cash_seeded_account();
    buy(&mut acc, "2024-01-01", 10, 100);

    let fee_tx = Transaction::management_fee(
        acc.id.clone(),
        "asset-xyz".to_string(),
        entered("2024-06-01"),
        from_surface(micro(2)),
        None,
    )
    .unwrap();
    let fee_id = fee_tx.id.clone();
    acc.apply_management_fee(fee_tx).unwrap();
    // Post: quantity = 8

    // Correct the deduction: change the removed quantity from 2 to 3.
    let corrected = acc
        .correct_transaction(
            &fee_id,
            CorrectionTerms { date: entered("2024-06-01"), quantity: from_surface(micro(3)), unit_price: // new removed quantity
            0, exchange_rate: // unit_price = 0 (no acquisition cost)
            1_000_000, fees: // exchange_rate = 1.0 (no FX leg)
            0, total_amount: // fees = 0
            None, note: // total_amount (typed-total mode unused here)
            Some("Corrected fee".to_string()) },
        )
        .unwrap();

    assert_eq!(
        corrected.total_amount, 0,
        "corrected ManagementFee total_amount must remain 0"
    );
    let holding = acc
        .holdings
        .iter()
        .find(|h| h.asset_id == "asset-xyz")
        .expect("asset-xyz holding must exist after fee correction");
    assert_eq!(
        holding.quantity,
        crate::shared::domain::quantity::from_surface(micro(7)),
        "holding quantity must reflect the corrected fee deduction (FEE-023)"
    );
}
