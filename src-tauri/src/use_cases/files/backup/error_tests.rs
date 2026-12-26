use super::*;
use serde_json::{json, to_value};

// error-model.md wire-shape check — each variant emits a flat { "code": "..." }.
#[test]
fn each_variant_emits_a_code() {
    for (error, wire) in [
        (
            BackupError::FolderUnavailable,
            json!({ "code": "FolderUnavailable" }),
        ),
        (BackupError::WriteFailed, json!({ "code": "WriteFailed" })),
        (BackupError::Unreadable, json!({ "code": "Unreadable" })),
        (
            BackupError::NewerVersion {
                version: Some("0.31.0".into()),
            },
            json!({ "code": "NewerVersion", "version": "0.31.0" }),
        ),
        (BackupError::CopyGone, json!({ "code": "CopyGone" })),
        (BackupError::NotCopied, json!({ "code": "NotCopied" })),
        (BackupError::NotPutAside, json!({ "code": "NotPutAside" })),
        (BackupError::NotReplaced, json!({ "code": "NotReplaced" })),
        (
            BackupError::DatabaseError,
            json!({ "code": "DatabaseError" }),
        ),
    ] {
        let sent = to_value(error).expect("serialized");
        assert_eq!(sent, wire);
    }
}
