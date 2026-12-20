use super::*;
use crate::shared::domain::quantity::from_surface;

fn make_transaction(
    quantity: i64,
    unit_price: i64,
    exchange_rate: i64,
    fees: i64,
    total_amount: i64,
) -> StdResult<Transaction, AccountError> {
    Transaction::new(
        "account-1".to_string(),
        "asset-1".to_string(),
        TransactionType::Purchase,
        "2020-01-01".to_string(),
        from_surface(quantity),
        unit_price,
        exchange_rate,
        fees,
        total_amount,
        None,
        None,
    )
}

// TRX-020 — a figure of money passing the largest amount is refused; one at the limit is
// recorded.
#[test]
fn a_figure_past_the_largest_amount_is_refused() {
    use crate::shared::domain::amount::LARGEST_AMOUNT;
    let micro = 1_000_000i64;
    let past = LARGEST_AMOUNT + 1;
    for (label, result) in [
        ("unit price", make_transaction(micro, past, micro, 0, micro)),
        (
            "exchange rate",
            make_transaction(micro, micro, past, 0, micro),
        ),
        ("fees", make_transaction(micro, micro, micro, past, micro)),
        ("total", make_transaction(micro, micro, micro, 0, past)),
    ] {
        assert!(
            matches!(result, Err(AccountError::AmountOutOfRange)),
            "{label}: {result:?}"
        );
    }
    assert!(make_transaction(micro, micro, micro, 0, LARGEST_AMOUNT).is_ok());
    // A dividend's amount in the asset's currency is a figure of its own.
    let dividend = Transaction::new_dividend(
        "account-1".to_string(),
        "asset-1".to_string(),
        "2020-01-01".to_string(),
        past,
        1,
        None,
    );
    assert!(
        matches!(dividend, Err(AccountError::AmountOutOfRange)),
        "{dividend:?}"
    );
    let transfer = Transaction::new_transfer_side(
        "account-1".to_string(),
        "asset-1".to_string(),
        TransactionType::TransferIn,
        "2020-01-01".to_string(),
        from_surface(micro),
        past,
        micro,
        None,
        "transfer-1".to_string(),
    );
    assert!(
        matches!(transfer, Err(AccountError::AmountOutOfRange)),
        "{transfer:?}"
    );

    // A dividend's amount is money: held to that limit however it is written, a
    // correction included.
    let corrected = Transaction::validate(
        &TransactionType::Dividend,
        "2020-01-01",
        past,
        micro,
        micro,
        0,
        micro,
    );
    assert!(
        matches!(corrected, Err(AccountError::AmountOutOfRange)),
        "{corrected:?}"
    );
    // A dividend total past i64 does not wrap into a figure that would pass.
    let huge = Transaction::new_dividend(
        "account-1".to_string(),
        "asset-1".to_string(),
        "2020-01-01".to_string(),
        LARGEST_AMOUNT,
        LARGEST_AMOUNT,
        None,
    );
    assert!(
        matches!(huge, Err(AccountError::AmountOutOfRange)),
        "{huge:?}"
    );
    // A transfer's unit price, its cost over a very small quantity, is held to it too.
    let tiny = Transaction::new_transfer_side(
        "account-1".to_string(),
        "asset-1".to_string(),
        TransactionType::TransferIn,
        "2020-01-01".to_string(),
        1,
        micro * 1_000_000_000,
        micro,
        None,
        "transfer-1".to_string(),
    );
    assert!(
        matches!(tiny, Err(AccountError::AmountOutOfRange)),
        "{tiny:?}"
    );
}

// TRX-020 — quantity must be > 0
#[test]
fn rejects_zero_quantity() {
    let micro = 1_000_000i64;
    let result = make_transaction(0, micro, micro, 0, 0);
    assert!(result.is_err());
}

// TRX-020 — unit_price can be 0 (gifted assets, OQ-1)
#[test]
fn accepts_zero_unit_price() {
    // qty=1_000_000 (1.0), price=0, rate=1_000_000, fees=1_000_000 (1.0), total=1_000_000
    // expected = (1_000_000 * 0 / 1_000_000) * 1_000_000 / 1_000_000 + 1_000_000 = 1_000_000 ✓
    let micro = 1_000_000i64;
    let result = make_transaction(micro, 0, micro, micro, micro);
    assert!(result.is_ok(), "got: {:?}", result.err());
}

