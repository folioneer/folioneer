use super::*;

/// error-model.md — every `WriteOffError` variant must serialize to a flat
/// object carrying a string `code`.
#[test]
fn each_write_off_variant_emits_a_code() {
    let cases: Vec<WriteOffError> = vec![
        AccountError::AccountNotFound {
            account_id: "acc-1".to_string(),
        }
        .into(),
        WriteOffTask::AssetNotFound.into(),
        WriteOffTask::ArchivedAsset.into(),
        AccountError::TradeOnCashAsset.into(),
        AccountError::ClosedPosition.into(),
        AccountError::CascadingOversell.into(),
    ];
    for err in cases {
        let value = serde_json::to_value(&err).expect("serialize WriteOffError");
        assert!(
            value.get("code").and_then(|c| c.as_str()).is_some(),
            "WriteOffError variant did not emit a string `code`: {value}"
        );
    }
}
