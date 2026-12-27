use super::*;
use crate::context::account::domain::entered;
use crate::shared::domain::quantity::from_surface;

const COIN: &str = "asset-coin";

fn micro(v: i64) -> i64 {
    v * 1_000_000
}

fn funded() -> Account {
    let mut acc = Account::restore_with_positions(
        "acc-1".to_string(),
        "Wallet".to_string(),
        String::new(),
        "EUR".to_string(),
        false,
        vec![],
        vec![],
    );
    acc.record_deposit(entered("2020-01-01"), micro(1_000_000), None)
        .unwrap();
    acc
}

fn buy(acc: &mut Account, date: &str, quantity: i64, price: i64) {
    acc.buy_holding(TradeOp {
        asset_id: COIN.to_string(),
        date: entered(date),
        quantity: from_surface(micro(quantity)),
        unit_price: micro(price),
        exchange_rate: micro(1),
        fees: 0,
        total_amount: None,
        note: None,
    })
    .unwrap();
}

fn write_off(
    acc: &mut Account,
    date: &str,
    quantity: i64,
    reason: WriteOffReason,
) -> Result<Transaction> {
    let tx = Transaction::write_off(
        acc.id.clone(),
        COIN.to_string(),
        entered(date),
        from_surface(quantity),
        reason,
        Some("to a hardware wallet".to_string()),
    )?;
    acc.apply_write_off(tx)
}

fn holding(acc: &Account) -> Holding {
    acc.holdings
        .iter()
        .find(|h| h.asset_id == COIN)
        .cloned()
        .expect("the coin is held")
}

fn error_of(result: Result<Transaction>) -> AccountError {
    result
        .unwrap_err()
        .downcast::<AccountError>()
        .expect("an account error")
}

// WOF-020/021 (#550) — 10 bought at 100: writing off 2 leaves 8 at an average of 100,
// takes 200 out of the cost, moves no cash, and its realized P&L is −200.
#[test]
fn wof_020_a_write_off_leaves_at_its_cost_without_cash() {
    let mut acc = funded();
    buy(&mut acc, "2024-01-02", 10, 100);
    let cash_before = acc.holding_quantity(&acc.cash_asset_id());

    let tx = write_off(&mut acc, "2024-03-01", micro(2), WriteOffReason::NetworkFee).unwrap();

    assert_eq!(tx.transaction_type, TransactionType::WriteOff);
    assert_eq!(tx.write_off_reason, Some(WriteOffReason::NetworkFee));
    assert_eq!((tx.total_amount, tx.unit_price, tx.fees), (0, 0, 0));
    assert_eq!(tx.realized_pnl, Some(-micro(200)));
    let coin = holding(&acc);
    assert_eq!(
        coin.quantity,
        crate::shared::domain::quantity::from_surface(micro(8))
    );
    assert_eq!(coin.average_price, micro(100));
    assert_eq!(coin.total_realized_pnl, -micro(200));
    assert_eq!(acc.holding_quantity(&acc.cash_asset_id()), cash_before);
}

// WOF-021 — a holding at zero cost realizes nothing.
#[test]
fn wof_021_a_write_off_of_a_zero_cost_holding_realizes_nothing() {
    let mut acc = funded();
    acc.open_holding(
        COIN.to_string(),
        entered("2024-01-02"),
        from_surface(micro(5)),
        0,
        micro(1),
    )
    .unwrap();
    let tx = write_off(&mut acc, "2024-03-01", micro(1), WriteOffReason::Dust).unwrap();
    assert_eq!(tx.realized_pnl, Some(0));
}

// WOF-010 — refused on the cash line, on a position not held on its date, and above
// what is held then.
#[test]
fn wof_010_a_write_off_is_refused_where_nothing_or_too_little_is_held() {
    let mut acc = funded();
    let cash = Transaction::write_off(
        acc.id.clone(),
        acc.cash_asset_id(),
        entered("2024-03-01"),
        micro(1),
        WriteOffReason::Other,
        None,
    )
    .unwrap();
    assert!(matches!(
        acc.apply_write_off(cash)
            .unwrap_err()
            .downcast::<AccountError>(),
        Ok(AccountError::TradeOnCashAsset)
    ));
    buy(&mut acc, "2024-01-02", 10, 100);
    assert!(matches!(
        error_of(write_off(
            &mut acc,
            "2023-12-31",
            micro(1),
            WriteOffReason::Lost
        )),
        AccountError::ClosedPosition
    ));
    assert!(matches!(
        error_of(write_off(
            &mut acc,
            "2024-03-01",
            micro(11),
            WriteOffReason::Lost
        )),
        AccountError::Oversell { .. }
    ));
    assert_eq!(
        holding(&acc).quantity,
        crate::shared::domain::quantity::from_surface(micro(10)),
        "a refusal changes nothing"
    );
}

