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
    /// threshold, or a figure the replay computes from them passes a trillion (TRX-020,
    /// HNO-011).
    #[error("An amount is larger than a trillion")]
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
    /// FSD-011 / FSD-040 — free shares are dated where nothing of their asset was held just
    /// before them.
    #[error("The asset was not held just before these free shares")]
    FreeSharesNotHeld,
    /// ROC-011 / ROC-031 — a return of capital is dated, or would be left dated, before the
    /// account first held its asset.
    #[error("A return of capital of this asset would be dated before the asset was first held")]
    ReturnOfCapitalBeforeHolding,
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
    /// A transaction between two currencies has no rate given (TRX-014).
    #[error("A transaction from {from_currency} to {to_currency} needs its exchange rate")]
    ExchangeRateMissing {
        /// The asset's currency.
        from_currency: String,
        /// The account's currency.
        to_currency: String,
    },
    /// A transaction whose asset and account share a currency names a rate other than one
    /// (TRX-015, DIV-022A).
    #[error("A transaction in the account's own currency takes a rate of one")]
    ExchangeRateNotOne,
    /// What an asset paid does not say which of two currencies it is in (DIV-029, ROC-010).
    #[error("An amount paid is in {asset_currency} or in {account_currency}: say which")]
    PaymentCurrencyMissing {
        /// The asset's currency.
        asset_currency: String,
        /// The account's currency.
        account_currency: String,
    },
    /// What an asset paid is said in a currency neither the asset's nor the account's
    /// (DIV-029, ROC-010).
    #[error("An amount paid is in {asset_currency} or in {account_currency}, no other currency")]
    PaymentCurrencyNeither {
        /// The asset's currency.
        asset_currency: String,
        /// The account's currency.
        account_currency: String,
    },
    /// What an asset paid is in the account's currency and comes with a rate (DIV-029,
    /// ROC-010).
    #[error("An amount paid in the account's currency takes no exchange rate")]
    PaymentTakesNoRate,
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

    // --- Reported splits marked as handled (MKT-237) ---
    /// The split to mark is not unrecorded in the account (MKT-237).
    #[error("This split is not unrecorded in the account")]
    SplitNotUnrecorded,
    /// The split to restore is not marked as handled in the account (MKT-237).
    #[error("This split is not marked as handled in the account")]
    SplitNotMarked,

    // --- Service-layer lookup / uniqueness / infrastructure ---
    /// No account exists with the requested ID.
    #[error("Account not found: {account_id}")]
    AccountNotFound {
        /// The ID the caller asked for.
        account_id: String,
    },
    /// ACC-061 / ACC-061A / ACC-061B — a write in an archived account, or one that would reach
    /// it through a transfer.
    #[error("Account {account_id} is archived")]
    ArchivedAccount {
        /// The archived account.
        account_id: String,
        /// Its name.
        account_name: String,
        /// The end of the transfer it is at; none when the write is in the account alone.
        transfer_end: Option<super::domain::TransferEnd>,
    },
    /// ACC-060 — an account that still holds an asset or cash is not archived.
    #[error("The account still holds an asset or cash")]
    AccountNotEmpty,
    /// ACC-064 — an archived account of the profile has this name (case-insensitive).
    #[error("An archived account has this name")]
    NameOfArchivedAccount,
    /// Account name (case-insensitive) collides with an existing one of its profile (PFL-022).
    #[error("Account name already exists")]
    NameAlreadyExists,
    /// ACC-002A — an update gives another currency than the account's own, fixed once created.
    #[error("An account's currency cannot be changed")]
    CurrencyNotChangeable,
    /// PFL-021 — no profile has this identifier.
    #[error("Profile not found: {profile_id}")]
    ProfileNotFound {
        /// The ID the caller asked for.
        profile_id: String,
    },
    /// PFL-033 — a transfer links two accounts of one profile.
    #[error("A transfer cannot link two profiles")]
    TransferAcrossProfiles,
    /// Application-layer translation of any infrastructure failure from an
    /// account-side repository call. No `hint` payload on the wire; the full
    /// diagnostic chain is preserved server-side via `tracing::error!` at the
    /// translation site. FE shows the i18n key `error.DatabaseError`.
    #[error("An unexpected database error occurred")]
    DatabaseError,
}

impl AccountError {
    /// Whether the refusal comes from what a recording changes, not from a read that failed.
    pub(crate) fn blames_a_recording(&self) -> bool {
        !matches!(self, Self::DatabaseError | Self::AccountNotFound { .. })
    }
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

/// Converts the `anyhow::Error` returned by the buy/sell/correct/cancel
/// aggregate methods into the typed `AccountError` it boxes. Errors that don't
/// downcast to `AccountError` are logged and surfaced as
/// `AccountError::DatabaseError`, as a failed load or save is.
pub(super) fn to_holding_tx_error(e: anyhow::Error) -> AccountError {
    match e.downcast::<AccountError>() {
        Ok(err) => err,
        Err(e) => {
            tracing::error!(target: crate::core::logger::BACKEND, err = ?e, "unexpected error in an account aggregate method");
            AccountError::DatabaseError
        }
    }
}

#[cfg(test)]
#[path = "error_tests.rs"]
mod tests;