// TRX-045 — an OpeningBalance may have total_amount = 0 (zero-cost position),
// on both the create (`new`) and edit (`with_id`) paths.
#[test]
fn new_allows_zero_total_amount_for_opening_balance() {
    let micro = 1_000_000i64;
    let result = Transaction::new(
        "account-1".to_string(),
        "asset-1".to_string(),
        TransactionType::OpeningBalance,
        "2020-01-01".to_string(),
        from_surface(micro), // quantity
        0,                   // unit_price
        micro,               // exchange_rate
        0,                   // fees
        0,                   // total_amount = 0 (zero-cost)
        None,
        None,
    );
    assert!(result.is_ok(), "got: {:?}", result.err());
}

#[test]
fn with_id_allows_zero_total_amount_for_opening_balance() {
    let micro = 1_000_000i64;
    let result = Transaction::with_id(
        "tx-1".to_string(),
        "account-1".to_string(),
        "asset-1".to_string(),
        TransactionType::OpeningBalance,
        "2020-01-01".to_string(),
        from_surface(micro),
        0,
        micro,
        0,
        0, // total_amount = 0 (zero-cost, edit path)
        None,
        None,
        "2020-01-01T00:00:00.000000Z".to_string(),
    );
    assert!(result.is_ok(), "got: {:?}", result.err());
}

// TRX-045 — the carve-out is OpeningBalance-only: a Purchase with total_amount 0
// is still rejected (buy/sell invariant untouched).
#[test]
fn new_still_rejects_zero_total_amount_for_purchase() {
    let micro = 1_000_000i64;
    let result = make_transaction(micro, 0, micro, 0, 0); // Purchase, total_amount = 0
    assert!(matches!(result, Err(AccountError::TotalAmountNotPositive)));
}

// TRX-020 — date before 1900-01-01 is rejected
#[test]
fn rejects_date_before_1900() {
    let micro = 1_000_000i64;
    let result = Transaction::new(
        "a".to_string(),
        "b".to_string(),
        TransactionType::Purchase,
        "1899-12-31".to_string(),
        from_surface(micro),
        micro,
        micro,
        0,
        micro,
        None,
        None,
    );
    assert!(result.is_err());
}

// TRX-020 — future date is rejected
#[test]
fn rejects_future_date() {
    let micro = 1_000_000i64;
    let result = Transaction::new(
        "a".to_string(),
        "b".to_string(),
        TransactionType::Purchase,
        "2099-01-01".to_string(),
        from_surface(micro),
        micro,
        micro,
        0,
        micro,
        None,
        None,
    );
    assert!(result.is_err());
}

// TRX-020 — exchange_rate must be strictly positive
#[test]
fn rejects_zero_exchange_rate() {
    let micro = 1_000_000i64;
    // total_amount=0 also fails (TRX-020) but exchange_rate=0 is caught first
    let result = make_transaction(micro, micro, 0, 0, 0);
    assert!(result.is_err());
}

// SEL-020 — fees cannot be negative
#[test]
fn rejects_negative_fees() {
    let micro = 1_000_000i64;
    let result = make_transaction(micro, micro, micro, -1, micro);
    assert!(result.is_err());
}

// TRX-042 — OpeningBalance round-trips through strum Display → from_str
#[test]
fn opening_balance_round_trips_through_strum() {
    use std::str::FromStr;
    let original = TransactionType::OpeningBalance;
    let as_str = original.to_string();
    let parsed = TransactionType::from_str(&as_str).expect("strum parse");
    assert_eq!(parsed, TransactionType::OpeningBalance);
}

// CSH-022 — Transaction::new_deposit sets the cash-specific defaults
// (price=1.0 micros, rate=1.0 micros, fees=0, total=amount, type=Deposit).
#[test]
fn new_deposit_sets_cash_defaults() {
    let tx = Transaction::new_deposit(
        "acc-1".to_string(),
        "asset-cash-USD".to_string(),
        "2020-01-01".to_string(),
        500_000_000,
        None,
    )
    .unwrap();
    assert_eq!(tx.transaction_type, TransactionType::Deposit);
    assert_eq!(tx.account_id, "acc-1");
    assert_eq!(tx.asset_id, "asset-cash-USD");
    assert_eq!(tx.quantity, 500_000_000);
    assert_eq!(tx.unit_price, 1_000_000);
    assert_eq!(tx.exchange_rate, 1_000_000);
    assert_eq!(tx.fees, 0);
    assert_eq!(tx.total_amount, 500_000_000);
    assert!(tx.realized_pnl.is_none());
}

