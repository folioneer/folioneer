use super::*;

// REP-018 — the kind of an error is a name, never its sentence.
#[test]
fn rep_018_an_error_is_told_by_its_kind() {
    let denied = std::io::Error::new(std::io::ErrorKind::PermissionDenied, "/home/ana refused");
    let told = |error: anyhow::Error| match StartFailure::from_error(&error) {
        StartFailure::NotOpened { step, error, .. } => (step, error),
        other => panic!("{other:?}"),
    };

    let error = anyhow::Error::from(denied).context("Failed to create the file");
    assert_eq!(
        told(error),
        (UpdateStep::Opening, "PermissionDenied".to_string())
    );
    assert_eq!(
        told(anyhow::anyhow!("a sentence about /home/ana")),
        (UpdateStep::Opening, "Other".to_string())
    );
}
