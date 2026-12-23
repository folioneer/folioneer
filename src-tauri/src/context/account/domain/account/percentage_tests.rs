use super::*;

// FEE-021 / INT-021 — above 0, at most 100 %.
#[test]
fn fee_021_a_percentage_is_above_zero_and_at_most_a_hundred() {
    assert!(matches!(
        Percentage::new(0),
        Err(AccountError::PercentageNotPositive)
    ));
    assert!(matches!(
        Percentage::new(100_000_001),
        Err(AccountError::PercentageAboveHundred)
    ));
    let whole = Percentage::new(100_000_000).expect("a hundred");
    assert_eq!(whole.share_of(7, 1), 7);
}

// FEE-041 — a period's share of the annual rate is floored once: 1 % of 1 199 over twelve
// months is 0.99, not the twelfth of a floored 11.
#[test]
fn fee_041_a_share_over_several_periods_is_floored_once() {
    let rate = Percentage::new(1_000_000).expect("one percent");
    assert_eq!(rate.share_of(1_199, 12), 0);
    assert_eq!(rate.share_of(1_200, 12), 1);
    assert_eq!(rate.share_of(1_199, 1), 11);
}

// INT-021 — a percentage or a quantity, one of the two.
#[test]
fn int_021_an_interest_is_entered_one_way() {
    let percent = InterestAmount::entered(Some(1_000_000), None).expect("a percentage");
    assert!(matches!(percent, InterestAmount::Percent(_)));
    let quantity = InterestAmount::entered(None, Some(5)).expect("a quantity");
    assert_eq!(quantity, InterestAmount::Quantity(5));
    for (percent, quantity) in [(None, None), (Some(1), Some(1))] {
        let refused = InterestAmount::entered(percent, quantity);
        assert!(matches!(refused, Err(AccountError::InterestAmountInvalid)));
    }
    let refused = InterestAmount::entered(None, Some(0));
    assert!(matches!(refused, Err(AccountError::QuantityNotPositive)));
}
