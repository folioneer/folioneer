use super::*;
use crate::context::account::domain::{entered, entered_the_day_before};
use crate::shared::domain::amount::LARGEST_AMOUNT;
use crate::shared::domain::iso_date::day;

const ARDENT: &str = "asset-ardent";

fn paid(amount: i64, rate: i64) -> Result<Transaction, AccountError> {
    Transaction::return_of_capital(
        "acc-1".to_string(),
        ARDENT.to_string(),
        "USD".to_string(),
        ReturnOfCapitalTerms::new(
            entered("2026-03-02"),
            amount,
            rate,
            Some("liquidation".to_string()),
        ),
    )
}

// ROC-010 / ROC-020 — its total received sits in its own field, in its currency; it carries
// no quantity, no price and no fees, and credits the total at the rate, rounded down.
#[test]
fn roc_020_it_carries_its_total_received_and_no_quantity() {
    let tx = paid(45_000_001, 920_000).expect("a return of capital");
    assert_eq!(tx.transaction_type, TransactionType::ReturnOfCapital);
    assert_eq!(tx.received_amount, Some(45_000_001));
    assert_eq!(tx.received_currency.as_deref(), Some("USD"));
    assert_eq!(
        (tx.quantity, tx.unit_price, tx.fees, tx.exchange_rate),
        (0, 0, 0, 920_000)
    );
    assert_eq!(tx.total_amount, 41_400_000);
    assert_eq!(tx.realized_pnl, None);
    assert_eq!(tx.note.as_deref(), Some("liquidation"));
    // TRX-024A — its total received is what a surface gives as its quantity.
    assert_eq!(tx.shown_quantity(), "45.000001");
    assert_eq!(tx.quantity_figure(), 45_000_001);
}

// ROC-010 — a total received that is not strictly positive is rejected.
#[test]
fn roc_010_a_total_received_of_zero_or_less_is_rejected() {
    for amount in [0, -1] {
        assert!(matches!(
            paid(amount, RATE_OF_ONE),
            Err(AccountError::AmountNotPositive)
        ));
    }
}

// ROC-010 — a total received past TRX-020's limit on money is rejected.
#[test]
fn roc_010_a_total_received_past_the_limit_on_money_is_rejected() {
    assert!(matches!(
        paid(LARGEST_AMOUNT + 1, RATE_OF_ONE),
        Err(AccountError::AmountOutOfRange)
    ));
    assert!(paid(LARGEST_AMOUNT, RATE_OF_ONE).is_ok());
}

// ROC-010 — a rate that is not strictly positive is rejected.
#[test]
fn roc_010_a_rate_of_zero_or_less_is_rejected() {
    for rate in [0, -920_000] {
        assert!(matches!(
            paid(45_000_000, rate),
            Err(AccountError::ExchangeRateNotPositive)
        ));
    }
}

// ROC-010 — a total that converts to nothing is rejected.
#[test]
fn roc_010_a_total_that_converts_to_nothing_is_rejected() {
    assert!(matches!(
        paid(1, 920_000),
        Err(AccountError::TotalAmountNotPositive)
    ));
}

// ROC-010 — a date outside the TRX bounds is rejected.
#[test]
fn roc_010_a_date_outside_the_bounds_is_rejected() {
    let on = |date| {
        Transaction::return_of_capital(
            "acc-1".to_string(),
            ARDENT.to_string(),
            "EUR".to_string(),
            ReturnOfCapitalTerms::new(date, 45_000_000, RATE_OF_ONE, None),
        )
    };
    let tomorrow = entered_the_day_before("2026-03-02");
    assert!(matches!(on(tomorrow), Err(AccountError::DateInFuture)));
    assert!(matches!(
        on(entered("1899-12-31")),
        Err(AccountError::DateTooOld)
    ));
}

// ROC-030 — a corrected one keeps the identity of the one it corrects, and its asset.
#[test]
fn roc_030_a_corrected_one_keeps_its_identity() {
    let recorded = paid(45_000_000, 920_000).expect("a return of capital");

    let corrected = Transaction::return_of_capital_correcting(
        &recorded,
        "EUR".to_string(),
        ReturnOfCapitalTerms::new(entered("2026-03-05"), 30_000_000, RATE_OF_ONE, None),
    );

    let corrected = corrected.expect("a corrected return of capital");
    assert_eq!(corrected.id, recorded.id);
    assert_eq!(corrected.created_at, recorded.created_at);
    assert_eq!(corrected.asset_id, recorded.asset_id);
    assert_eq!(corrected.date, day("2026-03-05"));
    assert_eq!(corrected.received_amount, Some(30_000_000));
    assert_eq!(corrected.received_currency.as_deref(), Some("EUR"));
}

// ROC-050 — the view carries the total received and its currency.
#[test]
fn roc_050_the_view_carries_the_total_received_and_its_currency() {
    let tx = paid(45_000_000, 920_000).expect("a return of capital");
    let view = crate::context::account::TransactionView::from(&tx);
    assert_eq!(view.received_amount, Some(45_000_000));
    assert_eq!(view.received_currency.as_deref(), Some("USD"));
    assert_eq!(view.quantity, "45");
}

// AGT-081 (ROC-010, DIV-029) — the currency of an amount received: the one a return of capital
// was recorded in, what a dividend's rate says, and none for another type.
#[test]
fn agt_081_an_amount_received_has_a_currency() {
    let dividend = |rate| {
        let (account, asset) = ("acc-1".to_string(), "asset-1".to_string());
        Transaction::new_dividend(
            account,
            asset,
            entered("2026-03-02"),
            45_000_000,
            rate,
            None,
        )
        .expect("a dividend")
    };
    let abroad = dividend(920_000).amount_received_in("EUR", "USD");
    assert_eq!(abroad.as_deref(), Some("USD"));
    let converted = dividend(1_000_000).amount_received_in("EUR", "USD");
    assert_eq!(converted.as_deref(), Some("EUR"));

    let mut paid_back = dividend(920_000);
    paid_back.transaction_type = TransactionType::ReturnOfCapital;
    paid_back.received_currency = Some("USD".to_string());
    let after_an_edit = paid_back.amount_received_in("EUR", "CAD");
    assert_eq!(after_an_edit.as_deref(), Some("USD"));

    paid_back.transaction_type = TransactionType::Purchase;
    assert_eq!(paid_back.amount_received_in("EUR", "USD"), None);
}
