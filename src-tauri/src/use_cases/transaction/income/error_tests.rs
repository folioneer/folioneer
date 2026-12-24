use super::*;

/// error-model.md — every `DividendError` variant must serialize to a flat
/// object carrying a string `code` (guards the `#[serde(untagged)]`
/// null-collapse regression across all three leaves).
#[test]
fn each_dividend_variant_emits_a_code() {
    let cases: Vec<DividendError> = vec![
        AccountError::AccountNotFound {
            account_id: "acc-1".to_string(),
        }
        .into(),
        DividendTask::AssetNotFound.into(),
        DividendTask::AssetNotHeld.into(),
        DividendTask::DividendOnCashAsset.into(),
        AccountError::AmountNotPositive.into(),
        AccountError::ExchangeRateNotPositive.into(),
    ];
    for err in cases {
        let value = serde_json::to_value(&err).expect("serialize DividendError");
        assert!(
            value.get("code").and_then(|c| c.as_str()).is_some(),
            "DividendError variant did not emit a string `code`: {value}"
        );
    }
}

/// error-model.md — every `InterestError` variant must serialize to a flat
/// object carrying a string `code` (guards the `#[serde(untagged)]`
/// null-collapse regression across all three leaves).
#[test]
fn each_interest_variant_emits_a_code() {
    let cases: Vec<InterestError> = vec![
        AccountError::AccountNotFound {
            account_id: "acc-1".to_string(),
        }
        .into(),
        InterestTask::AssetNotFound.into(),
        InterestTask::InterestNotEligible.into(),
        InterestTask::AssetNotHeld.into(),
        AccountError::InterestAmountInvalid.into(),
        AccountError::PercentageNotPositive.into(),
        AccountError::PercentageAboveHundred.into(),
        AccountError::QuantityNotPositive.into(),
        AccountError::DateInFuture.into(),
    ];
    for err in cases {
        let value = serde_json::to_value(&err).expect("serialize InterestError");
        assert!(
            value.get("code").and_then(|c| c.as_str()).is_some(),
            "InterestError variant did not emit a string `code`: {value}"
        );
    }
}
