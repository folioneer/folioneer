use super::Account;
use crate::context::account::AccountError;

/// An account given `country` as its own.
fn of_country(country: &str) -> Result<Account, AccountError> {
    Account::new("PEA".into(), String::new(), "EUR".into(), false)?.classified(
        Some(country.into()),
        None,
        None,
    )
}

// ACC-041 — a country with a space around it is refused as given, never corrected.
#[test]
fn acc_041_a_country_with_a_space_around_it_is_refused() {
    for given in [" DE", "DE ", "DE\n"] {
        let refused = of_country(given);
        assert!(
            matches!(&refused, Err(AccountError::InvalidCountry { country }) if country == given),
            "{given:?}"
        );
    }
}

// ACC-041 — two upper-case letters are kept as given; a blank country is none.
#[test]
fn acc_041_a_country_is_kept_as_given_and_a_blank_one_is_none() {
    let german = of_country("DE").expect("taken");
    assert_eq!(german.country.as_deref(), Some("DE"));
    for blank in ["", "  "] {
        let without = of_country(blank).expect("taken");
        assert_eq!(without.country, None);
    }
}