// CSH-021 — zero amount surfaces the cash-specific `AmountNotPositive`
// (raised by `new_deposit`'s own check) before the generic
// `QuantityNotPositive` from `Transaction::new` could fire.
#[test]
fn new_deposit_rejects_zero_amount_as_amount_not_positive() {
    let err = Transaction::new_deposit(
        "acc-1".to_string(),
        "asset-cash-USD".to_string(),
        "2020-01-01".to_string(),
        0,
        None,
    )
    .unwrap_err();
    assert!(matches!(err, AccountError::AmountNotPositive));
}

// CSH-032 — Transaction::new_withdrawal sets the cash-specific defaults
// with TransactionType::Withdrawal. CSH-080 is enforced by the aggregate
// (Account::apply_withdrawal), not by this factory.
#[test]
fn new_withdrawal_sets_cash_defaults() {
    let tx = Transaction::new_withdrawal(
        "acc-1".to_string(),
        "asset-cash-USD".to_string(),
        "2020-01-01".to_string(),
        250_000_000,
        Some("ATM".to_string()),
    )
    .unwrap();
    assert_eq!(tx.transaction_type, TransactionType::Withdrawal);
    assert_eq!(tx.quantity, 250_000_000);
    assert_eq!(tx.unit_price, 1_000_000);
    assert_eq!(tx.exchange_rate, 1_000_000);
    assert_eq!(tx.fees, 0);
    assert_eq!(tx.total_amount, 250_000_000);
    assert_eq!(tx.note.as_deref(), Some("ATM"));
}

// TRX-020 propagates through new_withdrawal unchanged.
#[test]
fn new_withdrawal_propagates_date_validation() {
    let err = Transaction::new_withdrawal(
        "acc-1".to_string(),
        "asset-cash-USD".to_string(),
        "1899-12-31".to_string(),
        100,
        None,
    )
    .unwrap_err();
    assert!(matches!(err, AccountError::DateTooOld));
}

// -------------------------------------------------------------------------
// DIV-023 / DIV-024 — Transaction::new_dividend factory
// -------------------------------------------------------------------------

// DIV-023 — new_dividend sets transaction_type = Dividend, asset_id = paying
// asset (not cash asset), realized_pnl = None.
#[test]
fn new_dividend_sets_dividend_defaults() {
    let total_amount = 500_000_000i64; // 500.0 account-currency
    let exchange_rate = 1_000_000i64; // 1.0 (same currency)
    let tx = Transaction::new_dividend(
        "acc-1".to_string(),
        "asset-aapl".to_string(),
        "2024-06-15".to_string(),
        500_000_000, // amount_micros in asset currency
        exchange_rate,
        None,
    )
    .unwrap();
    assert_eq!(tx.transaction_type, TransactionType::Dividend);
    assert_eq!(tx.account_id, "acc-1");
    assert_eq!(tx.asset_id, "asset-aapl");
    assert_eq!(tx.exchange_rate, exchange_rate);
    assert_eq!(tx.total_amount, total_amount);
    assert_eq!(tx.fees, 0);
    assert!(
        tx.realized_pnl.is_none(),
        "dividend realized_pnl must be None"
    );
}

// DIV-022 — total_amount = amount_micros × exchange_rate / MICRO.
#[test]
fn new_dividend_converts_amount_at_exchange_rate() {
    // amount = 100 USD, rate = 0.9 EUR/USD → total = 90 EUR
    let amount_micros = 100_000_000i64; // 100.0 asset ccy
    let exchange_rate = 900_000i64; // 0.9 account ccy per asset ccy
    let tx = Transaction::new_dividend(
        "acc-1".to_string(),
        "asset-aapl".to_string(),
        "2024-06-15".to_string(),
        amount_micros,
        exchange_rate,
        None,
    )
    .unwrap();
    // total_amount = floor(100_000_000 × 900_000 / 1_000_000) = 90_000_000
    assert_eq!(tx.total_amount, 90_000_000);
}

