/// Single flat error enum for the `account` bounded context (gold error model).
///
/// Every failure the BC can raise — aggregate-invariant rejections from domain
/// methods, transaction-factory validation, holding validation, and service-layer
/// lookup / uniqueness / infrastructure translation — lives in this one type.
/// `#[serde(tag = "code")]` makes each variant serialize as
/// `{ "code": "VariantName", ...payload }` on the wire.
#[derive(Debug, thiserror::Error, serde::Serialize, specta::Type, Clone)]
#[serde(tag = "code")]
pub enum AccountError {
    // --- Account aggregate construction (own-input validation) ---
    /// Account name is empty or whitespace-only.
    #[error("Account name cannot be empty")]
    NameEmpty,
    /// ACC-041 — the account's country is not two upper-case letters.
    #[error("Country is not a two-letter code: {country}")]
    InvalidCountry {
        /// The country that was given.
        country: String,
    },
    /// ACC-043 — the wrapper is not in the wrapper lists, nor the one the account already has.
    #[error("Wrapper is not in the wrapper lists: {wrapper}")]
    WrapperNotAvailable {
        /// The wrapper identifier that was given.
        wrapper: String,
    },
    /// The currency string is not a valid ISO 4217 code.
    #[error("Invalid currency code: {currency}")]
    InvalidCurrency {
        /// The offending currency string the caller passed.
        currency: String,
    },

    // --- Holding validation ---
    /// Holding quantity is negative.
    #[error("Holding quantity cannot be negative")]
    NegativeQuantity,
    /// Holding average_price is negative.
    #[error("Holding average_price cannot be negative")]
    NegativeAveragePrice,

    // --- Opening balance ---
    /// total_cost was negative (TRX-045). A zero total cost is valid (e.g. a
    /// mined / gifted / airdropped position).
    #[error("Total cost must not be negative")]
    InvalidTotalCost,
    /// An opening balance cannot target the account's cash line (CSH-061);
    /// initial cash is recorded via a Deposit instead.
    #[error("Opening balance cannot target the cash line")]
    OpeningBalanceOnCashAsset,
    /// A purchase or a sale cannot target the account's cash line (CSH-062); cash
    /// moves by a Deposit or a Withdrawal.
    #[error("A purchase or a sale cannot target the cash line")]
    TradeOnCashAsset,
    /// A sale cannot target an archived asset (SEL-037): it is unarchived first.
    #[error("An archived asset cannot be sold")]
    ArchivedAssetSell,

    /// A price, a rate, fees, a total, a dividend's amount, a split's factor, a note's
    /// threshold, or a figure the replay computes from them passes a trillion, what every
    /// device reads (TRX-020, HNO-011, SYN-034).
    #[error("An amount is larger than every device reads")]
    AmountOutOfRange,

