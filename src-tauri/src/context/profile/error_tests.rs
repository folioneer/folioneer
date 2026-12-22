use super::*;
use serde_json::{json, to_value};

#[test]
fn each_variant_emits_its_code() {
    for (error, code) in [
        (ProfileError::ProfileNameEmpty, "ProfileNameEmpty"),
        (
            ProfileError::ProfileNameAlreadyExists,
            "ProfileNameAlreadyExists",
        ),
        (ProfileError::ProfileNotEmpty, "ProfileNotEmpty"),
        (
            ProfileError::ProfileHoldsArchivedAccounts,
            "ProfileHoldsArchivedAccounts",
        ),
        (ProfileError::DefaultProfileKept, "DefaultProfileKept"),
        (ProfileError::DatabaseError, "DatabaseError"),
    ] {
        let sent = to_value(error).expect("serializes");
        assert_eq!(sent, json!({ "code": code }));
    }
}

#[test]
fn an_unknown_profile_is_named() {
    let error = ProfileError::ProfileNotFound {
        profile_id: "p-1".into(),
    };
    let sent = to_value(error).expect("serializes");
    assert_eq!(
        sent,
        json!({ "code": "ProfileNotFound", "profile_id": "p-1" })
    );
}