// DIV-021 — amount_micros ≤ 0 is rejected as AmountNotPositive.
#[test]
fn new_dividend_rejects_zero_amount() {
    let err = Transaction::new_dividend(
        "acc-1".to_string(),
        "asset-aapl".to_string(),
        "2024-06-15".to_string(),
        0,
        1_000_000,
        None,
    )
    .unwrap_err();
    assert!(
        matches!(err, AccountError::AmountNotPositive),
        "expected AmountNotPositive, got: {err:?}"
    );
}

// DIV-021 — negative amount_micros is rejected as AmountNotPositive.
#[test]
fn new_dividend_rejects_negative_amount() {
    let err = Transaction::new_dividend(
        "acc-1".to_string(),
        "asset-aapl".to_string(),
        "2024-06-15".to_string(),
        -1_000_000,
        1_000_000,
        None,
    )
    .unwrap_err();
    assert!(
        matches!(err, AccountError::AmountNotPositive),
        "expected AmountNotPositive, got: {err:?}"
    );
}

// DIV-022 — exchange_rate ≤ 0 is rejected as ExchangeRateNotPositive.
#[test]
fn new_dividend_rejects_zero_exchange_rate() {
    let err = Transaction::new_dividend(
        "acc-1".to_string(),
        "asset-aapl".to_string(),
        "2024-06-15".to_string(),
        100_000_000,
        0,
        None,
    )
    .unwrap_err();
    assert!(
        matches!(err, AccountError::ExchangeRateNotPositive),
        "expected ExchangeRateNotPositive, got: {err:?}"
    );
}

// DIV-021 — future date is rejected.
#[test]
fn new_dividend_rejects_future_date() {
    let err = Transaction::new_dividend(
        "acc-1".to_string(),
        "asset-aapl".to_string(),
        "2099-01-01".to_string(),
        100_000_000,
        1_000_000,
        None,
    )
    .unwrap_err();
    assert!(
        matches!(err, AccountError::DateInFuture),
        "expected DateInFuture, got: {err:?}"
    );
}

// DIV-021 — date before 1900-01-01 is rejected as DateTooOld.
#[test]
fn new_dividend_rejects_date_too_old() {
    let err = Transaction::new_dividend(
        "acc-1".to_string(),
        "asset-aapl".to_string(),
        "1899-12-31".to_string(),
        100_000_000,
        1_000_000,
        None,
    )
    .unwrap_err();
    assert!(
        matches!(err, AccountError::DateTooOld),
        "expected DateTooOld, got: {err:?}"
    );
}

// DIV-021 — invalid date string is rejected as InvalidDate.
#[test]
fn new_dividend_rejects_invalid_date_string() {
    let err = Transaction::new_dividend(
        "acc-1".to_string(),
        "asset-aapl".to_string(),
        "not-a-date".to_string(),
        100_000_000,
        1_000_000,
        None,
    )
    .unwrap_err();
    assert!(
        matches!(err, AccountError::InvalidDate),
        "expected InvalidDate, got: {err:?}"
    );
}

// DIV-024 — new_dividend carries no realized_pnl (income, not capital gain).
#[test]
fn new_dividend_realized_pnl_is_none() {
    let tx = Transaction::new_dividend(
        "acc-1".to_string(),
        "asset-aapl".to_string(),
        "2024-06-15".to_string(),
        100_000_000,
        1_000_000,
        Some("Q2 dividend".to_string()),
    )
    .unwrap();
    assert!(tx.realized_pnl.is_none());
    assert_eq!(tx.note.as_deref(), Some("Q2 dividend"));
}

// -------------------------------------------------------------------------
// FSD-022/023 — Transaction::free_shares factory
// -------------------------------------------------------------------------

