use super::super::tests::SimulatedSaveError;
use super::*;
use crate::context::account::domain::{
    MockAccountRepository, MockHoldingRepository, MockProfileSource, MockTransactionRepository,
};

fn service() -> AccountService {
    AccountService::new(
        Box::new(MockAccountRepository::new()),
        Box::new(MockHoldingRepository::new()),
        Box::new(MockTransactionRepository::new()),
    )
}

// PFL-012, PFL-021 — profiles that cannot be read are an infrastructure failure, never the
// default profile.
#[tokio::test]
async fn profiles_that_cannot_be_read_are_a_database_error() {
    let mut source = MockProfileSource::new();
    source
        .expect_profile_in_use()
        .returning(|| Err(anyhow::anyhow!("down")));
    source
        .expect_profile_exists()
        .returning(|_| Err(anyhow::anyhow!("down")));
    let service = service().with_profiles(Arc::new(source));

    let in_use = service.profile_in_use().await;
    let given = service.profile_for_new_account(Some("p-1".into())).await;
    assert!(matches!(in_use, Err(AccountError::DatabaseError)));
    assert!(matches!(given, Err(AccountError::DatabaseError)));
}

// PFL-021 — with nowhere to read the profiles, the default one is the only one.
#[tokio::test]
async fn without_profiles_only_the_default_one_exists() {
    let service = service();
    let none = service.profile_for_new_account(None).await;
    let other = service.profile_for_new_account(Some("p-1".into())).await;
    assert!(matches!(none, Ok(id) if id == DEFAULT_PROFILE_ID));
    assert!(matches!(
        other,
        Err(AccountError::ProfileNotFound { profile_id }) if profile_id == "p-1"
    ));
}

// get_by_id translates raw repo failure to AccountError::DatabaseError.
#[tokio::test]
async fn get_by_id_translates_repo_failure_to_database_error() {
    let mut mock_ar = MockAccountRepository::new();
    mock_ar
        .expect_get_by_id()
        .once()
        .returning(|_| Err(SimulatedSaveError.into()));
    let svc = AccountService::new(
        Box::new(mock_ar),
        Box::new(MockHoldingRepository::new()),
        Box::new(MockTransactionRepository::new()),
    );
    let err = svc.get_by_id("any-id").await.unwrap_err();
    assert!(matches!(err, AccountError::DatabaseError), "got: {err:?}");
}
