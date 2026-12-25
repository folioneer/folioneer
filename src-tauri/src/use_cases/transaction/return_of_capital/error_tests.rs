use super::*;

/// error-model.md — every `ReturnOfCapitalError` variant serializes to a flat object
/// carrying a string `code`.
#[test]
fn each_return_of_capital_variant_emits_a_code() {
    let cases: Vec<(ReturnOfCapitalError, &str)> = vec![
        (
            AccountError::ReturnOfCapitalBeforeHolding.into(),
            "ReturnOfCapitalBeforeHolding",
        ),
        (AccountError::AmountNotPositive.into(), "AmountNotPositive"),
        (ReturnOfCapitalTask::AssetNotFound.into(), "AssetNotFound"),
        (
            ReturnOfCapitalTask::ReturnOfCapitalOnCashAsset.into(),
            "ReturnOfCapitalOnCashAsset",
        ),
    ];
    for (error, code) in cases {
        let value = serde_json::to_value(&error).expect("a serialized error");
        assert_eq!(value.get("code").and_then(|c| c.as_str()), Some(code));
    }
}