// FSD-022/023 — free_shares packs the contract convention exactly:
// transaction_type = FreeShares, unit_price = 0, exchange_rate = 1_000_000,
// fees = 0, total_amount = 0, realized_pnl = None; asset_id = distributing asset.
#[test]
fn free_shares_factory_packs_contract_convention() {
    // FSD-022 — Transaction::free_shares must exist and set the zero-cost convention.
    let tx = Transaction::free_shares(
        "acc-1".to_string(),
        "asset-xyz".to_string(),
        "2024-06-15".to_string(),
        from_surface(5_000_000), // 5 shares in micros
        None,
    )
    .unwrap();
    assert_eq!(
        tx.transaction_type,
        TransactionType::FreeShares,
        "transaction_type must be FreeShares"
    );
    assert_eq!(tx.account_id, "acc-1");
    assert_eq!(
        tx.asset_id, "asset-xyz",
        "asset_id must be the distributing asset"
    );
    assert_eq!(
        tx.quantity,
        crate::shared::domain::quantity::from_surface(5_000_000)
    );
    // FSD-023 — zero-cost convention: no money moves
    assert_eq!(
        tx.unit_price, 0,
        "unit_price must be 0 (no acquisition cost)"
    );
    assert_eq!(
        tx.exchange_rate, 1_000_000,
        "exchange_rate must be 1_000_000 (no FX leg)"
    );
    assert_eq!(tx.fees, 0, "fees must be 0");
    assert_eq!(
        tx.total_amount, 0,
        "total_amount must be 0 (no money moved)"
    );
    assert!(
        tx.realized_pnl.is_none(),
        "realized_pnl must be None (not a capital gain)"
    );
}

// FSD-022 — note is preserved on the returned transaction.
#[test]
fn free_shares_factory_preserves_note() {
    let tx = Transaction::free_shares(
        "acc-1".to_string(),
        "asset-xyz".to_string(),
        "2024-06-15".to_string(),
        from_surface(1_000_000),
        Some("Bonus issue 1:10".to_string()),
    )
    .unwrap();
    assert_eq!(tx.note.as_deref(), Some("Bonus issue 1:10"));
}

// FSD-021 — quantity ≤ 0 must be rejected as QuantityNotPositive.
#[test]
fn split_factory_rejects_non_positive_factor() {
    // SPL-011 — factor must be strictly positive
    for factor in [0, -5_000_000] {
        let err = Transaction::split(
            "acc-1".to_string(),
            "asset-xyz".to_string(),
            "2024-06-15".to_string(),
            factor,
            None,
        )
        .unwrap_err();
        assert!(
            matches!(err, AccountError::SplitFactorNotPositive),
            "expected SplitFactorNotPositive, got: {err:?}"
        );
    }
}

// SPL-011 — a split's factor past the largest amount is refused; the limit stands.
#[test]
fn split_factory_holds_the_factor_to_the_limit() {
    use crate::shared::domain::amount::LARGEST_AMOUNT;
    let split = |factor| {
        Transaction::split(
            "acc-1".to_string(),
            "asset-xyz".to_string(),
            "2024-06-15".to_string(),
            factor,
            None,
        )
    };
    let err = split(LARGEST_AMOUNT + 1).unwrap_err();
    assert!(matches!(err, AccountError::AmountOutOfRange), "{err:?}");
    assert!(split(LARGEST_AMOUNT).is_ok());
}

// SPL-011 — a ×1 split is a no-op data-entry error.
#[test]
fn split_factory_rejects_identity_factor() {
    let err = Transaction::split(
        "acc-1".to_string(),
        "asset-xyz".to_string(),
        "2024-06-15".to_string(),
        1_000_000,
        None,
    )
    .unwrap_err();
    assert!(
        matches!(err, AccountError::SplitFactorIsOne),
        "expected SplitFactorIsOne, got: {err:?}"
    );
}

// SPL-010 — the zero-money packing: factor in `split_factor`, no money fields.
#[test]
fn split_factory_keeps_factor_in_its_field_with_no_money() {
    let tx = Transaction::split(
        "acc-1".to_string(),
        "asset-xyz".to_string(),
        "2024-06-15".to_string(),
        20_000_000,
        None,
    )
    .unwrap();
    assert_eq!(tx.transaction_type, TransactionType::Split);
    assert_eq!(tx.quantity, 0);
    assert_eq!(tx.split_factor, Some(20_000_000));
    assert_eq!(tx.unit_price, 0);
    assert_eq!(tx.fees, 0);
    assert_eq!(tx.total_amount, 0);
    assert_eq!(tx.exchange_rate, 1_000_000);
}

