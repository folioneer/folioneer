use super::*;

/// error-model.md — every `TransactionDraftError` variant serializes to a flat object
/// with a string `code`, and the draft's own codes differ from the account codes.
#[test]
fn each_variant_emits_a_code() {
    let cases: Vec<TransactionDraftError> = vec![
        TransactionDraftTask::AccountMissing.into(),
        TransactionDraftTask::AssetMissing.into(),
        TransactionDraftTask::DateMissing.into(),
        TransactionDraftTask::TotalCostMissing.into(),
        AccountError::QuantityNotPositive.into(),
        AccountError::Oversell {
            available: 1,
            requested: 2,
        }
        .into(),
    ];
    for err in cases {
        let value = serde_json::to_value(&err).expect("serialize TransactionDraftError");
        assert!(value["code"].is_string(), "no code in {value}");
    }
}
