use super::*;
use crate::context::asset::AssetError;
use crate::use_cases::transaction::holding_transaction::error::{
    DividendError, DividendTask, OpenHoldingError, OpenHoldingTask,
};
use crate::use_cases::transaction::shared::NameLookupError;

// CLI-021 — a recording rejection keeps its code; the sentence names the reason.
#[test]
fn cli_021_recording_rejections_keep_their_code() {
    let cases = [
        (
            AccountError::Oversell {
                available: 100_000_000,
                requested: 250_000_000,
            },
            "Oversell",
            "only 1 held on that date, not 2.5",
        ),
        (
            AccountError::ClosedPosition,
            "ClosedPosition",
            "nothing of this asset is held on that date",
        ),
        (
            AccountError::CascadingOversell,
            "CascadingOversell",
            "this would leave a later transaction without enough units",
        ),
        (
            AccountError::DividendBeforeHolding,
            "DividendBeforeHolding",
            "this would date a dividend before the asset was first held",
        ),
        (
            AccountError::WriteOffWithoutReason,
            "WriteOffWithoutReason",
            "this write-off has no reason: correct it with one",
        ),
        (
            AccountError::DateInFuture,
            "DateInFuture",
            "the date is in the future",
        ),
        (
            AccountError::DateTooOld,
            "DateTooOld",
            "the date is before 1900",
        ),
        (
            AccountError::InvalidDate,
            "InvalidDate",
            "the date is not a valid date",
        ),
        (
            AccountError::QuantityNotPositive,
            "QuantityNotPositive",
            "the quantity must be above zero",
        ),
        (
            AccountError::UnitPriceNegative,
            "UnitPriceNegative",
            "the price cannot be negative",
        ),
        (
            AccountError::QuantityOutOfRange,
            "QuantityOutOfRange",
            "the quantity is too large",
        ),
        (
            AccountError::AmountOutOfRange,
            "AmountOutOfRange",
            "a figure is above a trillion",
        ),
        (
            AccountError::UnitPriceOutOfRange,
            "UnitPriceOutOfRange",
            "the price this total gives cannot be stored",
        ),
        (
            AccountError::FeesNegative,
            "FeesNegative",
            "the fees cannot be negative",
        ),
        (
            AccountError::ExchangeRateNotPositive,
            "ExchangeRateNotPositive",
            "the exchange rate must be above zero",
        ),
        (
            AccountError::TotalAmountNotPositive,
            "TotalAmountNotPositive",
            "the total must be above zero",
        ),
        (
            AccountError::TotalAmountBelowFees,
            "TotalAmountBelowFees",
            "the total is below the fees it includes",
        ),
        (
            AccountError::InvalidTotalCost,
            "InvalidTotalCost",
            "the total cost cannot be negative",
        ),
        (
            AccountError::OpeningBalanceOnCashAsset,
            "OpeningBalanceOnCashAsset",
            "an opening balance cannot be recorded on cash",
        ),
        (
            AccountError::DatabaseError,
            "DatabaseError",
            "the portfolio could not be read or written",
        ),
        (
            AccountError::NameEmpty,
            "NameEmpty",
            "refused by the rules (NameEmpty)",
        ),
    ];
    for (error, code, message) in cases {
        let refusal = refusal_from_account(&error);
        assert_eq!(
            (refusal.code.as_str(), refusal.message.as_str()),
            (code, message)
        );
    }
}

// CLI-021 — an opening balance's own rejections keep their code too.
#[test]
fn cli_021_opening_balance_rejections_keep_their_code() {
    let archived = refusal_from_open(&OpenHoldingError::UseCase(OpenHoldingTask::ArchivedAsset));
    assert_eq!(
        (archived.code.as_str(), archived.message.as_str()),
        ("ArchivedAsset", "the asset is archived")
    );
    let gone = refusal_from_open(&OpenHoldingError::UseCase(OpenHoldingTask::AssetNotFound));
    assert_eq!(gone.code, "AssetNotFound");
    let cash = refusal_from_open(&OpenHoldingError::UseCase(
        OpenHoldingTask::OpeningBalanceOnCashAsset,
    ));
    assert_eq!(
        cash.message,
        "an opening balance cannot be recorded on cash"
    );
    let through = refusal_from_open(&OpenHoldingError::Account(AccountError::DateInFuture));
    assert_eq!(through.code, "DateInFuture");
}

