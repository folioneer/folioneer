use super::*;
use crate::shared::domain::profile_id::default_profile_id;

// PFL-020 — a name is trimmed; an empty one is refused.
#[test]
fn a_name_is_trimmed_and_never_empty() {
    assert_eq!(
        Profile::new("  Parent ").expect("named").name.as_deref(),
        Some("Parent")
    );
    assert!(matches!(
        Profile::new("   "),
        Err(ProfileError::ProfileNameEmpty)
    ));
}

// PFL-011 — the default profile is told apart by its identifier.
#[test]
fn the_default_profile_is_known_by_its_identifier() {
    let default = Profile::restore(default_profile_id(), None);
    assert!(default.is_default());
    assert!(!Profile::new("Parent").expect("named").is_default());
}

// PFL-030 — a rename trims the name, keeps the identifier, and refuses an empty one.
#[test]
fn a_rename_trims_and_keeps_the_identifier() {
    let default = Profile::restore(default_profile_id(), None);
    let renamed = default.clone().renamed(" Me ").expect("renamed");
    assert_eq!(renamed.id, default.id);
    assert_eq!(renamed.name.as_deref(), Some("Me"));
    assert!(matches!(
        default.renamed(" "),
        Err(ProfileError::ProfileNameEmpty)
    ));
}

// PFL-040 — only a profile holding no account, never the default one, may be removed.
#[test]
fn a_profile_is_removable_when_empty_and_not_the_default() {
    let parent = Profile::new("Parent").expect("named");
    assert!(ProfileSummary::new(parent.clone(), 0, 0).removable);
    assert!(!ProfileSummary::new(parent.clone(), 2, 0).removable);
    assert!(!ProfileSummary::new(parent, 0, 1).removable);
    let default = Profile::restore(default_profile_id(), None);
    assert!(!ProfileSummary::new(default, 0, 0).removable);
}
