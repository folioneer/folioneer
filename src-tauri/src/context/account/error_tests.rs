use super::*;
use serde_json::{json, to_value};

/// Verifies the `#[serde(tag = "code")]` contract: every variant emits a
/// flat `{ "code": "VariantName", ...payload }` object on the wire. A missing
/// or mis-tagged variant collapses to `null` under an untagged composite —
/// this test catches that regression for `AccountError` itself.
// TRX-024G — what the window gets for a text the core does not read.
#[test]
fn trx_024g_a_text_is_refused_with_a_code() {
    use crate::shared::domain::quantity::stored_quantity;
    let refusal = |text: &str| AccountError::from(stored_quantity("BTC", text).unwrap_err());
    assert!(matches!(refusal("abc"), AccountError::QuantityNotPositive));
    assert!(matches!(
        refusal("99999999999999"),
        AccountError::QuantityOutOfRange
    ));
}

#[test]
fn each_variant_emits_a_code() {
    assert_eq!(
        to_value(AccountError::AmountOutOfRange).unwrap(),
        json!({ "code": "AmountOutOfRange" })
    );
    assert_eq!(
        to_value(AccountError::NameEmpty).unwrap(),
        json!({ "code": "NameEmpty" })
    );
    assert_eq!(
        to_value(AccountError::InvalidCurrency {
            currency: "XX".into()
        })
        .unwrap(),
        json!({ "code": "InvalidCurrency", "currency": "XX" })
    );
    assert_eq!(
        to_value(AccountError::NegativeQuantity).unwrap(),
        json!({ "code": "NegativeQuantity" })
    );
    assert_eq!(
        to_value(AccountError::NegativeAveragePrice).unwrap(),
        json!({ "code": "NegativeAveragePrice" })
    );
    assert_eq!(
        to_value(AccountError::InvalidTotalCost).unwrap(),
        json!({ "code": "InvalidTotalCost" })
    );
    assert_eq!(
        to_value(AccountError::OpeningBalanceOnCashAsset).unwrap(),
        json!({ "code": "OpeningBalanceOnCashAsset" })
    );
    assert_eq!(
        to_value(AccountError::ArchivedAssetSell).unwrap(),
        json!({ "code": "ArchivedAssetSell" })
    );
    assert_eq!(
        to_value(AccountError::TradeOnCashAsset).unwrap(),
        json!({ "code": "TradeOnCashAsset" })
    );
    assert_eq!(
        to_value(AccountError::ClosedPosition).unwrap(),
        json!({ "code": "ClosedPosition" })
    );
    assert_eq!(
        to_value(AccountError::Oversell {
            available: 1,
            requested: 2
        })
        .unwrap(),
        json!({ "code": "Oversell", "available": "0.00000001", "requested": "0.00000002" })
    );
    assert_eq!(
        to_value(AccountError::CascadingOversell).unwrap(),
        json!({ "code": "CascadingOversell" })
    );
    assert_eq!(
        to_value(AccountError::DividendBeforeHolding).unwrap(),
        json!({ "code": "DividendBeforeHolding" })
    );
    assert_eq!(
        to_value(AccountError::FreeSharesNotHeld).unwrap(),
        json!({ "code": "FreeSharesNotHeld" })
    );
    assert_eq!(
        to_value(AccountError::TransferRateMissing {
            from_currency: "EUR".into(),
            to_currency: "USD".into()
        })
        .unwrap(),
        json!({ "code": "TransferRateMissing", "from_currency": "EUR", "to_currency": "USD" })
    );
    assert_eq!(
        to_value(AccountError::PartOfTransfer).unwrap(),
        json!({ "code": "PartOfTransfer" })
    );
    assert_eq!(
        to_value(AccountError::TransactionNotFound).unwrap(),
        json!({ "code": "TransactionNotFound" })
    );
    assert_eq!(
        to_value(AccountError::InsufficientCash {
            current_balance_micros: 500,
            currency: "EUR".into()
        })
        .unwrap(),
        json!({ "code": "InsufficientCash", "current_balance_micros": 500, "currency": "EUR" })
    );
    assert_eq!(
        to_value(AccountError::InvalidDate).unwrap(),
        json!({ "code": "InvalidDate" })
    );
    assert_eq!(
        to_value(AccountError::DateInFuture).unwrap(),
        json!({ "code": "DateInFuture" })
    );
    assert_eq!(
        to_value(AccountError::DateTooOld).unwrap(),
        json!({ "code": "DateTooOld" })
    );
    assert_eq!(
        to_value(AccountError::QuantityNotPositive).unwrap(),
        json!({ "code": "QuantityNotPositive" })
    );
    assert_eq!(
        to_value(AccountError::AmountNotPositive).unwrap(),
        json!({ "code": "AmountNotPositive" })
    );
    assert_eq!(
        to_value(AccountError::UnitPriceNegative).unwrap(),
        json!({ "code": "UnitPriceNegative" })
    );
    assert_eq!(
        to_value(AccountError::FeesNegative).unwrap(),
        json!({ "code": "FeesNegative" })
    );
    assert_eq!(
        to_value(AccountError::ExchangeRateNotPositive).unwrap(),
        json!({ "code": "ExchangeRateNotPositive" })
    );
    assert_eq!(
        to_value(AccountError::TotalAmountNotPositive).unwrap(),
        json!({ "code": "TotalAmountNotPositive" })
    );
    assert_eq!(
        to_value(AccountError::TotalAmountBelowFees).unwrap(),
        json!({ "code": "TotalAmountBelowFees" })
    );
    assert_eq!(
        to_value(AccountError::UnitPriceOutOfRange).unwrap(),
        json!({ "code": "UnitPriceOutOfRange" })
    );
    assert_eq!(
        to_value(AccountError::AccountNotFound {
            account_id: "acc-1".into()
        })
        .unwrap(),
        json!({ "code": "AccountNotFound", "account_id": "acc-1" })
    );
    assert_eq!(
        to_value(AccountError::NameAlreadyExists).unwrap(),
        json!({ "code": "NameAlreadyExists" })
    );
    assert_eq!(
        to_value(AccountError::DatabaseError).unwrap(),
        json!({ "code": "DatabaseError" })
    );
    // FEE variants
    assert_eq!(
        to_value(AccountError::PercentageNotPositive).unwrap(),
        json!({ "code": "PercentageNotPositive" })
    );
    assert_eq!(
        to_value(AccountError::PercentageAboveHundred).unwrap(),
        json!({ "code": "PercentageAboveHundred" })
    );
    // FEE-021/028 variants
    assert_eq!(
        to_value(AccountError::ManagementFeeAmountInvalid).unwrap(),
        json!({ "code": "ManagementFeeAmountInvalid" })
    );
    assert_eq!(
        to_value(AccountError::ResultingQuantityNegative).unwrap(),
        json!({ "code": "ResultingQuantityNegative" })
    );
    assert_eq!(
        to_value(AccountError::ResultingQuantityNotBelowHeld {
            held_quantity: 25_000_000
        })
        .unwrap(),
        json!({ "code": "ResultingQuantityNotBelowHeld", "held_quantity": "0.25" })
    );
    // INT variant
    assert_eq!(
        to_value(AccountError::InterestAmountInvalid).unwrap(),
        json!({ "code": "InterestAmountInvalid" })
    );
    assert_eq!(
        to_value(AccountError::ManagementFeesDisabled).unwrap(),
        json!({ "code": "ManagementFeesDisabled" })
    );
    // HNO variants
    assert_eq!(
        to_value(AccountError::NoteTextEmpty).unwrap(),
        json!({ "code": "NoteTextEmpty" })
    );
    assert_eq!(
        to_value(AccountError::NoteTextTooLong).unwrap(),
        json!({ "code": "NoteTextTooLong" })
    );
    assert_eq!(
        to_value(AccountError::ThresholdNotPositive).unwrap(),
        json!({ "code": "ThresholdNotPositive" })
    );
    assert_eq!(
        to_value(AccountError::ThresholdIncomplete).unwrap(),
        json!({ "code": "ThresholdIncomplete" })
    );
    assert_eq!(
        to_value(AccountError::NoteOnCashAsset).unwrap(),
        json!({ "code": "NoteOnCashAsset" })
    );
    assert_eq!(
        to_value(AccountError::NoteOnUnheldAsset).unwrap(),
        json!({ "code": "NoteOnUnheldAsset" })
    );
}

// to_holding_tx_error is the anyhow→typed bridge for the four
// holding-tx aggregate methods (buy/sell/correct/cancel) that still return
// `anyhow::Result`. One global test covers the three branches: known
// domain leaves route to their typed variant; everything else translates
// to Application(DatabaseError).
#[test]
fn to_holding_tx_error_maps_every_branch() {
    // AccountError leaf → Operation
    let op_err = AccountError::Oversell {
        available: 10,
        requested: 99,
    };
    assert!(matches!(
        to_holding_tx_error(anyhow::Error::new(op_err)),
        AccountError::Oversell {
            available: 10,
            requested: 99
        }
    ));

    // AccountError leaf → Validation
    assert!(matches!(
        to_holding_tx_error(anyhow::Error::new(AccountError::DateInFuture)),
        AccountError::DateInFuture
    ));

    // Anything else → Application(DatabaseError) (the catch-all path)
    assert!(matches!(
        to_holding_tx_error(anyhow::anyhow!("synthetic infra failure")),
        AccountError::DatabaseError
    ));
}
