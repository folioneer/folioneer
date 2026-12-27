//! A refusal told to whoever asked (CLI-021, AGT-044): a stable code a script can test and a
//! sentence for a person, for the errors every recording by name meets.

use crate::core::BACKEND;
use serde::Serialize;

use crate::context::account::{AccountError, TransferEnd};
use crate::context::asset::AssetError;
use crate::shared::domain::quantity::non_cash_quantity_text;
use crate::use_cases::shared::by_name;
use crate::use_cases::shared::name_lookup::NameLookupError;

/// A refusal: a stable code a script can test and a sentence for a person (CLI-021).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    /// The code: the recording's own, or the asking interface's.
    pub code: String,
    /// The reason in plain English, naming only what the user typed.
    pub message: String,
}

impl From<AccountError> for Refusal {
    fn from(error: AccountError) -> Self {
        refusal_from_account(&error)
    }
}

impl From<by_name::Refusal> for Refusal {
    fn from(refusal: by_name::Refusal) -> Self {
        match refusal {
            by_name::Refusal::Name(error) => refusal_from_lookup(&error),
            by_name::Refusal::Rule(error) => refusal_from_account(&error),
        }
    }
}

/// CLI-011 — a name the use case could not resolve, naming only what was typed, with any
/// control character escaped: the sentence is printed to a terminal and read by an agent.
pub fn refusal_from_lookup(error: &NameLookupError) -> Refusal {
    let message = match error {
        NameLookupError::AccountNotFound { typed } => {
            format!("no account named \"{}\"", typed.escape_debug())
        }
        NameLookupError::AccountAmbiguous { typed } => {
            format!(
                "more than one account is named \"{}\"",
                typed.escape_debug()
            )
        }
        NameLookupError::AssetNotFound { typed } => {
            format!(
                "no asset matches \"{}\" by name, reference or ISIN",
                typed.escape_debug()
            )
        }
        NameLookupError::AssetAmbiguous { typed } => {
            let typed = typed.escape_debug();
            format!(
                "\"{typed}\" matches more than one asset — use its name, its ISIN, or its reference with its exchange (ASML@XAMS)"
            )
        }
        NameLookupError::DatabaseError => "the portfolio could not be read".to_string(),
    };
    Refusal {
        code: code_of(error),
        message,
    }
}

/// CLI-021 — a price's rejection keeps its code; the sentence is the command line's.
pub fn refusal_from_asset(error: &AssetError) -> Refusal {
    let message = match error {
        // CLI-011 — a name the asset was not found by reads as every recording's.
        AssetError::NameNotFound { .. } | AssetError::NameAmbiguous { .. } => {
            return refusal_from_lookup(&NameLookupError::of_asset(error))
        }
        AssetError::NotPositive => "the price must be above zero".to_string(),
        AssetError::PriceOutOfRange => "the price is above a trillion".to_string(),
        AssetError::InvalidDateFormat { .. } => "the date is not a valid date".to_string(),
        AssetError::DateInFuture => "the date is in the future".to_string(),
        AssetError::Archived => "the asset is archived: unarchive it to record a price".to_string(),
        AssetError::AssetNotFound { .. } => "the asset no longer exists".to_string(),
        AssetError::DatabaseError => "the portfolio could not be read or written".to_string(),
        // The rejections of other operations on an asset, which a price never meets.
        other => format!("refused by the rules ({})", code_of(other)),
    };
    Refusal {
        code: code_of(error),
        message,
    }
}

/// AGT-071 — why an asset, or its prices, were not read: a price's sentences, but a portfolio
/// that was to be read alone.
pub fn refusal_from_asset_read(error: &AssetError) -> Refusal {
    match error {
        AssetError::DatabaseError => refusal_from_lookup(&NameLookupError::DatabaseError),
        other => refusal_from_asset(other),
    }
}

