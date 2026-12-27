use super::super::tests::{
    enable_management_fees, make_pool, memory_unit, setup_service, SimulatedSaveError,
};
use crate::context::account::AccountEntry;
use crate::context::account::{
    Account, AccountError, AccountService, CostBasisMethod, MockAccountRepository,
    MockHoldingRepository, MockTransactionRepository, PortfolioCountrySource,
    SqliteAccountRepository, SqliteHoldingRepository, SqliteTransactionRepository,
};
use std::sync::Arc;

/// The portfolio's country as a test sets it: a country, or a read that fails.
struct CountryRead(Option<&'static str>);

#[async_trait::async_trait]
impl PortfolioCountrySource for CountryRead {
    async fn portfolio_country(&self) -> anyhow::Result<String> {
        self.0
            .map(str::to_string)
            .ok_or_else(|| anyhow::anyhow!("unreadable"))
    }
}

// CBM-014, ACC-041A — the implied method follows the portfolio's country, and a country
// that cannot be read is France's: the read never fails; the creation does.
#[tokio::test]
async fn cbm_014_the_implied_method_reads_france_when_the_country_cannot_be_read() {
    let german = setup_service()
        .await
        .with_portfolio_country(Arc::new(CountryRead(Some("DE"))));
    let implied = german.implied_cost_basis(None, None).await;
    assert_eq!(implied.method, CostBasisMethod::Fifo);
    assert_eq!(implied.country, "DE");

    let unreadable = setup_service()
        .await
        .with_portfolio_country(Arc::new(CountryRead(None)));
    let implied = unreadable.implied_cost_basis(None, None).await;
    assert_eq!(implied.method, CostBasisMethod::WeightedAverage);
    assert_eq!(implied.country, "FR");
    let refused = unreadable
        .create(
            "PEA".to_string(),
            "Bank".to_string(),
            "EUR".to_string(),
            false,
        )
        .await;
    assert!(matches!(refused, Err(AccountError::DatabaseError)));
}

// ACC-044 — an account is created and edited with its country and wrapper, read back as
// stored; an edit that does not name them (fees) keeps them.
#[tokio::test]
async fn acc_044_an_account_keeps_its_country_and_wrapper() {
    let svc = setup_service().await;
    let created = svc
        .create_classified(AccountEntry {
            name: "PEA".to_string(),
            bank_name: String::new(),
            currency: "EUR".to_string(),
            management_fees_enabled: false,
            country: None,
            wrapper: Some("fr_pea".to_string()),
        })
        .await
        .unwrap();
    let read = svc.get_by_id(&created.id).await.unwrap().unwrap();
    assert_eq!(
        (read.country.as_deref(), read.wrapper.as_deref()),
        (None, Some("fr_pea"))
    );

    let enabled = enable_management_fees(&svc, &read).await;
    assert_eq!(enabled.wrapper.as_deref(), Some("fr_pea"));

    let moved = svc
        .update_classified(
            created.id.clone(),
            AccountEntry {
                name: "Depot".to_string(),
                bank_name: String::new(),
                currency: "EUR".to_string(),
                management_fees_enabled: true,
                country: Some("DE".to_string()),
                wrapper: Some("de_depot".to_string()),
            },
        )
        .await
        .unwrap();
    let read = svc.get_by_id(&moved.id).await.unwrap().unwrap();
    assert_eq!(
        (read.country.as_deref(), read.wrapper.as_deref()),
        (Some("DE"), Some("de_depot"))
    );
}

// ACC-041/043 — a malformed country and a wrapper the lists do not know are refused with
// their own codes, and nothing is created; a known wrapper fits an account of any country.
#[tokio::test]
async fn acc_043_any_account_takes_a_known_wrapper_and_an_unknown_one_is_refused() {
    let svc = setup_service().await;
    let create = |name: &str, country: Option<&str>, wrapper: Option<&str>| {
        svc.create_classified(AccountEntry {
            name: name.to_string(),
            bank_name: String::new(),
            currency: "EUR".to_string(),
            management_fees_enabled: false,
            country: country.map(str::to_string),
            wrapper: wrapper.map(str::to_string),
        })
    };
    assert!(matches!(
        create("A", Some("fra"), None).await,
        Err(AccountError::InvalidCountry { .. })
    ));
    assert!(matches!(
        create("A", None, Some("isa")).await,
        Err(AccountError::WrapperNotAvailable { .. })
    ));
    let created = svc.get_all().await.unwrap();
    assert!(created.is_empty());
    let french_in_spain = create("A", Some("ES"), Some("fr_pea")).await.unwrap();
    assert_eq!(french_in_spain.wrapper.as_deref(), Some("fr_pea"));
    let german_in_portfolio = create("B", None, Some("de_depot")).await.unwrap();
    assert_eq!(german_in_portfolio.wrapper.as_deref(), Some("de_depot"));
}

// ACC-043/044 — an edit keeps a stored wrapper the lists do not know (ACC-040), and a
// change of country never empties the wrapper.
#[tokio::test]
async fn acc_043_an_edit_keeps_a_wrapper_the_lists_do_not_know() {
    let svc = setup_service().await;
    let created = svc
        .create_classified(AccountEntry {
            name: "Plan".to_string(),
            bank_name: String::new(),
            currency: "EUR".to_string(),
            management_fees_enabled: false,
            country: Some("ES".to_string()),
            wrapper: None,
        })
        .await
        .unwrap();
    svc.account_repo
        .update(
            created
                .clone()
                .with_stored_classification(Some("ES".to_string()), Some("es_plan".to_string())),
        )
        .await
        .unwrap();

    let renamed = svc
        .update_classified(
            created.id.clone(),
            AccountEntry {
                name: "Plan pensiones".to_string(),
                bank_name: String::new(),
                currency: "EUR".to_string(),
                management_fees_enabled: false,
                country: Some("DE".to_string()),
                wrapper: Some("es_plan".to_string()),
            },
        )
        .await
        .unwrap();
    assert_eq!(
        (renamed.country.as_deref(), renamed.wrapper.as_deref()),
        (Some("DE"), Some("es_plan"))
    );

    assert!(matches!(
        svc.update_classified(
            created.id.clone(),
            AccountEntry {
                name: "Plan pensiones".to_string(),
                bank_name: String::new(),
                currency: "EUR".to_string(),
                management_fees_enabled: false,
                country: None,
                wrapper: Some("it_pir".to_string())
            }
        )
        .await,
        Err(AccountError::WrapperNotAvailable { .. })
    ));
}

// ACC-002A (owner, 2026-11-22, #921) — an account's currency is fixed once created: an
// update giving another currency is refused, and the account keeps its own.
#[tokio::test]
async fn acc_002a_an_update_refuses_another_currency() {
    let svc = setup_service().await;
    let created = svc
        .create_classified(AccountEntry {
            name: "Courant".to_string(),
            bank_name: String::new(),
            currency: "EUR".to_string(),
            management_fees_enabled: false,
            country: None,
            wrapper: None,
        })
        .await
        .unwrap();

    let changed = svc
        .update_classified(
            created.id.clone(),
            AccountEntry {
                name: "Courant".to_string(),
                bank_name: String::new(),
                currency: "USD".to_string(),
                management_fees_enabled: false,
                country: None,
                wrapper: None,
            },
        )
        .await;

    assert!(matches!(changed, Err(AccountError::CurrencyNotChangeable)));
    let stored = svc.get_by_id(&created.id).await.unwrap().unwrap();
    assert_eq!(stored.currency, "EUR");
}

// R3 — duplicate name (case-insensitive) is rejected at creation
#[tokio::test]
async fn test_create_rejects_duplicate_name_case_insensitive() {
    let svc = setup_service().await;
    svc.create("Alpha".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    let err = svc
        .create("alpha".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap_err();
    assert!(
        matches!(err, AccountError::NameAlreadyExists),
        "got: {err:?}"
    );
}

// #810 / ACC-003 — the case is ignored for every letter, an accented one included.
#[tokio::test]
async fn acc_003_names_differing_only_in_accented_capitals_are_one_name() {
    let svc = setup_service().await;
    svc.create(
        "Épargne".to_string(),
        String::new(),
        "EUR".to_string(),
        false,
    )
    .await
    .unwrap();
    let err = svc
        .create(
            "épargne".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap_err();
    assert!(
        matches!(err, AccountError::NameAlreadyExists),
        "got: {err:?}"
    );
    let other = svc
        .create("Other".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    let err = svc
        .update(
            other.id,
            "éPARGNE".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap_err();
    assert!(
        matches!(err, AccountError::NameAlreadyExists),
        "got: {err:?}"
    );
}

// R3 — updating an account to a name used by another account is rejected
#[tokio::test]
async fn test_update_rejects_name_collision_with_other_account() {
    let svc = setup_service().await;
    svc.create("Alpha".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    let beta = svc
        .create("Beta".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    let err = svc
        .update(
            beta.id,
            "ALPHA".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap_err();
    assert!(
        matches!(err, AccountError::NameAlreadyExists),
        "got: {err:?}"
    );
}

// R3 — updating an account with its own name (same case) must succeed
#[tokio::test]
async fn test_update_allows_same_name_on_same_account() {
    let svc = setup_service().await;
    let account = svc
        .create("Alpha".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    let result = svc
        .update(
            account.id,
            "Alpha".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await;
    assert!(result.is_ok());
}

// create surfaces find_by_name repo failure as Application(DatabaseError).
#[tokio::test]
async fn test_create_returns_database_error_when_find_by_name_fails() {
    let mut mock_ar = MockAccountRepository::new();
    mock_ar
        .expect_find_by_name()
        .once()
        .returning(|_, _| Err(SimulatedSaveError.into()));
    let svc = AccountService::new(
        Box::new(mock_ar),
        Box::new(MockHoldingRepository::new()),
        Box::new(MockTransactionRepository::new()),
    );
    let err = svc
        .create("Test".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap_err();
    assert!(matches!(err, AccountError::DatabaseError), "got: {err:?}");
}

// create surfaces repo.create failure (after passing the uniqueness
// pre-check) as Application(DatabaseError).
#[tokio::test]
async fn test_create_returns_database_error_when_repo_create_fails() {
    let mut mock_ar = MockAccountRepository::new();
    mock_ar
        .expect_find_by_name()
        .once()
        .returning(|_, _| Ok(None));
    mock_ar
        .expect_create()
        .once()
        .returning(|_| Err(SimulatedSaveError.into()));
    let svc = AccountService::new(
        Box::new(mock_ar),
        Box::new(MockHoldingRepository::new()),
        Box::new(MockTransactionRepository::new()),
    );
    let err = svc
        .create("Test".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap_err();
    assert!(matches!(err, AccountError::DatabaseError), "got: {err:?}");
}

// delete surfaces repo failure as AccountError::DatabaseError.
#[tokio::test]
async fn test_delete_returns_database_error_when_repo_fails() {
    let mut mock_ar = MockAccountRepository::new();
    mock_ar
        .expect_delete_in()
        .once()
        .returning(|_, _| Err(SimulatedSaveError.into()));
    let mut mock_tr = MockTransactionRepository::new();
    mock_tr
        .expect_delete_all_of_account_in()
        .returning(|_, _| Ok(()));
    let svc = AccountService::new(
        Box::new(mock_ar),
        Box::new(MockHoldingRepository::new()),
        Box::new(mock_tr),
    );
    let err = svc
        .delete_in(&mut memory_unit().await, "any-id")
        .await
        .unwrap_err();
    assert!(matches!(err, AccountError::DatabaseError), "got: {err:?}");
}

// ACC-006A — deleting an account removes its children by name (transactions here; holding
// notes follow the same shape), not by the database's cascade alone.
#[tokio::test]
async fn delete_removes_the_account_s_transactions() {
    let mut mock_ar = MockAccountRepository::new();
    mock_ar.expect_delete_in().returning(|_, _| Ok(()));

    let mut mock_tr = MockTransactionRepository::new();
    mock_tr
        .expect_delete_all_of_account_in()
        .withf(|_, account_id: &str| account_id == "acc-1")
        .once()
        .returning(|_, _| Ok(()));

    let svc = AccountService::new(
        Box::new(mock_ar),
        Box::new(MockHoldingRepository::new()),
        Box::new(mock_tr),
    );

    svc.delete_in(&mut memory_unit().await, "acc-1")
        .await
        .unwrap();
}

// ACC-003 — an account whose stored name already clashes stays editable: two names an accented
// capital alone told apart could be stored before the comparison folded it.
#[tokio::test]
async fn update_accepts_editing_other_fields_when_the_unchanged_name_already_clashes() {
    let mut mock_repo = MockAccountRepository::new();
    mock_repo.expect_get_by_id().returning(|_| {
        Ok(Some(Account::restore(
            "account-1".into(),
            "Livret A".into(),
            String::new(),
            "EUR".into(),
            false,
        )))
    });
    // Another account ("account-clash") already holds this exact
    // name. The name being submitted is unchanged from the edited account's own name.
    mock_repo.expect_find_by_name().returning(|_, _| {
        Ok(Some(Account::restore(
            "account-clash".into(),
            "Livret A".into(),
            String::new(),
            "EUR".into(),
            false,
        )))
    });
    mock_repo.expect_update().returning(Ok);
    let svc = AccountService::new(
        Box::new(mock_repo),
        Box::new(MockHoldingRepository::new()),
        Box::new(MockTransactionRepository::new()),
    );

    let result = svc
        .update(
            "account-1".into(),
            "Livret A".into(), // unchanged name — still clashes with account-clash
            "Fortuneo".into(), // only the bank name changes
            "EUR".into(),
            false,
        )
        .await;
    assert!(
        result.is_ok(),
        "editing other fields of a clashing-named account must be accepted, got {result:?}"
    );
}

// ACC-003 — changing the name TO one another account already holds is still rejected:
// the guard binds the name being set.
#[tokio::test]
async fn update_still_rejects_changing_the_name_to_one_another_account_holds() {
    let pool = make_pool().await;
    let svc = AccountService::new(
        Box::new(SqliteAccountRepository::new(pool.clone())),
        Box::new(SqliteHoldingRepository::new(pool.clone())),
        Box::new(SqliteTransactionRepository::new(pool.clone())),
    );
    svc.create("Existing".into(), String::new(), "EUR".into(), false)
        .await
        .unwrap();
    let renaming = svc
        .create("Renaming".into(), String::new(), "EUR".into(), false)
        .await
        .unwrap();

    let result = svc
        .update(
            renaming.id,
            "Existing".into(),
            String::new(),
            "EUR".into(),
            false,
        )
        .await;
    assert!(matches!(result, Err(AccountError::NameAlreadyExists)));
}
