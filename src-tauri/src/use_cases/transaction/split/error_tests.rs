mod split_error_wire_tests {
    use super::super::*;

    /// error-model.md — every `SplitError` variant must serialize to a flat
    /// object carrying a string `code` (guards the `#[serde(untagged)]`
    /// null-collapse regression across both leaves).
    #[test]
    fn each_variant_emits_a_code() {
        let cases: Vec<SplitError> = vec![
            AccountError::AccountNotFound {
                account_id: "acc-1".to_string(),
            }
            .into(),
            SplitTask::AssetNotFound.into(),
            SplitTask::AssetNotHeld.into(),
            AccountError::SplitFactorNotPositive.into(),
            AccountError::SplitFactorIsOne.into(),
            AccountError::SplitOnCashAsset.into(),
            AccountError::SplitCollapsesPosition.into(),
            AccountError::ClosedPosition.into(),
        ];
        for err in cases {
            let value = serde_json::to_value(&err).expect("serialize SplitError");
            assert!(
                value.get("code").and_then(|c| c.as_str()).is_some(),
                "SplitError variant did not emit a string `code`: {value}"
            );
        }
    }
}

mod free_shares_error_wire_tests {
    use super::super::*;

    /// error-model.md — every `FreeSharesError` variant must serialize to a flat
    /// object carrying a string `code` (guards the `#[serde(untagged)]`
    /// null-collapse regression across all three leaves).
    #[test]
    fn each_variant_emits_a_code() {
        // FSD-011 — all eligibility error variants must serialize correctly
        let cases: Vec<FreeSharesError> = vec![
            AccountError::AccountNotFound {
                account_id: "acc-1".to_string(),
            }
            .into(),
            FreeSharesTask::AssetNotFound.into(),
            FreeSharesTask::AssetNotHeld.into(),
            FreeSharesTask::FreeSharesOnCashAsset.into(),
            AccountError::QuantityNotPositive.into(),
            AccountError::DateInFuture.into(),
        ];
        for err in cases {
            let value = serde_json::to_value(&err).expect("serialize FreeSharesError");
            assert!(
                value.get("code").and_then(|c| c.as_str()).is_some(),
                "FreeSharesError variant did not emit a string `code`: {value}"
            );
        }
    }
}