    // --- Account aggregate operations (buy/sell/correct/cancel/cash) ---
    /// Attempt to sell an asset with no open position (quantity = 0).
    #[error("No units available to sell (closed position)")]
    ClosedPosition,
    /// Sell quantity exceeds the currently held units.
    #[error("Oversell: requested {requested} exceeds available {available}")]
    Oversell {
        /// Units currently held before the sale.
        #[serde(serialize_with = "crate::shared::domain::quantity::as_text")]
        #[specta(type = String)]
        available: i64,
        /// Units the operation attempts to sell.
        #[serde(serialize_with = "crate::shared::domain::quantity::as_text")]
        #[specta(type = String)]
        requested: i64,
    },
    /// Correcting a transaction would leave a later sell with insufficient units.
    #[error("Editing this transaction would create a cascading oversell")]
    CascadingOversell,
    /// DIV-011 / DIV-040 — a dividend is dated, or would be left dated, before the account
    /// first held its asset.
    #[error("A dividend of this asset would be dated before the asset was first held")]
    DividendBeforeHolding,
    /// A stored write-off has no reason, and its correction names none (WOF-033).
    #[error("This write-off has no reason; correct it with one")]
    WriteOffWithoutReason,
    /// A transfer names one account as both its sending and receiving side (TRF-010).
    #[error("A transfer moves a holding to another account")]
    TransferToSameAccount,
    /// A transfer receives more than it sends (TRF-011).
    #[error("The quantity received cannot exceed the quantity sent")]
    TransferReceivedAboveSent,
    /// A transfer between two currencies has no rate given and none stored (TRF-022).
    #[error(
        "No exchange rate from {from_currency} to {to_currency} on or before the transfer's date"
    )]
    TransferRateMissing {
        /// The sending account's currency.
        from_currency: String,
        /// The receiving account's currency.
        to_currency: String,
    },
    /// A transfer between accounts of one currency names a rate other than one (TRF-022).
    #[error("A transfer between accounts of one currency takes no exchange rate")]
    TransferRateNotOne,
    /// A dividend whose asset and account share a currency names a rate other than one
    /// (DIV-022A).
    #[error("A dividend in the account's own currency takes a rate of one")]
    DividendRateNotOne,
    /// A part of a transfer is corrected alone (TRF-031).
    #[error("This transaction is part of a transfer; correct the transfer")]
    PartOfTransfer,
    /// No transfer with the given id exists (TRF-030, TRF-040).
    #[error("Transfer not found")]
    TransferNotFound,
    /// A share exchange gives up and receives one asset (SHX-010).
    #[error("A share exchange gives one asset for another")]
    ShareExchangeSameAsset,
    /// A share exchange between the same currencies names a rate other than one (SHX-010,
    /// SHX-011).
    #[error("A share exchange in the account's own currency takes a rate of one")]
    ShareExchangeRateNotOne,
    /// A share exchange's cash paid, or its value, in another currency has no rate given
    /// and, for the value, none stored (SHX-010, SHX-011).
    #[error("No exchange rate from {from_currency} to {to_currency} on the exchange's date")]
    ShareExchangeRateMissing {
        /// The received asset's currency.
        from_currency: String,
        /// The account's currency.
        to_currency: String,
    },
    /// A share exchange names a rate for a cash part it does not have (SHX-010).
    #[error("A share exchange without cash paid takes no rate for it")]
    ShareExchangeRateWithoutCash,
    /// A share exchange names a rate for a value of the shares received it does not have
    /// (SHX-011).
    #[error("A share exchange without a value of the shares received takes no rate for it")]
    ShareExchangeRateWithoutValue,
    /// A share exchange with a cash part has no value of the shares received, given or
    /// recorded (SHX-011).
    #[error("A share exchange with cash paid needs the value of the shares received")]
    ShareExchangeValueMissing,
    /// A share exchange's cash paid converts to nothing (SHX-010).
    #[error("The cash paid converts to nothing in the account's currency")]
    ShareExchangeCashConvertsToNothing,
    /// A share exchange's value of the shares received converts to nothing (SHX-011).
    #[error("The value of the shares received converts to nothing in the account's currency")]
    ShareExchangeValueConvertsToNothing,
    /// A part of a share exchange is corrected alone (SHX-031).
    #[error("This transaction is part of a share exchange; correct the exchange")]
    PartOfShareExchange,
    /// No share exchange with the given id exists (SHX-040, SHX-050).
    #[error("Share exchange not found")]
    ShareExchangeNotFound,
    /// A spin-off's percentage not above 0, above 100 or with more than four decimals
    /// (SHX-010B).
    #[error("A spin-off's percentage is above 0, at most 100, with at most four decimals")]
    SpinOffPercentageOutOfRange,
    /// A spin-off given a cash part (SHX-010B).
    #[error("A spin-off has no cash part")]
    SpinOffWithCash,
    /// A spin-off given a quantity given up (SHX-010B).
    #[error("A spin-off gives up no shares")]
    SpinOffWithQuantityGiven,
    /// A spin-off's percentage given to an exchange that gives up shares (SHX-010B).
    #[error("Only a spin-off takes a percentage of the cost")]
    SpinOffPercentageWithoutSpinOff,
    /// A correction turning a spin-off into an exchange that gives up shares, or the reverse
    /// (SHX-030B).
    #[error("A spin-off stays a spin-off and an exchange an exchange")]
    ShareExchangeKindChanged,
    /// A Fraction of one share or more (FRA-010).
    #[error("A fraction is below one share")]
    FractionNotBelowOneShare,
    /// A Fraction corrected with fees or a rate other than one (FRA-030).
    #[error("A fraction is credited in the account's currency, with no fees")]
    FractionWithFeesOrRate,
    /// A Fraction recorded with its operation dated before it (FRA-024B).
    #[error("A fraction is paid on or after its operation's date")]
    FractionBeforeItsOperation,
    /// A Fraction given both an operation group and the operation it names (FRA-013A).
    #[error("A fraction names a group or its operation, not both")]
    FractionGroupAndOperation,
    /// The operation a Fraction names is no transaction (FRA-013A).
    #[error("The operation the fraction names is not found")]
    FractionOperationNotFound,
    /// The operation a Fraction names is a line of another account (FRA-013A).
    #[error("The operation the fraction names is in another account")]
    FractionOperationOfAnotherAccount,
    /// The operation a Fraction names is of another asset (FRA-013A).
    #[error("The operation the fraction names is of another asset")]
    FractionOperationOfAnotherAsset,
    /// The line a Fraction names is no split, free shares or share exchange's received side
    /// (FRA-013A).
    #[error("A fraction names a split, free shares or the shares a share exchange brought in")]
    FractionOperationOfAnotherType,
    /// No line carries the operation group any more (FRA-041).
    #[error("Operation group not found")]
    OperationGroupNotFound,
    /// No transaction with the given ID exists within this account.
    #[error("Transaction not found")]
    TransactionNotFound,
    /// Attempted cash debit (or chronological replay step) would drive the cash
    /// holding strictly negative (CSH-080).
    #[error("Insufficient cash: current balance {current_balance_micros} {currency}")]
    InsufficientCash {
        /// Cash holding's running balance at the point of rejection (micro-units, account currency).
        current_balance_micros: i64,
        /// ISO 4217 currency code of the offending account's cash holding.
        currency: String,
    },

    // --- Transaction-factory validation (TRX-020) ---
    /// Date string could not be parsed as YYYY-MM-DD.
    #[error("Invalid date format — expected YYYY-MM-DD")]
    InvalidDate,
    /// Transaction date is in the future.
    #[error("Transaction date cannot be in the future")]
    DateInFuture,
    /// Transaction date is before 1900-01-01.
    #[error("Transaction date cannot be before 1900-01-01")]
    DateTooOld,
    /// Quantity is zero or negative.
    #[error("Quantity must be strictly positive")]
    QuantityNotPositive,
    /// A quantity above what storage holds (TRX-020, TRX-024).
    #[error("Quantity is too large")]
    QuantityOutOfRange,
    /// Cash deposit/withdrawal amount was zero or negative (CSH-021/CSH-031).
    /// Cash-specific framing of the same TRX-020 constraint that surfaces as
    /// `QuantityNotPositive` for non-cash transactions; raised by the cash
    /// factories before the generic check so the FE sees the cash-specific code.
    #[error("Amount must be greater than 0")]
    AmountNotPositive,
    /// Unit price is negative.
    #[error("Unit price cannot be negative")]
    UnitPriceNegative,
    /// Fees amount is negative.
    #[error("Fees cannot be negative")]
    FeesNegative,
    /// Exchange rate is zero or negative.
    #[error("Exchange rate must be strictly positive")]
    ExchangeRateNotPositive,
    /// Total amount is zero or negative.
    #[error("Total amount must be strictly positive")]
    TotalAmountNotPositive,
    /// A user-entered all-in purchase total is lower than the fees it includes,
    /// which would make the securities part negative (TRX-060).
    #[error("Total amount must cover the fees")]
    TotalAmountBelowFees,
    /// The unit price derived from a user-entered all-in total exceeds the
    /// representable range (TRX-060, SEL-050).
    #[error("Derived unit price is out of range")]
    UnitPriceOutOfRange,
    /// A split factor is zero or negative (SPL-011).
    #[error("Split factor must be strictly positive")]
    SplitFactorNotPositive,
    /// A ×1 split is a no-op data-entry error (SPL-011).
    #[error("Split factor must differ from 1")]
    SplitFactorIsOne,
    /// The cash line cannot be split (SPL-012).
    #[error("Cash line cannot be split")]
    SplitOnCashAsset,
    /// A reverse split would floor the open position to zero (SPL-021).
    #[error("Split would collapse the position to zero")]
    SplitCollapsesPosition,

    // --- ManagementFee factory validation (FEE-021) ---
    /// The management fee percentage is zero or negative (FEE-021).
    #[error("Percentage must be strictly positive")]
    PercentageNotPositive,
    /// The management fee percentage exceeds 100% in micro-percent (FEE-021).
    #[error("Percentage cannot exceed 100%")]
    PercentageAboveHundred,
    /// Exactly one of percentage / resulting quantity must be provided when recording a
    /// one-off management fee (FEE-021).
    #[error("Provide exactly one of percentage or resulting quantity")]
    ManagementFeeAmountInvalid,
    /// The resulting quantity of a one-off management fee is negative (FEE-021).
    #[error("Resulting quantity cannot be negative")]
    ResultingQuantityNegative,
    /// The resulting quantity of a one-off management fee is not strictly below the
    /// quantity held as of the fee's date (FEE-028).
    #[error("Resulting quantity must be below the held quantity {held_quantity}")]
    ResultingQuantityNotBelowHeld {
        /// Quantity held as of the fee's date.
        #[serde(serialize_with = "crate::shared::domain::quantity::as_text")]
        #[specta(type = String)]
        held_quantity: i64,
    },

    // --- Interest validation (INT-021) ---
    /// Exactly one of percent / quantity must be provided when recording interest (INT-021).
    #[error("Provide exactly one of percentage or quantity")]
    InterestAmountInvalid,

    // --- FeeSchedule validation (FEE-032) ---
    /// The annual rate is zero or negative (FEE-032).
    #[error("Annual rate must be strictly positive")]
    RateNotPositive,
    /// The annual rate is at or above 100% (FEE-032).
    #[error("Annual rate must be below 100%")]
    RateAboveHundred,
    /// The schedule end_date is not strictly after start_date (FEE-032).
    #[error("End date must be after start date")]
    EndBeforeStart,
    /// A fee schedule for this (account, asset) pair already exists (FEE-031).
    #[error("A fee schedule for this account and asset already exists")]
    ScheduleAlreadyExists,
    /// No fee schedule found for the given (account, asset) pair (FEE-060).
    #[error("Fee schedule not found")]
    ScheduleNotFound,
    /// The % management-fee mechanism is disabled on this account (FEE-077).
    #[error("Management fees are disabled on this account")]
    ManagementFeesDisabled,

    // --- HoldingNote validation (HNO-011) ---
    /// The holding note text is empty after trimming (HNO-011).
    #[error("Note text cannot be empty")]
    NoteTextEmpty,
    /// The holding note text exceeds 500 characters (HNO-011).
    #[error("Note text cannot exceed 500 characters")]
    NoteTextTooLong,
    /// The alarm threshold price is zero or negative (HNO-011).
    #[error("Threshold price must be strictly positive")]
    ThresholdNotPositive,
    /// A direction without a threshold, or a threshold without a direction (HNO-011).
    #[error("Provide both the threshold price and the direction, or neither")]
    ThresholdIncomplete,
    /// A holding note cannot target the account's cash line (HNO-011).
    #[error("Cash line cannot carry a note")]
    NoteOnCashAsset,
    /// The (account, asset) pair has no transaction entry (HNO-011).
    #[error("Cannot note an asset the account never held")]
    NoteOnUnheldAsset,

    // --- Service-layer lookup / uniqueness / infrastructure ---
    /// No account exists with the requested ID.
    #[error("Account not found: {account_id}")]
    AccountNotFound {
        /// The ID the caller asked for.
        account_id: String,
    },
    /// Account name (case-insensitive) collides with an existing one of its profile (PFL-022).
    #[error("Account name already exists")]
    NameAlreadyExists,
    /// ACC-002A — an update gives another currency than the account's own, fixed once created.
    #[error("An account's currency cannot be changed")]
    CurrencyNotChangeable,
    /// PFL-020 — a profile's name is empty or whitespace-only.
    #[error("Profile name cannot be empty")]
    ProfileNameEmpty,
    /// PFL-020 / PFL-030 — another profile has this name (case-insensitive).
    #[error("Profile name already exists")]
    ProfileNameAlreadyExists,
    /// PFL-030 / PFL-031 / PFL-040 — no profile has this identifier.
    #[error("Profile not found: {profile_id}")]
    ProfileNotFound {
        /// The ID the caller asked for.
        profile_id: String,
    },
    /// PFL-040 — a profile that holds an account is not removed.
    #[error("The profile holds accounts")]
    ProfileNotEmpty,
    /// PFL-011 / PFL-040 — the default profile is never removed.
    #[error("The default profile cannot be removed")]
    DefaultProfileKept,
    /// PFL-033 — a transfer links two accounts of one profile.
    #[error("A transfer cannot link two profiles")]
    TransferAcrossProfiles,
    /// PFL-051A — an import goes into an account of the profile in use only.
    #[error("Account {account_id} is not in the profile in use")]
    AccountOutsideProfileInUse {
        /// The account the import named.
        account_id: String,
    },
    /// The application's own write (a generated fee deduction) was refused: the user's
    /// removal of the record outranks it (CFR-016). Never user-facing — the generation
    /// path treats it as a skipped period (FEE-047).
    #[error("The user's change outranks the application's write")]
    ApplicationWriteOutranked,
    /// Application-layer translation of any infrastructure failure from an
    /// account-side repository call. No `hint` payload on the wire; the full
    /// diagnostic chain is preserved server-side via `tracing::error!` at the
    /// translation site. FE shows the i18n key `error.DatabaseError`.
    #[error("An unexpected database error occurred")]
    DatabaseError,
}

impl From<crate::shared::domain::quantity::FigureTextError> for AccountError {
    /// TRX-024G — a text that is no quantity is refused by a window command.
    fn from(error: crate::shared::domain::quantity::FigureTextError) -> Self {
        use crate::shared::domain::quantity::FigureTextError;
        match error {
            FigureTextError::NotAFigure => Self::QuantityNotPositive,
            FigureTextError::TooLarge => Self::QuantityOutOfRange,
        }
    }
}

#[cfg(test)]
mod tests {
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
            to_value(AccountError::RateNotPositive).unwrap(),
            json!({ "code": "RateNotPositive" })
        );
        assert_eq!(
            to_value(AccountError::RateAboveHundred).unwrap(),
            json!({ "code": "RateAboveHundred" })
        );
        assert_eq!(
            to_value(AccountError::EndBeforeStart).unwrap(),
            json!({ "code": "EndBeforeStart" })
        );
        assert_eq!(
            to_value(AccountError::ScheduleAlreadyExists).unwrap(),
            json!({ "code": "ScheduleAlreadyExists" })
        );
        assert_eq!(
            to_value(AccountError::ScheduleNotFound).unwrap(),
            json!({ "code": "ScheduleNotFound" })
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
}
