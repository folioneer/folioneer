use super::*;
use crate::context::account::domain::entered;
use crate::context::account::domain::{PaidIn, PaymentTerms};
use crate::shared::domain::iso_date::day;
use crate::shared::domain::quantity::from_surface;

const A: &str = "asset-a";
const B: &str = "asset-b";

fn micro(v: i64) -> i64 {
    v * 1_000_000
}

fn account() -> Account {
    Account::restore_with_positions(
        "acc-1".to_string(),
        "Test".to_string(),
        String::new(),
        "EUR".to_string(),
        false,
        vec![],
        vec![],
    )
}

// TRX-020 — a figure a write would store past the largest amount — a realized P&L,
// a cost moved, a unit cost, a holding's average or realized total — is refused before
// it is written; at the limit it stands.
#[test]
fn written_figures_within_limit_refuses_a_figure_past_the_limit() {
    use crate::shared::domain::amount::LARGEST_AMOUNT;
    let mut acc = account();
    acc.record_deposit(entered("2020-01-01"), micro(10), None)
        .unwrap();
    let written = acc.transactions.first().cloned().expect("the deposit");
    let held = acc.holdings.first().cloned().expect("the cash");
    let refused = |change: AccountChange| {
        let mut acc = account();
        acc.pending_changes.push(change);
        acc.written_figures_within_limit()
            .err()
            .map(|refusal| format!("{refusal:?}"))
    };
    let past = LARGEST_AMOUNT + 1;
    let with = |edit: &dyn Fn(&mut Transaction)| {
        let mut tx = written.clone();
        edit(&mut tx);
        AccountChange::TransactionUpdated(tx)
    };
    assert_eq!(
        refused(with(&|tx| tx.realized_pnl = Some(-past))),
        Some("AmountOutOfRange".to_string())
    );
    assert_eq!(
        refused(with(&|tx| tx.total_amount = past)),
        Some("AmountOutOfRange".to_string())
    );
    assert_eq!(
        refused(with(&|tx| tx.unit_price = past)),
        Some("UnitPriceOutOfRange".to_string())
    );
    let mut dear = held.clone();
    dear.average_price = past;
    assert_eq!(
        refused(AccountChange::HoldingUpserted(dear)),
        Some("UnitPriceOutOfRange".to_string())
    );
    let mut rich = held;
    rich.total_realized_pnl = past;
    assert_eq!(
        refused(AccountChange::HoldingUpserted(rich)),
        Some("AmountOutOfRange".to_string())
    );
    assert_eq!(
        refused(with(&|tx| {
            tx.realized_pnl = Some(-LARGEST_AMOUNT);
            tx.total_amount = LARGEST_AMOUNT;
            tx.unit_price = LARGEST_AMOUNT;
        })),
        None
    );
}

// TRX-020 / SPL-062 — a reverse split that would push the average past the largest amount
// is refused by the draft check as recording refuses it.
#[test]
fn a_split_draft_pushing_the_average_past_the_limit_is_refused() {
    let mut acc = account();
    acc.record_deposit(entered("2020-01-01"), micro(100_000_000_000), None)
        .unwrap();
    buy(&mut acc, A, "2020-02-01", 1, 100_000_000_000);
    // 1 : 1,000,000 — the factor at its smallest micro.
    let err = acc.preview_split(A, entered("2020-03-01"), 1).unwrap_err();
    assert!(
        matches!(
            err.downcast_ref::<AccountError>(),
            Some(AccountError::UnitPriceOutOfRange)
        ),
        "{err:?}"
    );
    assert!(acc
        .preview_split(A, entered("2020-03-01"), 2_000_000)
        .is_ok());
}

fn funded_account() -> Account {
    let mut acc = account();
    acc.record_deposit(entered("2020-01-01"), micro(1_000_000), None)
        .unwrap();
    acc
}