// WOF-012 — a backdated write-off that leaves a later sale oversold is refused.
#[test]
fn wof_012_a_backdated_write_off_that_oversells_a_later_sale_is_refused() {
    let mut acc = funded();
    buy(&mut acc, "2024-01-02", 10, 100);
    acc.sell_holding(TradeOp {
        asset_id: COIN.into(),
        date: entered("2024-06-01"),
        quantity: from_surface(micro(8)),
        unit_price: micro(120),
        exchange_rate: micro(1),
        fees: 0,
        total_amount: None,
        note: None,
    })
    .unwrap();
    assert!(matches!(
        error_of(write_off(
            &mut acc,
            "2024-03-01",
            micro(5),
            WriteOffReason::Lost
        )),
        AccountError::CascadingOversell
    ));
    assert_eq!(
        holding(&acc).quantity,
        crate::shared::domain::quantity::from_surface(micro(2))
    );
}

// WOF-032 — correcting or removing the purchase a later write-off draws on is refused
// when the replay leaves that write-off above what is held at its date.
#[test]
fn wof_032_an_edit_that_oversells_a_later_write_off_is_refused() {
    let mut acc = funded();
    buy(&mut acc, "2024-01-02", 10, 100);
    write_off(&mut acc, "2024-03-01", micro(8), WriteOffReason::Lost).unwrap();
    let purchase = acc
        .transactions
        .iter()
        .find(|t| t.transaction_type == TransactionType::Purchase)
        .unwrap()
        .id
        .clone();
    let corrected = acc.correct_transaction(
        &purchase,
        CorrectionTerms {
            date: entered("2024-01-02"),
            quantity: from_surface(micro(5)),
            unit_price: micro(100),
            exchange_rate: micro(1),
            fees: 0,
            total_amount: None,
            note: None,
        },
    );
    assert!(matches!(
        corrected.unwrap_err().downcast_ref::<AccountError>(),
        Some(AccountError::CascadingOversell)
    ));
    assert!(acc.cancel_transaction(&purchase).is_err());
    assert_eq!(
        holding(&acc).quantity,
        crate::shared::domain::quantity::from_surface(micro(2))
    );
}

// WOF-040 — removing a write-off restores the holding exactly.
#[test]
fn wof_040_removing_a_write_off_restores_the_holding() {
    let mut acc = funded();
    buy(&mut acc, "2024-01-02", 10, 100);
    let before = holding(&acc);
    let tx = write_off(&mut acc, "2024-03-01", micro(3), WriteOffReason::Lost).unwrap();
    acc.cancel_transaction(&tx.id).unwrap();
    let after = holding(&acc);
    assert_eq!(
        (
            after.quantity,
            after.average_price,
            after.total_realized_pnl
        ),
        (
            before.quantity,
            before.average_price,
            before.total_realized_pnl
        )
    );
}

// WOF-030 — a write-off's quantity and reason are corrected, the holding replayed.
#[test]
fn wof_030_a_write_off_is_corrected_reason_included() {
    let mut acc = funded();
    buy(&mut acc, "2024-01-02", 10, 100);
    let tx = write_off(&mut acc, "2024-03-01", micro(2), WriteOffReason::Lost).unwrap();
    let corrected = acc
        .correct_write_off(
            &tx.id,
            entered("2024-03-01"),
            from_surface(micro(3)),
            WriteOffReason::Dust,
            None,
        )
        .unwrap();
    assert_eq!(corrected.write_off_reason, Some(WriteOffReason::Dust));
    assert_eq!(corrected.realized_pnl, Some(-micro(300)));
    assert_eq!(
        holding(&acc).quantity,
        crate::shared::domain::quantity::from_surface(micro(7))
    );
    let recorded = acc
        .pending_changes
        .iter()
        .filter(|change| matches!(change, AccountChange::TransactionUpdated(t) if t.id == tx.id))
        .count();
    assert_eq!(recorded, 1, "the corrected write-off is recorded once");
}

