use super::*;
use crate::context::account::domain::{entered, Account};

const M: i64 = 1_000_000;

fn account() -> Account {
    Account::new("Bank".to_string(), String::new(), "EUR".to_string(), false).expect("an account")
}

fn given(currency: Option<&str>, rate: Option<i64>) -> AmountPaid {
    AmountPaid::new(80 * M, currency.map(str::to_string), rate)
}

/// 80.00 in `currency`, at `rate`, paid to an account in euros.
fn dividend(currency: &str, rate: i64) -> Transaction {
    let terms = PaymentTerms::new(
        entered("2026-03-02"),
        80 * M,
        PaidIn::new(currency, rate),
        None,
    );
    Transaction::dividend("bank".to_string(), "cascade".to_string(), terms).expect("a dividend")
}

// DIV-030 — the currency is kept with the amount, and a rate of 1 does not change it.
#[test]
fn div_030_the_currency_is_kept_whatever_the_rate() {
    let in_dollars = dividend("USD", M);
    assert_eq!(in_dollars.dividend_amount, Some(80 * M));
    assert_eq!(in_dollars.dividend_currency.as_deref(), Some("USD"));
    assert_eq!(in_dollars.total_amount, 80 * M);
    assert_eq!(in_dollars.payment_currency(), Some("USD"));
    assert_eq!(dividend("EUR", M).payment_currency(), Some("EUR"));
}

// DIV-029 — between two currencies: in the asset's with its rate, one of 1 like another; in
// the account's with none.
#[test]
fn div_029_an_amount_is_in_one_of_the_two_currencies() {
    let account = account();
    let paid_in = |currency, rate| account.paid_in("USD", &given(Some(currency), rate));
    for (currency, rate, stored_rate) in [
        ("USD", Some(920_000), 920_000),
        ("USD", Some(M), M),
        ("EUR", None, M),
    ] {
        let checked = paid_in(currency, rate).expect("one of the two");
        assert_eq!(checked, PaidIn::new(currency, stored_rate));
    }
}

// DIV-029 / TRX-014 — what is refused, in this order: no currency said, neither of the two, the
// account's with a rate, 1 included; and the asset's without one.
#[test]
fn div_029_what_an_amount_is_refused_for() {
    let account = account();
    let refused = |currency, rate| {
        account
            .paid_in("USD", &given(currency, rate))
            .expect_err("refused")
    };
    for rate in [None, Some(M), Some(920_000)] {
        assert!(matches!(
            refused(None, rate),
            AccountError::PaymentCurrencyMissing { .. }
        ));
        assert!(matches!(
            refused(Some("GBP"), rate),
            AccountError::PaymentCurrencyNeither { .. }
        ));
    }
    for rate in [M, 920_000] {
        assert!(matches!(
            refused(Some("EUR"), Some(rate)),
            AccountError::PaymentTakesNoRate
        ));
    }
    assert!(matches!(
        refused(Some("USD"), None),
        AccountError::ExchangeRateMissing { .. }
    ));
}

// DIV-029 / DIV-022A — within one currency none needs to be said, another is refused, and the
// only rate is one.
#[test]
fn div_029_within_one_currency_none_needs_to_be_said() {
    let account = account();
    for currency in [None, Some("EUR")] {
        for rate in [None, Some(M)] {
            let checked = account.paid_in("EUR", &given(currency, rate));
            let checked = checked.expect("euros");
            assert_eq!(checked, PaidIn::new("EUR", M));
        }
    }
    let abroad = account.paid_in("EUR", &given(Some("USD"), None));
    assert!(matches!(
        abroad,
        Err(AccountError::PaymentCurrencyNeither { .. })
    ));
    let rated = account.paid_in("EUR", &given(None, Some(920_000)));
    assert!(matches!(rated, Err(AccountError::ExchangeRateNotOne)));
}

// DIV-040 — a correction that says no currency keeps the recorded one, and its rate with it
// when none is given; a currency that changes brings no recorded rate.
#[test]
fn div_040_what_a_correction_leaves_out_is_kept() {
    let in_dollars = dividend("USD", 920_000);
    let in_euros = dividend("EUR", M);
    let of_an_old_rate = dividend("EUR", 920_000);
    let kept =
        |of: &Transaction, currency, rate| of.payment_completed(given(currency, rate), "EUR");
    for (stored, currency, rate, asked) in [
        (&in_dollars, None, None, (Some("USD"), Some(920_000))),
        (&in_dollars, Some("USD"), None, (Some("USD"), Some(920_000))),
        (&in_dollars, None, Some(M), (Some("USD"), Some(M))),
        (&in_dollars, Some("EUR"), None, (Some("EUR"), None)),
        (&in_euros, None, None, (Some("EUR"), None)),
        (&in_euros, Some("USD"), None, (Some("USD"), None)),
        // DIV-022A — within one currency, never replaced by one: it is refused.
        (&of_an_old_rate, None, None, (Some("EUR"), Some(920_000))),
    ] {
        let completed = kept(stored, currency, rate);
        assert_eq!(completed, given(asked.0, asked.1));
    }
}