/// The code a rejection carries on the wire: its serde tag (CLI-021); `Unknown`, told in the log,
/// when it has none.
pub fn code_of(error: &(impl Serialize + std::fmt::Debug)) -> String {
    let written = serde_json::to_value(error);
    let code = written
        .as_ref()
        .ok()
        .and_then(|value| value.get("code"))
        .and_then(|code| code.as_str());
    match code {
        Some(code) => code.to_string(),
        None => {
            tracing::error!(target: BACKEND, err = ?error, written = ?written, "a refusal without a code");
            "Unknown".to_string()
        }
    }
}

/// CLI-021 — a recording rejection keeps its code; the sentence is the command line's. Every
/// variant is named, so a new one fails to compile until it has a sentence.
#[expect(clippy::too_many_lines, reason = "one match: a sentence per refusal")]
pub fn refusal_from_account(error: &AccountError) -> Refusal {
    let message = match error {
        AccountError::ArchivedAssetSell => {
            "the asset is archived: unarchive it to sell".to_string()
        }
        AccountError::Oversell {
            available,
            requested,
        } => format!(
            "only {} held on that date, not {}",
            non_cash_quantity_text(*available),
            non_cash_quantity_text(*requested)
        ),
        AccountError::InsufficientCash { .. } => "not enough cash in the account".to_string(),
        AccountError::ClosedPosition => "nothing of this asset is held on that date".to_string(),
        AccountError::CascadingOversell => {
            "this would leave a later transaction without enough units".to_string()
        }
        AccountError::DividendBeforeHolding => {
            "this would date a dividend before the asset was first held".to_string()
        }
        AccountError::FreeSharesNotHeld => {
            "nothing of this asset was held just before that date".to_string()
        }
        AccountError::ReturnOfCapitalBeforeHolding => {
            "this would date a return of capital before the asset was first held".to_string()
        }
        AccountError::WriteOffWithoutReason => {
            "this write-off has no reason: correct it with one".to_string()
        }
        AccountError::TransferToSameAccount => {
            "a transfer goes from one account to another".to_string()
        }
        AccountError::TransferReceivedAboveSent => {
            "the quantity received cannot exceed the quantity sent".to_string()
        }
        AccountError::TransferRateMissing {
            from_currency,
            to_currency,
        } => format!(
            "no {from_currency} to {to_currency} rate is stored on or before that date: give one"
        ),
        AccountError::TransferRateNotOne => {
            "the two accounts share a currency: a transfer between them takes no rate".to_string()
        }
        AccountError::ExchangeRateMissing {
            from_currency,
            to_currency,
        } => format!("the exchange rate is missing: give the {from_currency} to {to_currency} rate"),
        AccountError::ExchangeRateNotOne => {
            "the asset and the account share a currency: the rate is 1".to_string()
        }
        AccountError::PaymentCurrencyMissing {
            asset_currency,
            account_currency,
        } => format!("the currency of the amount is missing: say {asset_currency} or {account_currency}"),
        AccountError::PaymentCurrencyNeither {
            asset_currency,
            account_currency,
        } if asset_currency == account_currency => {
            format!("the asset and the account are in {account_currency}: so is the amount")
        }
        AccountError::PaymentCurrencyNeither {
            asset_currency,
            account_currency,
        } => format!("the amount is in {asset_currency} or in {account_currency}, no other currency"),
        AccountError::PaymentTakesNoRate => {
            "an amount in the account's currency takes no rate: leave the rate out".to_string()
        }
        AccountError::PartOfTransfer => {
            "this is part of a transfer: correct the transfer".to_string()
        }
        AccountError::TransferNotFound => "the transfer no longer exists".to_string(),
        AccountError::ShareExchangeSameAsset => {
            "a share exchange gives one asset for another".to_string()
        }
        AccountError::ShareExchangeRateNotOne => {
            "the currencies are the same: the share exchange's rate is 1".to_string()
        }
        AccountError::ShareExchangeRateMissing {
            from_currency,
            to_currency,
        } => format!("no rate from {from_currency} to {to_currency} on the exchange's date"),
        AccountError::ShareExchangeValueMissing => {
            "a share exchange with cash paid needs the value of the shares received".to_string()
        }
        AccountError::ShareExchangeCashConvertsToNothing => {
            "the cash paid converts to nothing in the account's currency".to_string()
        }
        AccountError::ShareExchangeValueConvertsToNothing => {
            "the value of the shares received converts to nothing".to_string()
        }
        AccountError::ShareExchangeNotFound => "the share exchange no longer exists".to_string(),
        AccountError::SpinOffPercentageOutOfRange => {
            "the spin-off's percentage is above 0, at most 100, with at most four decimals"
                .to_string()
        }
        AccountError::SpinOffWithCash => "a spin-off has no cash part".to_string(),
        AccountError::SpinOffWithQuantityGiven => "a spin-off gives up no shares".to_string(),
        AccountError::SpinOffPercentageWithoutSpinOff => {
            "only a spin-off takes a percentage of the cost".to_string()
        }
        AccountError::FractionNotBelowOneShare => "a fraction is below one share".to_string(),
        AccountError::FractionWithFeesOrRate => {
            "a fraction is credited in the account's currency, with no fees".to_string()
        }
        AccountError::FractionBeforeItsOperation => {
            "a fraction is paid on or after its operation's date".to_string()
        }
        AccountError::FractionGroupAndOperation => {
            "a fraction names a group or its operation, not both".to_string()
        }
        AccountError::FractionOperationNotFound => {
            "the operation the fraction names is not found".to_string()
        }
        AccountError::FractionOperationOfAnotherAccount => {
            "the operation the fraction names is in another account".to_string()
        }
        AccountError::FractionOperationOfAnotherAsset => {
            "the operation the fraction names is of another asset".to_string()
        }
        AccountError::FractionOperationOfAnotherType => {
            "a fraction names a split, free shares or the shares a share exchange brought in"
                .to_string()
        }
        AccountError::OperationGroupNotFound => "the operation no longer has any line".to_string(),
        AccountError::ShareExchangeKindChanged => {
            "a spin-off cannot become an exchange that gives up shares, nor the reverse".to_string()
        }
        AccountError::ShareExchangeRateWithoutValue => {
            "a share exchange without a value of the shares received takes no rate for it"
                .to_string()
        }
        AccountError::ShareExchangeRateWithoutCash => {
            "a share exchange without cash paid takes no rate for it".to_string()
        }
        AccountError::PartOfShareExchange => {
            "this is part of a share exchange: correct the exchange".to_string()
        }
        AccountError::OpeningBalanceOnCashAsset => {
            "an opening balance cannot be recorded on cash".to_string()
        }
        AccountError::InvalidDate => "the date is not a valid date".to_string(),
        AccountError::DateInFuture => "the date is in the future".to_string(),
        AccountError::DateTooOld => "the date is before 1900".to_string(),
        AccountError::QuantityNotPositive => "the quantity must be above zero".to_string(),
        AccountError::UnitPriceNegative => "the price cannot be negative".to_string(),
        AccountError::QuantityOutOfRange => "the quantity is too large".to_string(),
        AccountError::AmountOutOfRange => "a figure is above a trillion".to_string(),
        AccountError::UnitPriceOutOfRange => {
            "the price this total gives cannot be stored".to_string()
        }
        AccountError::FeesNegative => "the fees cannot be negative".to_string(),
        AccountError::ExchangeRateNotPositive => "the exchange rate must be above zero".to_string(),
        AccountError::TotalAmountNotPositive => "the total must be above zero".to_string(),
        AccountError::AmountNotPositive => "the amount must be above zero".to_string(),
        AccountError::TotalAmountBelowFees => "the total is below the fees it includes".to_string(),
        AccountError::InvalidTotalCost => "the total cost cannot be negative".to_string(),
        AccountError::SplitFactorNotPositive => {
            "new and old must be whole numbers above zero".to_string()
        }
        AccountError::SplitFactorIsOne => "a split of 1 for 1 changes nothing".to_string(),
        AccountError::SplitOnCashAsset => "cash cannot be split".to_string(),
        AccountError::SplitCollapsesPosition => {
            "this split would leave nothing of the position".to_string()
        }
        // AGT-066 — interest and management fees (INT-021, FEE-021, FEE-028, FEE-077).
        AccountError::PercentageNotPositive => "the percent must be above zero".to_string(),
        AccountError::PercentageAboveHundred => "the percent cannot be above 100".to_string(),
        AccountError::ResultingQuantityNegative => {
            "the resulting quantity cannot be negative".to_string()
        }
        AccountError::ResultingQuantityNotBelowHeld { held_quantity } => format!(
            "the resulting quantity must be below the {} held on that date",
            non_cash_quantity_text(*held_quantity)
        ),
        AccountError::InterestAmountInvalid => "give either percent or quantity".to_string(),
        AccountError::ManagementFeeAmountInvalid => {
            "give either percent or resulting_quantity".to_string()
        }
        // AGT-066A — the refusal says how to fix it.
        AccountError::ManagementFeesDisabled => {
            "management fees are turned off for this account: the owner turns them on when editing the account in the window".to_string()
        }
        // ACC-061 / ACC-061A — the account is named, and where it stands in a transfer.
        AccountError::ArchivedAccount {
            account_name,
            transfer_end,
            ..
        } => {
            let which = match transfer_end {
                None => "account",
                Some(TransferEnd::Sending) => "sending account",
                Some(TransferEnd::Receiving) => "receiving account",
            };
            format!(
                "the {which} \"{}\" is archived: nothing is written in it until the owner unarchives it",
                account_name.escape_debug()
            )
        }
        AccountError::AccountNotFound { .. } => "the account no longer exists".to_string(),
        AccountError::DatabaseError => {
            "the portfolio could not be read or written".to_string()
        }
        AccountError::AccountNotEmpty => {
            "the account still holds assets or cash: it must be emptied before it is archived"
                .to_string()
        }
        // Rejections of other operations, which no recording by name meets.
        AccountError::NameEmpty
        | AccountError::InvalidCurrency { .. }
        | AccountError::InvalidCountry { .. }
        | AccountError::WrapperNotAvailable { .. }
        | AccountError::NegativeQuantity
        | AccountError::NegativeAveragePrice
        | AccountError::TransactionNotFound
        | AccountError::NoteTextEmpty
        | AccountError::NoteTextTooLong
        | AccountError::ThresholdNotPositive
        | AccountError::ThresholdIncomplete
        | AccountError::NoteOnCashAsset
        | AccountError::TradeOnCashAsset
        | AccountError::NoteOnUnheldAsset
        | AccountError::SplitNotUnrecorded
        | AccountError::SplitNotMarked
        | AccountError::NameAlreadyExists
        | AccountError::NameOfArchivedAccount
        | AccountError::CurrencyNotChangeable
        | AccountError::ProfileNotFound { .. }
        | AccountError::TransferAcrossProfiles => {
            format!("refused by the rules ({})", code_of(error))
        }
    };
    Refusal {
        code: code_of(error),
        message,
    }
}

/// AGT-049 — what an agent is told when the portfolio could not be read or written while it
/// recorded: a transaction and its mark are one write, so neither is there.
pub(crate) fn not_recorded() -> Refusal {
    tracing::error!(target: BACKEND, "agent recording: nothing recorded, the portfolio could not be read or written");
    Refusal {
        code: "NotRecorded".to_string(),
        message: "the portfolio could not be read or written, so nothing was recorded: try again"
            .to_string(),
    }
}

#[cfg(test)]
#[path = "refusal_tests.rs"]
mod tests;