// CLI-011 / AGT-042 — what was typed is repeated with its control characters escaped:
// the sentence reaches a terminal and an agent.
#[test]
fn cli_011_a_lookup_refusal_escapes_what_was_typed() {
    let typed = "PEA\u{1b}[2J\nRecorded:".to_string();
    for error in [
        NameLookupError::AccountNotFound {
            typed: typed.clone(),
        },
        NameLookupError::AccountAmbiguous {
            typed: typed.clone(),
        },
        NameLookupError::AssetNotFound {
            typed: typed.clone(),
        },
        NameLookupError::AssetAmbiguous {
            typed: typed.clone(),
        },
    ] {
        let message = refusal_from_lookup(&error).message;
        assert!(message.contains("PEA\\u{1b}[2J\\nRecorded:"), "{message}");
        assert!(!message.chars().any(char::is_control), "{message}");
    }
}

// CLI-021 — a price's rejections keep their code, each with its sentence.
#[test]
fn cli_021_price_rejections_keep_their_code() {
    for (error, code, message) in [
        (
            AssetError::NotPositive,
            "NotPositive",
            "the price must be above zero",
        ),
        (
            AssetError::PriceOutOfRange,
            "PriceOutOfRange",
            "the price is above a trillion",
        ),
        (
            AssetError::DateInFuture,
            "DateInFuture",
            "the date is in the future",
        ),
        (
            AssetError::Archived,
            "Archived",
            "the asset is archived: unarchive it to record a price",
        ),
        (
            AssetError::InvalidDateFormat {
                date: "31/12/2019".to_string(),
            },
            "InvalidDateFormat",
            "the date is not a valid date",
        ),
    ] {
        let refusal = refusal_from_asset(&error);
        assert_eq!(
            (refusal.code.as_str(), refusal.message.as_str()),
            (code, message)
        );
    }
}

// CLI-021 — a dividend's rejections keep their code, each with its sentence.
#[test]
fn cli_021_dividend_rejections_keep_their_code() {
    for (task, code, message) in [
        (
            DividendTask::AssetNotHeld,
            "AssetNotHeld",
            "the asset was not held in the account on that date",
        ),
        (
            DividendTask::AssetNotFound,
            "AssetNotFound",
            "the asset no longer exists",
        ),
        (
            DividendTask::DividendOnCashAsset,
            "DividendOnCashAsset",
            "a dividend cannot be recorded on cash",
        ),
    ] {
        let refusal = refusal_from_dividend(&DividendError::UseCase(task));
        assert_eq!(
            (refusal.code.as_str(), refusal.message.as_str()),
            (code, message)
        );
    }
    let refusal = refusal_from_dividend(&DividendError::Account(AccountError::AmountNotPositive));
    assert_eq!(refusal.code, "AmountNotPositive");
    assert_eq!(refusal.message, "the amount must be above zero");
}

// CLI-011 — a name the use case could not resolve keeps its code and names only what was
// typed.
#[test]
fn cli_011_lookup_refusals_name_only_what_was_typed() {
    let typed = || "PEA".to_string();
    let cases = [
        (
            NameLookupError::AccountNotFound { typed: typed() },
            "AccountNotFound",
            "no account named \"PEA\"",
        ),
        (
            NameLookupError::AccountAmbiguous { typed: typed() },
            "AccountAmbiguous",
            "more than one account is named \"PEA\"",
        ),
        (
            NameLookupError::AssetNotFound { typed: typed() },
            "AssetNotFound",
            "no asset matches \"PEA\" by name, reference or ISIN",
        ),
        (
            NameLookupError::AssetAmbiguous { typed: typed() },
            "AssetAmbiguous",
            "\"PEA\" matches more than one asset — use its name, its ISIN, or its reference with its exchange (ASML@XAMS)",
        ),
        (
            NameLookupError::DatabaseError,
            "DatabaseError",
            "the portfolio could not be read",
        ),
    ];
    for (error, code, message) in cases {
        let refusal = refusal_from_lookup(&error);
        assert_eq!(
            (refusal.code.as_str(), refusal.message.as_str()),
            (code, message)
        );
    }
}
