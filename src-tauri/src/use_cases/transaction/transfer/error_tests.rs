use super::*;
use serde_json::{json, to_value};

#[test]
fn transfer_errors_serialize_as_their_code() {
    assert_eq!(
        to_value(TransferError::UseCase(TransferTask::TransferOfCash)).unwrap(),
        json!({ "code": "TransferOfCash" })
    );
    assert_eq!(
        to_value(TransferError::Account(AccountError::TransferNotFound)).unwrap(),
        json!({ "code": "TransferNotFound" })
    );
}