#[test]
fn free_shares_factory_rejects_zero_quantity() {
    // FSD-021 — quantity must be strictly positive
    let err = Transaction::free_shares(
        "acc-1".to_string(),
        "asset-xyz".to_string(),
        "2024-06-15".to_string(),
        0,
        None,
    )
    .unwrap_err();
    assert!(
        matches!(err, AccountError::QuantityNotPositive),
        "expected QuantityNotPositive, got: {err:?}"
    );
}

// FSD-021 — future date is rejected as DateInFuture.
#[test]
fn free_shares_factory_rejects_future_date() {
    // FSD-021 — date bounds: not in future
    let err = Transaction::free_shares(
        "acc-1".to_string(),
        "asset-xyz".to_string(),
        "2099-01-01".to_string(),
        from_surface(1_000_000),
        None,
    )
    .unwrap_err();
    assert!(
        matches!(err, AccountError::DateInFuture),
        "expected DateInFuture, got: {err:?}"
    );
}

// FSD-021 — date before 1900-01-01 is rejected as DateTooOld.
#[test]
fn free_shares_factory_rejects_date_too_old() {
    // FSD-021 — date bounds: not older than lower bound
    let err = Transaction::free_shares(
        "acc-1".to_string(),
        "asset-xyz".to_string(),
        "1899-12-31".to_string(),
        from_surface(1_000_000),
        None,
    )
    .unwrap_err();
    assert!(
        matches!(err, AccountError::DateTooOld),
        "expected DateTooOld, got: {err:?}"
    );
}

// FSD-021 — malformed date string is rejected as InvalidDate.
#[test]
fn free_shares_factory_rejects_invalid_date_string() {
    // FSD-021 — date must be a well-formed ISO 8601 calendar date
    let err = Transaction::free_shares(
        "acc-1".to_string(),
        "asset-xyz".to_string(),
        "not-a-date".to_string(),
        from_surface(1_000_000),
        None,
    )
    .unwrap_err();
    assert!(
        matches!(err, AccountError::InvalidDate),
        "expected InvalidDate, got: {err:?}"
    );
}

// -------------------------------------------------------------------------
// TRX-024 — a surface's quantity past what storage holds saturates, and is refused.
#[test]
fn trx_024c_a_saturated_quantity_is_refused() {
    let refused = Transaction::new(
        "account".to_string(),
        "asset".to_string(),
        TransactionType::Purchase,
        "2024-01-01".to_string(),
        crate::shared::domain::quantity::from_surface(i64::MAX),
        1_000_000,
        1_000_000,
        0,
        1_000_000,
        None,
        None,
    );
    assert!(matches!(
        refused.expect_err("refused"),
        AccountError::QuantityOutOfRange
    ));

    // The limit itself is fine, one step past it is not.
    assert!(
        Transaction::ensure_quantity(crate::shared::domain::quantity::LARGEST_QUANTITY).is_ok()
    );
    assert!(matches!(
        Transaction::ensure_quantity(crate::shared::domain::quantity::LARGEST_QUANTITY + 1),
        Err(AccountError::QuantityOutOfRange)
    ));

    // Money on a deposit or a withdrawal reaches the same check (a dividend's amount is
    // money, TRX-020).
    for refused in [
        Transaction::new_deposit(
            "account".to_string(),
            "cash".to_string(),
            "2024-01-01".to_string(),
            crate::shared::domain::quantity::LARGEST_QUANTITY + 1,
            None,
        ),
        Transaction::new_withdrawal(
            "account".to_string(),
            "cash".to_string(),
            "2024-01-01".to_string(),
            crate::shared::domain::quantity::LARGEST_QUANTITY + 1,
            None,
        ),
    ] {
        assert!(matches!(
            refused.expect_err("refused"),
            AccountError::QuantityOutOfRange
        ));
    }

    // Every recording that carries a quantity refuses it the same way.
    let saturated = crate::shared::domain::quantity::from_surface(i64::MAX);
    let side = |transaction_type| {
        Transaction::new_transfer_side(
            "account".to_string(),
            "asset".to_string(),
            transaction_type,
            "2024-01-01".to_string(),
            saturated,
            1_000_000,
            1_000_000,
            None,
            "transfer".to_string(),
        )
    };
    for refused in [
        Transaction::free_shares(
            "account".to_string(),
            "asset".to_string(),
            "2024-01-01".to_string(),
            saturated,
            None,
        ),
        Transaction::interest(
            "account".to_string(),
            "asset".to_string(),
            "2024-01-01".to_string(),
            saturated,
            None,
        ),
        Transaction::write_off(
            "account".to_string(),
            "asset".to_string(),
            "2024-01-01".to_string(),
            saturated,
            WriteOffReason::Other,
            None,
        ),
        side(TransactionType::TransferOut),
    ] {
        assert!(matches!(
            refused.expect_err("refused"),
            AccountError::QuantityOutOfRange
        ));
    }
}

