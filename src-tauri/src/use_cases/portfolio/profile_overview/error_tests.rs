use super::*;
use serde_json::{json, to_value};

#[test]
fn each_refusal_serializes_as_its_code() {
    let profile =
        to_value(ProfileOverviewError::from(ProfileError::DefaultProfileKept)).expect("serializes");
    let account = to_value(ProfileOverviewError::from(
        AccountError::TransferAcrossProfiles,
    ))
    .expect("serializes");
    assert_eq!(profile, json!({ "code": "DefaultProfileKept" }));
    assert_eq!(account, json!({ "code": "TransferAcrossProfiles" }));
}

// Both contexts hold these two codes: the window reads one shape, whichever refuses.
#[test]
fn a_code_both_contexts_hold_has_one_shape() {
    let profile_id = || "p-1".to_string();
    for (profile, account) in [
        (
            ProfileError::ProfileNotFound {
                profile_id: profile_id(),
            },
            AccountError::ProfileNotFound {
                profile_id: profile_id(),
            },
        ),
        (ProfileError::DatabaseError, AccountError::DatabaseError),
    ] {
        let profile = to_value(ProfileOverviewError::from(profile)).expect("serializes");
        let account = to_value(ProfileOverviewError::from(account)).expect("serializes");
        assert_eq!(profile, account);
    }
}
