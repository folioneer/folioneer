use super::*;

fn account() -> Account {
    Account::new(
        "Old Broker".to_string(),
        String::new(),
        "EUR".to_string(),
        false,
    )
    .expect("account")
}

fn held(account: &Account, asset_id: &str, quantity: i64) -> Holding {
    Holding::restore(
        format!("holding-{asset_id}"),
        account.id.clone(),
        asset_id.to_string(),
        quantity,
        0,
        0,
        None,
    )
}

// ACC-060 — an account never used, or whose holdings are all at zero, is empty; one that
// holds an asset or cash is not.
#[test]
fn acc_060_an_account_is_empty_when_no_holding_has_a_quantity() {
    let mut account = account();
    assert!(account.ensure_empty().is_ok(), "never used");
    account.holdings = vec![held(&account, "a", 0)];
    assert!(account.ensure_empty().is_ok(), "everything left it");
    for asset_id in ["a", "system-cash-eur"] {
        account.holdings = vec![held(&account, asset_id, 1)];
        assert!(
            matches!(account.ensure_empty(), Err(AccountError::AccountNotEmpty)),
            "{asset_id}"
        );
    }
}

// ACC-061 / ACC-061A — an archived account refuses a write, and says at which end of a
// transfer it is.
#[test]
fn acc_061_an_archived_account_refuses_a_write() {
    let account = account();
    assert!(account.ensure_not_archived().is_ok());
    let archived = account.with_archived(true);
    let ends = [
        (archived.ensure_not_archived(), None),
        (
            archived.ensure_not_archived_at(TransferEnd::Receiving),
            Some(TransferEnd::Receiving),
        ),
    ];
    for (refused, expected) in ends {
        let Err(AccountError::ArchivedAccount {
            account_id,
            account_name,
            transfer_end,
        }) = refused
        else {
            panic!("{refused:?}");
        };
        assert_eq!(account_id, archived.id);
        assert_eq!(account_name, "Old Broker");
        assert_eq!(transfer_end, expected);
    }
}

// ACC-064 — a name refused for an archived account says so.
#[test]
fn acc_064_a_name_taken_by_an_archived_account_says_so() {
    assert!(matches!(
        account().name_taken(),
        AccountError::NameAlreadyExists
    ));
    assert!(matches!(
        account().with_archived(true).name_taken(),
        AccountError::NameOfArchivedAccount
    ));
}