// TRX-024 — a surface reads a non-cash quantity in millionths, the rest in its own scale.
#[test]
fn trx_024b_what_a_surface_reads_as_a_quantity() {
    let on = |asset: &str, kind: TransactionType, quantity: i64| {
        Transaction::new(
            "account".to_string(),
            asset.to_string(),
            kind,
            "2024-01-01".to_string(),
            quantity,
            1_000_000,
            1_000_000,
            0,
            1_000_000,
            None,
            None,
        )
        .expect("valid")
    };
    let purchase = on("asset", TransactionType::Purchase, 123_456_789);
    assert_eq!(purchase.shown_quantity(), "1.23456789");
    assert_eq!(TransactionView::from(&purchase).quantity, "1.23456789");
    assert_eq!(
        purchase.stored_correction_quantity("1.23456789"),
        Ok(123_456_789)
    );

    let deposit = on("system-cash-eur", TransactionType::Deposit, 500_000_000);
    assert_eq!(deposit.shown_quantity(), "500");
    assert_eq!(deposit.stored_correction_quantity("500"), Ok(500_000_000));
    assert_eq!(
        deposit.stored_correction_quantity("0.0000001"),
        Err(FigureTextError::NotAFigure)
    );

    // A correction's figure on a split is its factor, on a dividend its amount.
    let mut split = purchase.clone();
    split.transaction_type = TransactionType::Split;
    assert_eq!(split.stored_correction_quantity("2"), Ok(2_000_000));
    let mut dividend = purchase.clone();
    dividend.transaction_type = TransactionType::Dividend;
    assert_eq!(dividend.stored_correction_quantity("2.5"), Ok(2_500_000));
}

// INT-021/024 — Transaction::interest factory
// -------------------------------------------------------------------------

// INT-024 — interest packs the zero-cost convention exactly:
// transaction_type = Interest, unit_price = 0, exchange_rate = 1_000_000,
// fees = 0, total_amount = 0, realized_pnl = None; asset_id = credited asset.
#[test]
fn interest_factory_packs_contract_convention() {
    let tx = Transaction::interest(
        "acc-1".to_string(),
        "asset-xyz".to_string(),
        "2024-06-15".to_string(),
        from_surface(5_000_000), // 5 units in micros
        None,
    )
    .unwrap();
    assert_eq!(
        tx.transaction_type,
        TransactionType::Interest,
        "transaction_type must be Interest"
    );
    assert_eq!(tx.account_id, "acc-1");
    assert_eq!(
        tx.asset_id, "asset-xyz",
        "asset_id must be the credited asset"
    );
    assert_eq!(
        tx.quantity,
        crate::shared::domain::quantity::from_surface(5_000_000)
    );
    // INT-024 — zero-cost convention: no money moves
    assert_eq!(
        tx.unit_price, 0,
        "unit_price must be 0 (no acquisition cost)"
    );
    assert_eq!(
        tx.exchange_rate, 1_000_000,
        "exchange_rate must be 1_000_000 (no FX leg)"
    );
    assert_eq!(tx.fees, 0, "fees must be 0");
    assert_eq!(
        tx.total_amount, 0,
        "total_amount must be 0 (no money moved)"
    );
    assert!(
        tx.realized_pnl.is_none(),
        "realized_pnl must be None (not a capital gain)"
    );
}

