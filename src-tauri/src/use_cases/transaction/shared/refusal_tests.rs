use super::*;
use crate::context::asset::AssetError;
use crate::use_cases::shared::name_lookup::NameLookupError;

// AGT-048 — a recording rejection keeps its code; the sentence names the reason.
#[test]
fn agt_048_recording_rejections_keep_their_code() {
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
            AccountError::FreeSharesNotHeld,
            "FreeSharesNotHeld",
            "nothing of this asset was held just before that date",
        ),
        (
            AccountError::ReturnOfCapitalBeforeHolding,
            "ReturnOfCapitalBeforeHolding",
            "this would date a return of capital before the asset was first held",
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

// AGT-042 — what was typed is repeated with its control characters escaped:
// the sentence reaches an agent.
#[test]
fn agt_042_a_lookup_refusal_escapes_what_was_typed() {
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

// AGT-048 — a price's rejections keep their code, each with its sentence.
#[test]
fn agt_048_price_rejections_keep_their_code() {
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

// AGT-044B — a name the use case could not resolve keeps its code and names only what was
// typed.
#[test]
fn agt_044b_lookup_refusals_name_only_what_was_typed() {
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
            "\"PEA\" matches more than one asset — name it by what it alone has: its name, its reference, its ISIN, or its reference with its exchange (ASML@XAMS)",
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

// #1217 — an error with no code is answered `Unknown`, and the log says which one it was.
#[test]
fn an_error_with_no_code_is_told_in_the_log() {
    #[derive(Debug, Serialize)]
    struct NoCode {
        reason: &'static str,
    }
    let folder = tempfile::tempdir().expect("folder");
    let layer = crate::core::log_lines::LogLinesLayer::open(folder.path()).expect("log");
    let subscriber = tracing_subscriber::prelude::__tracing_subscriber_SubscriberExt::with(
        tracing_subscriber::registry(),
        layer,
    );
    let code =
        tracing::subscriber::with_default(subscriber, || code_of(&NoCode { reason: "none" }));

    assert_eq!(code, "Unknown");
    let lines = crate::core::log_lines::LogLines::new(folder.path())
        .latest(10, chrono::Utc::now())
        .expect("lines");
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].level, "ERROR");
    assert_eq!(lines[0].text, "a refusal without a code");
}