// WOF-033 — a stored write-off without a reason is refused when corrected without one,
// never given one the user did not choose.
#[test]
fn wof_033_a_write_off_without_a_reason_is_never_given_one() {
    let mut acc = funded();
    buy(&mut acc, "2024-01-02", 10, 100);
    let tx = write_off(&mut acc, "2024-03-01", micro(2), WriteOffReason::Lost).unwrap();
    let stored = acc.transactions.iter_mut().find(|t| t.id == tx.id).unwrap();
    stored.write_off_reason = None;
    let refusal = acc
        .correct_transaction(
            &tx.id,
            CorrectionTerms {
                date: entered("2024-03-01"),
                quantity: from_surface(micro(3)),
                unit_price: 0,
                exchange_rate: micro(1),
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .unwrap_err();
    assert!(matches!(
        refusal.downcast::<AccountError>(),
        Ok(AccountError::WriteOffWithoutReason)
    ));
    let kept = acc.transactions.iter().find(|t| t.id == tx.id).unwrap();
    assert_eq!(kept.write_off_reason, None);
    assert_eq!(
        kept.quantity,
        crate::shared::domain::quantity::from_surface(micro(2))
    );
}

// WOF-033 — a write-off without a reason takes the one its correction names, and can be
// deleted.
#[test]
fn wof_033_a_write_off_without_a_reason_takes_the_one_named_or_is_deleted() {
    let mut acc = funded();
    buy(&mut acc, "2024-01-02", 10, 100);
    let unnamed = |acc: &mut Account| {
        let tx = write_off(acc, "2024-03-01", micro(1), WriteOffReason::Lost).unwrap();
        acc.transactions
            .iter_mut()
            .find(|t| t.id == tx.id)
            .unwrap()
            .write_off_reason = None;
        tx.id
    };
    let named = unnamed(&mut acc);
    let corrected = acc
        .correct_write_off(
            &named,
            entered("2024-03-01"),
            from_surface(micro(1)),
            WriteOffReason::Dust,
            None,
        )
        .unwrap();
    assert_eq!(corrected.write_off_reason, Some(WriteOffReason::Dust));
    let deleted = unnamed(&mut acc);
    acc.cancel_transaction(&deleted).unwrap();
    assert!(acc.transactions.iter().all(|t| t.id != deleted));
}

// WOF-030 / #607 — a write-off's correction is refused as its recording is: above what
// was held on the corrected date, itself left out, with that figure; on a date with
// nothing held; and leaving a later sale short. A refusal keeps the reason.
#[test]
fn wof_030_a_correction_is_refused_as_the_recording_is() {
    let mut acc = funded();
    buy(&mut acc, "2024-01-02", 10, 100);
    let tx = write_off(&mut acc, "2024-03-01", micro(2), WriteOffReason::Lost).unwrap();
    let correct = |acc: &mut Account, date: &str, quantity: i64| {
        error_of(acc.correct_write_off(
            &tx.id,
            entered(date),
            from_surface(quantity),
            WriteOffReason::Dust,
            None,
        ))
    };
    assert!(matches!(
        correct(&mut acc, "2024-03-01", micro(11)),
        AccountError::Oversell {
            available: 1_000_000_000,
            requested: 1_100_000_000
        }
    ));
    assert!(matches!(
        correct(&mut acc, "2023-12-31", micro(1)),
        AccountError::ClosedPosition
    ));
    acc.sell_holding(TradeOp {
        asset_id: COIN.into(),
        date: entered("2024-06-01"),
        quantity: from_surface(micro(7)),
        unit_price: micro(120),
        exchange_rate: micro(1),
        fees: 0,
        total_amount: None,
        note: None,
    })
    .unwrap();
    assert!(matches!(
        correct(&mut acc, "2024-03-01", micro(4)),
        AccountError::CascadingOversell
    ));
    let kept = acc.transactions.iter().find(|t| t.id == tx.id).unwrap();
    assert_eq!(kept.write_off_reason, Some(WriteOffReason::Lost));
    assert_eq!(
        kept.quantity,
        crate::shared::domain::quantity::from_surface(micro(2))
    );
}

// SEL-030 / #607 — a sale's correction is refused against what was held just before it,
// itself left out, with that figure; a sale's recording against what was held on its
// date (SEL-021), a backdated one leaving a later sale short as a cascade (SEL-032).
#[test]
fn sel_030_a_sale_is_refused_against_what_was_held_then() {
    let mut acc = funded();
    buy(&mut acc, "2024-01-02", 10, 100);
    buy(&mut acc, "2024-05-02", 10, 100);
    let sale = acc
        .sell_holding(TradeOp {
            asset_id: COIN.into(),
            date: entered("2024-03-01"),
            quantity: from_surface(micro(4)),
            unit_price: micro(120),
            exchange_rate: micro(1),
            fees: 0,
            total_amount: None,
            note: None,
        })
        .unwrap()
        .clone();
    let corrected = acc.correct_transaction(
        &sale.id,
        CorrectionTerms {
            date: entered("2024-03-01"),
            quantity: from_surface(micro(12)),
            unit_price: micro(120),
            exchange_rate: micro(1),
            fees: 0,
            total_amount: None,
            note: None,
        },
    );
    assert!(matches!(
        error_of(corrected.cloned()),
        AccountError::Oversell {
            available: 1_000_000_000,
            requested: 1_200_000_000
        }
    ));
    // Sixteen held today, six on 2024-04-01: a backdated sale names the six.
    let backdated = acc.sell_holding(TradeOp {
        asset_id: COIN.into(),
        date: entered("2024-04-01"),
        quantity: from_surface(micro(11)),
        unit_price: micro(120),
        exchange_rate: micro(1),
        fees: 0,
        total_amount: None,
        note: None,
    });
    assert!(matches!(
        error_of(backdated.cloned()),
        AccountError::Oversell {
            available: 600_000_000,
            requested: 1_100_000_000
        }
    ));
}