// INT-021 — quantity ≤ 0 must be rejected as QuantityNotPositive.
#[test]
fn interest_factory_rejects_zero_quantity() {
    let err = Transaction::interest(
        "acc-1".to_string(),
        "asset-xyz".to_string(),
        "2024-06-15".to_string(),
        0,
        None,
    )
    .unwrap_err();
    assert!(
        matches!(err, AccountError::QuantityNotPositive),
        "expected QuantityNotPositive, got: {err:?}"
    );
}

// INT-021 — future date is rejected as DateInFuture.
#[test]
fn interest_factory_rejects_future_date() {
    let err = Transaction::interest(
        "acc-1".to_string(),
        "asset-xyz".to_string(),
        "2099-01-01".to_string(),
        from_surface(1_000_000),
        None,
    )
    .unwrap_err();
    assert!(
        matches!(err, AccountError::DateInFuture),
        "expected DateInFuture, got: {err:?}"
    );
}

// INT-040 — interest_with_id preserves the caller-supplied identity while
// applying the same zero-cost packing and INT-021 validation.
#[test]
fn interest_with_id_preserves_identity() {
    let tx = Transaction::interest_with_id(
        "tx-1".to_string(),
        "acc-1".to_string(),
        "asset-xyz".to_string(),
        "2024-06-15".to_string(),
        from_surface(2_000_000),
        Some("2024 rate".to_string()),
        "2024-06-15T00:00:00.000001Z".to_string(),
    )
    .unwrap();
    assert_eq!(tx.id, "tx-1");
    assert_eq!(tx.created_at, "2024-06-15T00:00:00.000001Z");
    assert_eq!(tx.transaction_type, TransactionType::Interest);
    assert_eq!(tx.total_amount, 0, "total_amount must remain 0 (INT-024)");
}

// INT-024 — Interest round-trips through strum Display → from_str
// (the variant must be persisted as TEXT and deserialized back without error).
#[test]
fn interest_variant_round_trips_through_strum() {
    use std::str::FromStr;
    let original = TransactionType::Interest;
    let as_str = original.to_string();
    let parsed = TransactionType::from_str(&as_str).expect("strum parse must succeed");
    assert_eq!(
        parsed,
        TransactionType::Interest,
        "Interest must round-trip through strum"
    );
}

// FSD-022 — FreeShares round-trips through strum Display → from_str
// (the variant must be persisted as TEXT and deserialized back without error).
#[test]
fn free_shares_variant_round_trips_through_strum() {
    // FSD-022 — strum serialization must handle FreeShares without error
    use std::str::FromStr;
    let original = TransactionType::FreeShares;
    let as_str = original.to_string();
    let parsed = TransactionType::from_str(&as_str).expect("strum parse must succeed");
    assert_eq!(
        parsed,
        TransactionType::FreeShares,
        "FreeShares must round-trip through strum"
    );
}

// TRX-020 — the first of January 1900 is the oldest date accepted.
#[test]
fn the_first_of_january_1900_is_the_oldest_date_accepted() {
    assert!(Transaction::validate_date("1900-01-01").is_ok());
    assert!(matches!(
        Transaction::validate_date("1899-12-31"),
        Err(AccountError::DateTooOld)
    ));
}

// SPL-010 / DIV-023 (#577) — a split and a dividend hold their figure in its own field,
// and surfaces still show it as the quantity.
#[test]
fn spl_010_div_023_the_figure_is_in_its_field_and_shown_as_the_quantity() {
    let split = Transaction::split(
        "a".to_string(),
        "b".to_string(),
        "2024-01-01".to_string(),
        20_000_000,
        None,
    )
    .expect("a split");
    assert_eq!(
        (split.quantity, split.split_factor, split.factor()),
        (0, Some(20_000_000), 20_000_000)
    );
    assert_eq!(TransactionView::from(&split).quantity, "20");

    let dividend = Transaction::new_dividend(
        "a".to_string(),
        "b".to_string(),
        "2024-01-01".to_string(),
        5_000_000,
        1_000_000,
        None,
    )
    .expect("a dividend");
    assert_eq!(
        (dividend.quantity, dividend.dividend_amount),
        (0, Some(5_000_000))
    );
    assert_eq!(TransactionView::from(&dividend).quantity, "5");
}
