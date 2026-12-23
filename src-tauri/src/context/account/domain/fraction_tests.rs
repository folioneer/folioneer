use super::*;

fn half() -> FractionPart {
    FractionPart {
        quantity: 50_000_000,
        cash: 1_000_000,
        date: None,
    }
}

// FRA-024A — the whole entitlement is what was delivered, none at all included, and the
// fraction.
#[test]
fn fra_024a_the_entitlement_is_what_was_delivered_and_the_fraction() {
    let with_shares = half().entitlement(200_000_000);
    let fraction_alone = half().entitlement(0);
    assert!(matches!(with_shares, Ok(250_000_000)));
    assert!(matches!(fraction_alone, Ok(50_000_000)));
}

// FRA-024A — a negative quantity delivered is refused, and so is a sum too large to hold.
#[test]
fn fra_024a_an_entitlement_that_cannot_be_is_refused() {
    let negative = half().entitlement(-1);
    let too_large = half().entitlement(i64::MAX);
    assert!(matches!(negative, Err(AccountError::QuantityNotPositive)));
    assert!(matches!(too_large, Err(AccountError::QuantityOutOfRange)));
}
