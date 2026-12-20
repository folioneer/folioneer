use super::*;
use crate::context::account::AccountError;

/// error-model.md — every `ManagementFeeError` variant must serialize to a flat
/// object carrying a string `code` (guards the `#[serde(untagged)]`
/// null-collapse regression across all three leaves).
#[test]
fn each_variant_emits_a_code() {
    let cases: Vec<ManagementFeeError> = vec![
        AccountError::AccountNotFound {
            account_id: "acc-1".to_string(),
        }
        .into(),
        ManagementFeeTask::AssetNotFound.into(),
        ManagementFeeTask::AssetNotHeld.into(),
        ManagementFeeTask::ManagementFeeOnCashAsset.into(),
        AccountError::PercentageNotPositive.into(),
        AccountError::PercentageAboveHundred.into(),
        AccountError::DateInFuture.into(),
    ];
    for err in cases {
        let value = serde_json::to_value(&err).expect("serialize ManagementFeeError");
        assert!(
            value.get("code").and_then(|c| c.as_str()).is_some(),
            "ManagementFeeError variant did not emit a string `code`: {value}"
        );
    }
}
