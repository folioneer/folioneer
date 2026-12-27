use super::*;
use crate::context::account::entered;
use crate::shared::domain::iso_date::day;
use crate::shared::domain::quantity::from_surface;

const ARDENT: &str = "ardent";

fn units(quantity: i64) -> i64 {
    from_surface(quantity * 1_000_000)
}

/// An account that bought 100 units of Ardent at 10 on 2026-03-02.
fn holder() -> Account {
    let mut account = Account::new("Bank".to_string(), String::new(), "EUR".to_string(), false)
        .expect("an account");
    account
        .record_deposit(entered("2025-01-02"), 5_000_000_000, None)
        .expect("a deposit");
    account
        .buy_holding(TradeOp {
            asset_id: ARDENT.to_string(),
            date: entered("2026-03-02"),
            quantity: units(100),
            unit_price: 10_000_000,
            exchange_rate: 1_000_000,
            fees: 0,
            total_amount: None,
            note: None,
        })
        .expect("a purchase");
    account
}

fn received(account: &mut Account, date: &str, quantity: i64) -> Result<Transaction> {
    let shares = Transaction::free_shares(
        account.id.clone(),
        ARDENT.to_string(),
        entered(date),
        units(quantity),
        None,
    )?;
    account.apply_free_shares(shares)
}

fn corrected(account: &mut Account, id: &str, date: &str, quantity: i64) -> Result<Transaction> {
    account
        .correct_transaction(
            id,
            CorrectionTerms {
                date: entered(date),
                quantity: units(quantity),
                unit_price: 0,
                exchange_rate: 1_000_000,
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .cloned()
}

fn sell_all(account: &mut Account, date: &str, quantity: i64) {
    account
        .sell_holding(TradeOp {
            asset_id: ARDENT.to_string(),
            date: entered(date),
            quantity: units(quantity),
            unit_price: 12_000_000,
            exchange_rate: 1_000_000,
            fees: 0,
            total_amount: None,
            note: None,
        })
        .expect("a sale");
}

fn held(account: &Account) -> i64 {
    account
        .holdings
        .iter()
        .find(|holding| holding.asset_id == ARDENT)
        .map_or(0, |holding| holding.quantity)
}

fn refusal<T: std::fmt::Debug>(result: Result<T>) -> AccountError {
    result
        .expect_err("refused")
        .downcast::<AccountError>()
        .expect("an account error")
}

// FSD-S1 — free shares corrected to a date before the first purchase are refused, and nothing
// changes (FSD-040).
#[test]
fn fsd_s1_free_shares_are_not_moved_before_the_first_purchase() {
    let mut account = holder();
    let shares = received(&mut account, "2026-06-01", 5).expect("free shares");

    let refused = refusal(corrected(&mut account, &shares.id, "2026-01-05", 5));

    assert!(matches!(refused, AccountError::FreeSharesNotHeld));
    let kept = account
        .transactions
        .iter()
        .find(|t| t.id == shares.id)
        .expect("the free shares");
    assert_eq!(kept.date, day("2026-06-01"));
    assert_eq!(held(&account), units(105));
}

// FSD-S2 — once everything is sold, free shares are still corrected: whether the asset is held
// today is not asked (FSD-040).
#[test]
fn fsd_s2_free_shares_are_corrected_after_everything_was_sold() {
    let mut account = holder();
    let shares = received(&mut account, "2026-06-01", 5).expect("free shares");
    sell_all(&mut account, "2026-09-01", 105);

    corrected(&mut account, &shares.id, "2026-06-01", 6).expect("the correction");

    assert_eq!(held(&account), units(1));
}

// FSD-S3 — free shares dated before the asset was held are refused at once (FSD-011).
#[test]
fn fsd_s3_free_shares_dated_before_the_first_purchase_are_not_recorded() {
    let mut account = holder();

    let refused = refusal(received(&mut account, "2026-01-05", 5));

    assert!(matches!(refused, AccountError::FreeSharesNotHeld));
    assert_eq!(held(&account), units(100));
}

// FSD-011 — on the day of the purchase, the asset is held just before; between a full sale and
// the next purchase, it is not.
#[test]
fn fsd_011_what_was_held_just_before_the_free_shares_decides() {
    let mut account = holder();
    received(&mut account, "2026-03-02", 5).expect("on the day of the purchase");
    sell_all(&mut account, "2026-04-01", 105);

    let refused = refusal(received(&mut account, "2026-05-01", 5));

    assert!(matches!(refused, AccountError::FreeSharesNotHeld));
}

// FSD-040 — a change to another transaction does not ask whether the free shares were held.
#[test]
fn fsd_040_another_transactions_change_does_not_ask_it() {
    let mut account = holder();
    received(&mut account, "2026-06-01", 5).expect("free shares");
    let purchase = account
        .transactions
        .iter()
        .find(|t| t.transaction_type == TransactionType::Purchase)
        .expect("the purchase")
        .id
        .clone();

    account
        .correct_transaction(
            &purchase,
            CorrectionTerms {
                date: entered("2026-07-01"),
                quantity: units(100),
                unit_price: 10_000_000,
                exchange_rate: 1_000_000,
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .expect("the purchase moves after them");

    assert_eq!(held(&account), units(105));
}

// SPL-S1 — once everything is sold, a split is still corrected (SPL-030).
#[test]
fn spl_s1_a_split_is_corrected_after_everything_was_sold() {
    let mut account = holder();
    let split = Transaction::split(
        account.id.clone(),
        ARDENT.to_string(),
        entered("2026-06-01"),
        2_000_000,
        None,
    )
    .expect("a split");
    let split = account.apply_split(split).expect("the split");
    sell_all(&mut account, "2026-09-01", 200);

    let moved = account
        .correct_transaction(
            &split.id,
            CorrectionTerms {
                date: entered("2026-05-01"),
                quantity: 2_000_000,
                unit_price: 0,
                exchange_rate: 1_000_000,
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .expect("the correction")
        .date;

    assert_eq!(moved, day("2026-05-01"));
    assert_eq!(held(&account), 0);
}

// SPL-030 — a split is not moved to a date where nothing was held just before it (SPL-012).
#[test]
fn spl_030_a_split_is_not_moved_before_the_first_purchase() {
    let mut account = holder();
    let split = Transaction::split(
        account.id.clone(),
        ARDENT.to_string(),
        entered("2026-06-01"),
        2_000_000,
        None,
    )
    .expect("a split");
    let split = account.apply_split(split).expect("the split");

    let refused = refusal(
        account
            .correct_transaction(
                &split.id,
                CorrectionTerms {
                    date: entered("2026-01-05"),
                    quantity: 2_000_000,
                    unit_price: 0,
                    exchange_rate: 1_000_000,
                    fees: 0,
                    total_amount: None,
                    note: None,
                },
            )
            .cloned(),
    );

    assert!(matches!(refused, AccountError::ClosedPosition));
}

// INT-040 — only free shares are asked it: an interest moved before the first purchase is
// accepted.
#[test]
fn int_040_an_interest_is_moved_before_the_first_purchase() {
    let mut account = holder();
    let credited = Transaction::interest(
        account.id.clone(),
        ARDENT.to_string(),
        entered("2026-04-01"),
        units(5),
        None,
    )
    .expect("an interest");
    let id = credited.id.clone();
    account.apply_interest(credited).expect("credited");
    let moved = corrected(&mut account, &id, "2026-02-02", 5).expect("moved");
    assert_eq!(moved.date, day("2026-02-02"));
    assert_eq!(held(&account), units(105));
}
