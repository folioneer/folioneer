use super::*;

fn account(id: &str, name: &str) -> Account {
    Account::restore(
        id.to_string(),
        name.to_string(),
        String::new(),
        "EUR".to_string(),
        false,
    )
}

// AGT-044A — accounts match by name, case ignored for every letter; two accounts sharing a
// name are ambiguous rather than a silent pick.
#[test]
fn agt_044a_accounts_match_by_name_and_refuse_a_shared_one() {
    let accounts = vec![
        account("a1", "Épargne"),
        account("a2", "PEA"),
        account("a3", "PEA"),
    ];

    assert_eq!(
        match_account(&accounts, "épargne").map(|found| found.id.as_str()),
        Ok("a1")
    );
    assert_eq!(
        match_account(&accounts, "pea").map(|found| found.id.clone()),
        Err(NameLookupError::AccountAmbiguous {
            typed: "pea".to_string()
        })
    );
    assert_eq!(
        match_account(&accounts, "CTO").map(|found| found.id.clone()),
        Err(NameLookupError::AccountNotFound {
            typed: "CTO".to_string()
        })
    );
}