fn buy(acc: &mut Account, asset: &str, date: &str, quantity: i64, price: i64) -> String {
    acc.buy_holding(TradeOp {
        asset_id: asset.to_string(),
        date: entered(date),
        quantity: from_surface(micro(quantity)),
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

fn sell(acc: &mut Account, asset: &str, date: &str, quantity: i64, price: i64) -> String {
    acc.sell_holding(TradeOp {
        asset_id: asset.to_string(),
        date: entered(date),
        quantity: from_surface(micro(quantity)),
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

/// A transaction as the ledger holds it, unchecked.
fn held(asset: &str, kind: TransactionType, date: &str, quantity: i64, price: i64) -> Transaction {
    Transaction::new(
        "acc-1".to_string(),
        asset.to_string(),
        kind,
        entered(date),
        from_surface(micro(quantity)),
        micro(price),
        micro(1),
        0,
        micro(quantity * price),
        None,
        None,
    )
    .unwrap()
}

fn holding<'a>(acc: &'a Account, asset: &str) -> Option<&'a Holding> {
    acc.holdings.iter().find(|h| h.asset_id == asset)
}

fn realized_pnl(acc: &Account, tx_id: &str) -> Option<i64> {
    acc.transactions
        .iter()
        .find(|t| t.id == tx_id)
        .and_then(|t| t.realized_pnl)
}

/// The transactions the pending changes report as updated, in order.
fn updated(acc: &Account) -> Vec<String> {
    acc.pending_changes
        .iter()
        .filter_map(|change| match change {
            AccountChange::TransactionUpdated(tx) => Some(tx.id.clone()),
            _ => None,
        })
        .collect()
}

/// A: 10 bought at 100, 10 at 140, 5 sold at 150 (average 120, profit 150).
/// B: 10 bought at 200, 5 sold at 300 (profit 500). Returns the ids
/// (first purchase of A, second purchase of A, sale of A, sale of B).
fn two_assets(acc: &mut Account) -> (String, String, String, String) {
    let first = buy(acc, A, "2024-01-01", 10, 100);
    let second = buy(acc, A, "2024-01-02", 10, 140);
    let sale_a = sell(acc, A, "2024-01-03", 5, 150);
    buy(acc, B, "2024-01-01", 10, 200);
    let sale_b = sell(acc, B, "2024-01-03", 5, 300);
    acc.pending_changes.clear();
    (first, second, sale_a, sale_b)
}

// TRX-031 / SEL-032 — correcting a purchase recalculates its own asset: its holding and
// the profit of its sales; the other asset's holding and sales are left as they are
#[test]
fn correcting_a_purchase_recalculates_its_own_asset_only() {
    let mut acc = funded_account();
    let (first, _, sale_a, sale_b) = two_assets(&mut acc);

    acc.correct_transaction(
        &first,
        CorrectionTerms {
            date: entered("2024-01-01"),
            quantity: from_surface(micro(10)),
            unit_price: micro(60),
            exchange_rate: micro(1),
            fees: 0,
            total_amount: None,
            note: None,
        },
    )
    .unwrap();

    let a = holding(&acc, A).unwrap();
    assert_eq!(
        (a.quantity, a.average_price),
        (from_surface(micro(15)), micro(100))
    );
    assert_eq!(realized_pnl(&acc, &sale_a), Some(micro(250)));
    let b = holding(&acc, B).unwrap();
    assert_eq!(
        (b.quantity, b.average_price),
        (from_surface(micro(5)), micro(200))
    );
    assert_eq!(realized_pnl(&acc, &sale_b), Some(micro(500)));
    assert_eq!(updated(&acc), vec![sale_a, first]);
}

// CSH-042 — a correction the cash cannot pay for is refused, and every transaction
// stands as it was
#[test]
fn a_correction_the_cash_refuses_restores_every_transaction() {
    let mut acc = funded_account();
    let (first, ..) = two_assets(&mut acc);
    let figures = |acc: &Account| -> Vec<(String, i64, i64)> {
        acc.transactions
            .iter()
            .map(|t| (t.id.clone(), t.unit_price, t.total_amount))
            .collect()
    };
    let before = figures(&acc);

    let refused = acc
        .correct_transaction(
            &first,
            CorrectionTerms {
                date: entered("2024-01-01"),
                quantity: from_surface(micro(10)),
                unit_price: micro(1_000_000),
                exchange_rate: micro(1),
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .unwrap_err();

    assert!(
        matches!(
            refused.downcast_ref::<AccountError>(),
            Some(AccountError::InsufficientCash { .. })
        ),
        "expected InsufficientCash, got: {refused}"
    );
    assert_eq!(figures(&acc), before);
}

// SEL-032 — a correction that leaves a later sale without enough behind it is refused,
// and every transaction stands as it was
#[test]
fn a_correction_a_later_sale_refuses_restores_every_transaction() {
    let mut acc = funded_account();
    let purchase = buy(&mut acc, A, "2024-01-01", 10, 100);
    sell(&mut acc, A, "2024-01-03", 8, 150);
    let figures = |acc: &Account| -> Vec<(String, i64, i64)> {
        acc.transactions
            .iter()
            .map(|t| (t.id.clone(), t.quantity, t.total_amount))
            .collect()
    };
    let before = figures(&acc);

    let refused = acc
        .correct_transaction(
            &purchase,
            CorrectionTerms {
                date: entered("2024-01-01"),
                quantity: from_surface(micro(5)),
                unit_price: micro(100),
                exchange_rate: micro(1),
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .unwrap_err();

    assert!(
        matches!(
            refused.downcast_ref::<AccountError>(),
            Some(AccountError::CascadingOversell)
        ),
        "expected CascadingOversell, got: {refused}"
    );
    assert_eq!(figures(&acc), before);
}

// TRX-034 — cancelling the only transaction of an asset removes that holding and no other
#[test]
fn cancelling_the_last_transaction_of_an_asset_keeps_the_other_holdings() {
    let mut acc = funded_account();
    let only = buy(&mut acc, A, "2024-01-01", 10, 100);
    buy(&mut acc, B, "2024-01-01", 10, 200);

    acc.cancel_transaction(&only).unwrap();

    assert!(holding(&acc, A).is_none());
    assert_eq!(
        holding(&acc, B).map(|h| h.quantity),
        Some(crate::shared::domain::quantity::from_surface(micro(10)))
    );
    assert!(holding(&acc, &acc.cash_asset_id()).is_some());
}

// SEL-033 — cancelling a purchase recalculates the profit of its asset's sales only
#[test]
fn cancelling_a_purchase_updates_the_sales_of_its_asset_only() {
    let mut acc = funded_account();
    let (_, second, sale_a, sale_b) = two_assets(&mut acc);

    acc.cancel_transaction(&second).unwrap();

    assert_eq!(realized_pnl(&acc, &sale_a), Some(micro(250)));
    assert_eq!(realized_pnl(&acc, &sale_b), Some(micro(500)));
    assert_eq!(updated(&acc), vec![sale_a]);
}

// CSH-012 — an account holding an asset and no cash yet is seeded once
#[test]
fn seeding_cash_looks_for_the_cash_holding_among_the_others() {
    let mut acc = account();
    acc.holdings.push(
        Holding::new(
            "acc-1".to_string(),
            A.to_string(),
            crate::shared::domain::quantity::from_surface(micro(1)),
            micro(1),
            0,
            None,
        )
        .unwrap(),
    );
    let cash = acc.cash_asset_id();
    let cash_holdings = |acc: &Account| acc.holdings.iter().filter(|h| h.asset_id == cash).count();

    acc.seed_cash_holding();
    assert_eq!(cash_holdings(&acc), 1);
    acc.seed_cash_holding();
    assert_eq!(cash_holdings(&acc), 1);
    assert_eq!(acc.pending_changes.len(), 1);
}

// SEL-024 / SEL-026 — a holding sums the profit of its sales, losses included, and
// remembers the day of the last one
#[test]
fn a_holding_sums_its_sales_and_keeps_the_last_sale_date() {
    let mut acc = funded_account();
    buy(&mut acc, A, "2024-01-01", 10, 100);
    sell(&mut acc, A, "2024-01-02", 2, 150);
    sell(&mut acc, A, "2024-01-03", 3, 80);

    let a = holding(&acc, A).unwrap();
    assert_eq!(a.total_realized_pnl, micro(100 - 60));
    assert_eq!(a.last_sold_date, Some(day("2024-01-03")));
}

// A holding read as of the far future is the holding the account keeps: the
// as-of reconstruction and the replay agree on quantity, average cost, realized profit
// and last sale date, and the as-of cash balance is the cash holding.
#[test]
fn the_as_of_read_and_the_replay_agree_on_the_same_ledger() {
    let mut acc = funded_account();
    two_assets(&mut acc);
    sell(&mut acc, B, "2024-02-01", 5, 150);
    acc.record_withdrawal(entered("2024-02-02"), micro(1_000), None)
        .unwrap();
    let interest = Transaction::interest(
        "acc-1".to_string(),
        A.to_string(),
        entered("2024-03-01"),
        from_surface(micro(2)),
        None,
    )
    .unwrap();
    acc.apply_interest(interest).unwrap();
    let cash_interest = Transaction::interest(
        "acc-1".to_string(),
        acc.cash_asset_id(),
        entered("2024-03-02"),
        micro(7),
        None,
    )
    .unwrap();
    acc.apply_interest(cash_interest).unwrap();
    let dividend = Transaction::dividend(
        "acc-1".to_string(),
        A.to_string(),
        PaymentTerms::new(
            entered("2024-03-03"),
            micro(12),
            PaidIn::new("EUR", micro(1)),
            None,
        ),
    )
    .unwrap();
    acc.apply_dividend(dividend).unwrap();
    acc.correct_transaction(
        &acc.transactions
            .iter()
            .find(|t| t.asset_id == A && t.transaction_type == TransactionType::Sell)
            .map(|t| t.id.clone())
            .unwrap(),
        CorrectionTerms {
            date: entered("2024-01-03"),
            quantity: from_surface(micro(6)),
            unit_price: micro(155),
            exchange_rate: micro(1),
            fees: micro(2),
            total_amount: None,
            note: None,
        },
    )
    .unwrap();

    for asset in [A, B] {
        let kept = holding(&acc, asset).unwrap();
        let read = Account::reconstruct_holding_as_of(
            &acc.transactions,
            asset,
            day("9999-12-31"),
            CostBasisMethod::WeightedAverage,
        );
        assert_eq!(
            (
                read.quantity,
                read.average_price,
                read.total_realized_pnl,
                read.last_sold_date,
            ),
            (
                kept.quantity,
                kept.average_price,
                kept.total_realized_pnl,
                kept.last_sold_date,
            ),
            "{asset}"
        );
    }
    let cash = acc.cash_asset_id();
    assert_eq!(
        Account::cash_balance_as_of(&acc.transactions, day("9999-12-31")),
        acc.holding_quantity(&cash)
    );
    assert_eq!(
        Account::holding_snapshot_as_of(
            &acc.transactions,
            &cash,
            day("9999-12-31"),
            CostBasisMethod::WeightedAverage
        )
        .quantity,
        acc.holding_quantity(&cash)
    );
}

// INT-023 — interest on an asset credits that asset, never the cash
#[test]
fn interest_on_an_asset_leaves_the_cash_as_it_was() {
    let mut acc = funded_account();
    buy(&mut acc, A, "2024-01-01", 10, 100);
    let cash = acc.cash_asset_id();
    let before = acc.holding_quantity(&cash);

    let interest = Transaction::interest(
        "acc-1".to_string(),
        A.to_string(),
        entered("2024-06-15"),
        from_surface(micro(5)),
        None,
    )
    .unwrap();
    acc.apply_interest(interest).unwrap();

    assert_eq!(acc.holding_quantity(&cash), before);
    assert_eq!(
        acc.holding_quantity(A),
        crate::shared::domain::quantity::from_surface(micro(15))
    );
}

// An as-of read of a ledger whose sale has nothing behind it holds nothing;
// the average cost of nothing is zero, so the whole proceeds are profit
#[test]
fn an_as_of_read_of_a_sale_with_nothing_behind_it_does_not_divide_by_zero() {
    let sale = held(A, TransactionType::Sell, "2024-01-03", 5, 150);

    let read = Account::reconstruct_holding_as_of(
        &[sale],
        A,
        day("2024-12-31"),
        CostBasisMethod::WeightedAverage,
    );

    assert_eq!(read.quantity, 0);
    assert_eq!(read.total_realized_pnl, micro(750));
}

// PRF — the cash balance as of a day counts that day's transactions
#[test]
fn the_cash_balance_as_of_a_day_counts_that_day() {
    let deposit = |date: &str, amount: i64| {
        Transaction::new_deposit(
            "acc-1".to_string(),
            crate::core::cash::system_cash_asset_id("EUR"),
            entered(date),
            micro(amount),
            None,
        )
        .unwrap()
    };
    let ledger = [deposit("2024-01-01", 100), deposit("2024-01-02", 50)];

    assert_eq!(
        Account::cash_balance_as_of(&ledger, day("2024-01-01")),
        micro(100)
    );
    assert_eq!(
        Account::cash_balance_as_of(&ledger, day("2024-01-02")),
        micro(150)
    );
}

// TRX-060 — a typed total equal to its fees is not below them: the unit price is zero
#[test]
fn a_typed_total_equal_to_its_fees_is_accepted() {
    let derived = Account::derive_purchase_from_total(micro(3), micro(1), micro(1), micro(3))
        .expect("a total that covers its fees");
    assert_eq!(derived, (0, micro(3)));
}
