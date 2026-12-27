use super::*;
use serde_json::{json, to_value};

// AST-042 — the refusal reaches the window under its own code.
#[test]
fn ast_042_the_currency_refusal_keeps_its_code() {
    let refused: UpdateAssetError = AssetError::CurrencyNotEditable.into();
    let sent = to_value(&refused).expect("serialized");
    assert_eq!(sent, json!({ "code": "CurrencyNotEditable" }));
}

// The accounts' failure reaches the window under its own code.
#[test]
fn a_failure_of_the_accounts_keeps_its_code() {
    let refused: UpdateAssetError = AccountError::DatabaseError.into();
    let sent = to_value(&refused).expect("serialized");
    assert_eq!(sent, json!({ "code": "DatabaseError" }));
}
