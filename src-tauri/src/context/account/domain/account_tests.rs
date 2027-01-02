use super::*;
use crate::context::account::domain::{entered, entered_the_day_before};
use crate::context::account::domain::{PaidIn, PaymentTerms};
use crate::shared::domain::iso_date::day;
use crate::shared::domain::quantity::from_surface;

fn micro(v: i64) -> i64 {
    v * 1_000_000
}

fn base_account() -> Account {
    Account::restore_with_positions(
        "acc-1".to_string(),
        "Test".to_string(),
        String::new(),
        "EUR".to_string(),
        true,
        Vec::new(),
        Vec::new(),
    )
}

/// Returns a base account pre-seeded with a large cash balance so existing buy/sell
/// tests don't trip CSH-041 (Insufficient cash on Purchase).
fn cash_seeded_account() -> Account {
    let mut acc = base_account();
    acc.record_deposit(entered("2020-01-01"), 1_000_000_000_000, None)
        .unwrap();
    // Drain pending_changes so tests that count emitted changes start clean.
    acc.pending_changes.clear();
    acc
}

// R1 — trim at creation
#[test]
fn new_trims_leading_trailing_spaces() {
    let account = Account::new(
        "  My Account  ".to_string(),
        String::new(),
        "EUR".to_string(),
        false,
    )
    .unwrap();
    assert_eq!(account.name, "My Account");
}

// R1, R2 — spaces-only name is invalid after trim
#[test]
fn new_rejects_whitespace_only_name() {
    let result = Account::new("   ".to_string(), String::new(), "EUR".to_string(), false);
    assert!(result.is_err());
}

// currency — invalid ISO code rejected
#[test]
fn new_rejects_invalid_currency() {
    let result = Account::new(
        "My Account".to_string(),
        String::new(),
        "INVALID".to_string(),
        false,
    );
    assert!(result.is_err());
}

// R1, R2 — with_id trims and validates
#[test]
fn with_id_trims_name() {
    let account = Account::with_id(
        "some-id".to_string(),
        "  Trimmed  ".to_string(),
        String::new(),
        "USD".to_string(),
        false,
    )
    .unwrap();
    assert_eq!(account.name, "Trimmed");
}

// ACC-026 — bank name is trimmed by both validating factories; empty stays empty
#[test]
fn new_and_with_id_trim_bank_name() {
    let created = Account::new(
        "My Account".to_string(),
        "  Maple Bank  ".to_string(),
        "EUR".to_string(),
        false,
    )
    .unwrap();
    assert_eq!(created.bank_name, "Maple Bank");

    let updated = Account::with_id(
        "some-id".to_string(),
        "My Account".to_string(),
        "   ".to_string(),
        "EUR".to_string(),
        false,
    )
    .unwrap();
    assert_eq!(updated.bank_name, "");
}

// FEE-075 — the creation flag is carried as-is; the "new accounts default to
// disabled" rule is enforced by the creation DTO/form default upstream.
#[test]
fn new_account_carries_management_fees_flag() {
    let disabled =
        Account::new("Fresh".to_string(), String::new(), "EUR".to_string(), false).unwrap();
    assert!(!disabled.management_fees_enabled);

    let enabled =
        Account::new("Funds".to_string(), String::new(), "EUR".to_string(), true).unwrap();
    assert!(enabled.management_fees_enabled);
}

// FEE-077 — the guard passes when enabled and rejects when disabled
#[test]
fn ensure_management_fees_enabled_guards_the_flag() {
    let enabled = Account::with_id(
        "id-1".to_string(),
        "Enabled".to_string(),
        String::new(),
        "EUR".to_string(),
        true,
    )
    .unwrap();
    assert!(enabled.ensure_management_fees_enabled().is_ok());

    let disabled = Account::with_id(
        "id-2".to_string(),
        "Disabled".to_string(),
        String::new(),
        "EUR".to_string(),
        false,
    )
    .unwrap();
    assert!(matches!(
        disabled.ensure_management_fees_enabled().unwrap_err(),
        AccountError::ManagementFeesDisabled
    ));
}

// R1, R2 — with_id rejects empty name after trim
#[test]
fn with_id_rejects_empty_name_after_trim() {
    let result = Account::with_id(
        "some-id".to_string(),
        "  ".to_string(),
        String::new(),
        "EUR".to_string(),
        false,
    );
    assert!(result.is_err());
}

// TRX-026 / TRX-030 — buy_holding updates VWAP correctly (2 purchases)
#[test]
fn buy_holding_updates_vwap() {
    let mut acc = cash_seeded_account();
    // Buy 2 units @ 100.00 → total = 200.00
    acc.buy_holding(TradeOp {
        asset_id: "asset-1".to_string(),
        date: entered("2024-01-01"),
        quantity: from_surface(micro(2)),
        unit_price: micro(100),
        exchange_rate: micro(1),
        fees: 0,
        total_amount: None,
        note: None,
    })
    .unwrap();
    // Buy 2 units @ 200.00 → total = 400.00; VWAP = 600/4 = 150.00
    acc.buy_holding(TradeOp {
        asset_id: "asset-1".to_string(),
        date: entered("2024-02-01"),
        quantity: from_surface(micro(2)),
        unit_price: micro(200),
        exchange_rate: micro(1),
        fees: 0,
        total_amount: None,
        note: None,
    })
    .unwrap();

    let h = acc
        .holdings
        .iter()
        .find(|h| h.asset_id == "asset-1")
        .unwrap();
    assert_eq!(
        h.quantity,
        crate::shared::domain::quantity::from_surface(micro(4))
    );
    assert_eq!(h.average_price, micro(150));
}

// CSH-062 — a purchase or a sale of the account's cash line is rejected, and
// nothing is recorded
#[test]
fn buy_and_sell_holding_reject_the_cash_line() {
    let mut acc = cash_seeded_account();
    let cash = crate::core::cash::system_cash_asset_id(&acc.currency);
    let before = acc.transactions.len();

    let bought = acc
        .buy_holding(TradeOp {
            asset_id: cash.clone(),
            date: entered("2024-01-01"),
            quantity: micro(1),
            unit_price: micro(1),
            exchange_rate: micro(1),
            fees: 0,
            total_amount: None,
            note: None,
        })
        .unwrap_err();
    let sold = acc
        .sell_holding(TradeOp {
            asset_id: cash,
            date: entered("2024-01-01"),
            quantity: micro(1),
            unit_price: micro(1),
            exchange_rate: micro(1),
            fees: 0,
            total_amount: None,
            note: None,
        })
        .unwrap_err();

    for err in [bought, sold] {
        assert!(
            matches!(
                err.downcast_ref::<AccountError>(),
                Some(AccountError::TradeOnCashAsset)
            ),
            "expected TradeOnCashAsset, got: {err}"
        );
    }
    assert_eq!(acc.transactions.len(), before);
}

/// An account whose withdrawal (2500) exceeds its deposit (1000): a sale brought the
/// rest in. Cash stands at 500. Returns the account, the deposit and the withdrawal.
fn account_withdrawing_sale_proceeds() -> (Account, Transaction, Transaction) {
    let mut acc = base_account();
    let deposit = acc
        .record_deposit(entered("2024-01-01"), micro(1000), None)
        .unwrap();
    acc.buy_holding(TradeOp {
        asset_id: "asset-1".to_string(),
        date: entered("2024-01-02"),
        quantity: from_surface(micro(10)),
        unit_price: micro(100),
        exchange_rate: micro(1),
        fees: 0,
        total_amount: None,
        note: None,
    })
    .unwrap();
    acc.sell_holding(TradeOp {
        asset_id: "asset-1".to_string(),
        date: entered("2024-01-03"),
        quantity: from_surface(micro(10)),
        unit_price: micro(300),
        exchange_rate: micro(1),
        fees: 0,
        total_amount: None,
        note: None,
    })
    .unwrap();
    let withdrawal = acc
        .record_withdrawal(entered("2024-01-04"), micro(2500), None)
        .unwrap();
    (acc, deposit, withdrawal)
}

// CSH-023 — a corrected deposit is judged on every transaction that moves cash: the
// withdrawal exceeds the deposits, a sale paid for it, and the correction is accepted
#[test]
fn correcting_a_deposit_counts_the_cash_a_sale_brought_in() {
    let (mut acc, deposit, _) = account_withdrawing_sale_proceeds();

    acc.correct_transaction(
        &deposit.id,
        CorrectionTerms {
            date: entered("2024-01-01"),
            quantity: micro(1200),
            unit_price: micro(1),
            exchange_rate: micro(1),
            fees: 0,
            total_amount: None,
            note: None,
        },
    )
    .expect("the balance never goes below zero");

    assert_eq!(acc.holding_quantity(&acc.cash_asset_id()), micro(700));
}

// CSH-033 — a corrected withdrawal is judged the same way, and still refused when the
// whole balance cannot pay for it (CSH-080)
#[test]
fn correcting_a_withdrawal_counts_the_cash_a_sale_brought_in() {
    let (mut acc, _, withdrawal) = account_withdrawing_sale_proceeds();
    let mut correct = |amount: i64| {
        acc.correct_transaction(
            &withdrawal.id,
            CorrectionTerms {
                date: entered("2024-01-04"),
                quantity: amount,
                unit_price: micro(1),
                exchange_rate: micro(1),
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .map(|tx| tx.total_amount)
    };

    assert_eq!(
        correct(micro(3000)).expect("3000 is in the account"),
        micro(3000)
    );
    let refused = correct(micro(3001)).unwrap_err();
    assert!(
        matches!(
            refused.downcast_ref::<AccountError>(),
            Some(AccountError::InsufficientCash { current_balance_micros, .. })
                if *current_balance_micros == micro(3000)
        ),
        "expected InsufficientCash at 3000, got: {refused}"
    );
    assert_eq!(acc.holding_quantity(&acc.cash_asset_id()), 0);
}

// SEL-012 — sell_holding on a zero-qty position is rejected
#[test]
fn sell_holding_rejects_closed_position() {
    let mut acc = cash_seeded_account();
    let err = acc
        .sell_holding(TradeOp {
            asset_id: "asset-1".to_string(),
            date: entered("2024-01-01"),
            quantity: from_surface(micro(1)),
            unit_price: micro(100),
            exchange_rate: micro(1),
            fees: 0,
            total_amount: None,
            note: None,
        })
        .unwrap_err();
    assert!(
        err.downcast_ref::<AccountError>()
            .map(|e| matches!(e, AccountError::ClosedPosition))
            .unwrap_or(false),
        "expected ClosedPosition, got: {err}"
    );
}

// SEL-021 — sell_holding rejects quantity exceeding available
#[test]
fn sell_holding_rejects_oversell() {
    let mut acc = cash_seeded_account();
    acc.buy_holding(TradeOp {
        asset_id: "asset-1".to_string(),
        date: entered("2024-01-01"),
        quantity: from_surface(micro(1)),
        unit_price: micro(100),
        exchange_rate: micro(1),
        fees: 0,
        total_amount: None,
        note: None,
    })
    .unwrap();
    let err = acc
        .sell_holding(TradeOp {
            asset_id: "asset-1".to_string(),
            date: entered("2024-06-01"),
            quantity: from_surface(micro(2)),
            unit_price: micro(100),
            exchange_rate: micro(1),
            fees: 0,
            total_amount: None,
            note: None,
        })
        .unwrap_err();
    assert!(
        err.downcast_ref::<AccountError>()
            .map(|e| matches!(e, AccountError::Oversell { .. }))
            .unwrap_or(false),
        "expected Oversell, got: {err}"
    );
}

// SEL-024 — sell_holding computes P&L: sell 1 unit @ 150 after buying @ 100 → P&L = +50
#[test]
fn sell_holding_computes_realized_pnl() {
    let mut acc = cash_seeded_account();
    acc.buy_holding(TradeOp {
        asset_id: "asset-1".to_string(),
        date: entered("2024-01-01"),
        quantity: from_surface(micro(1)),
        unit_price: micro(100),
        exchange_rate: micro(1),
        fees: 0,
        total_amount: None,
        note: None,
    })
    .unwrap();
    let tx = acc
        .sell_holding(TradeOp {
            asset_id: "asset-1".to_string(),
            date: entered("2024-06-01"),
            quantity: from_surface(micro(1)),
            unit_price: micro(150),
            exchange_rate: micro(1),
            fees: 0,
            total_amount: None,
            note: None,
        })
        .unwrap();
    assert_eq!(tx.realized_pnl, Some(micro(50)));
}

// TRX-060 — the typed total is stored verbatim even when quantity × derived
// unit price would not round-trip to it under the TRX-026 formula
#[test]
fn buy_holding_with_total_stores_typed_total_exactly() {
    let mut acc = cash_seeded_account();
    let typed_total = 1_000_000_001; // 1000.000001 in account currency
    let tx = acc
        .buy_holding(TradeOp {
            asset_id: "asset-1".to_string(),
            date: entered("2024-01-01"),
            quantity: from_surface(micro(3)),
            unit_price: 0,
            exchange_rate: micro(1),
            fees: 0,
            total_amount: Some(typed_total),
            note: None,
        })
        .unwrap();
    assert_eq!(tx.total_amount, typed_total);
    assert_eq!(tx.unit_price, 333_333_334);
    // The TRX-026 formula applied to the stored decomposition yields
    // 1_000_000_002 — proof the stored total is the typed one, not recomputed.
}

// TRX-060 — fees are deducted before derivation; the stored total keeps them
#[test]
fn buy_holding_with_total_deducts_fees_before_deriving_unit_price() {
    let mut acc = cash_seeded_account();
    let tx = acc
        .buy_holding(TradeOp {
            asset_id: "asset-1".to_string(),
            date: entered("2024-01-01"),
            quantity: from_surface(micro(2)),
            unit_price: 0,
            exchange_rate: micro(1),
            fees: micro(10),
            total_amount: Some(micro(210)),
            note: None,
        })
        .unwrap();
    assert_eq!(tx.unit_price, micro(100));
    assert_eq!(tx.total_amount, micro(210));
    let holding = acc
        .holdings
        .iter()
        .find(|holding| holding.asset_id == "asset-1")
        .unwrap();
    assert_eq!(holding.average_price, micro(105));
}

// SEL-050 — fees are added back before derivation; the stored total is net of them
#[test]
fn sell_holding_with_total_adds_fees_before_deriving_unit_price() {
    let mut acc = cash_seeded_account();
    acc.buy_holding(TradeOp {
        asset_id: "asset-1".to_string(),
        date: entered("2024-01-01"),
        quantity: from_surface(micro(2)),
        unit_price: micro(100),
        exchange_rate: micro(1),
        fees: 0,
        total_amount: None,
        note: None,
    })
    .unwrap();
    let tx = acc
        .sell_holding(TradeOp {
            asset_id: "asset-1".to_string(),
            date: entered("2024-06-01"),
            quantity: from_surface(micro(1)),
            unit_price: 0,
            exchange_rate: micro(1),
            fees: micro(10),
            total_amount: Some(micro(140)),
            note: None,
        })
        .unwrap();
    assert_eq!(tx.unit_price, micro(150));
    assert_eq!(tx.total_amount, micro(140));
    // SEL-024 consumes the stored total: 140 − VWAP cost basis 100 = +40
    assert_eq!(tx.realized_pnl, Some(micro(40)));
}

// TRX-020 — a converted cost and a realized P&L past i64 are held at its end, never
// wrapped into a figure that would pass the limit.
#[test]
fn a_converted_cost_and_a_realized_pnl_never_wrap() {
    let units = 2 * crate::shared::domain::quantity::QUANTITY_UNIT as i64;
    assert_eq!(converted_cost(i64::MAX, 2_000_000), i64::MAX);
    assert_eq!(
        Account::compute_realized_pnl(i64::MIN + 1, i64::MAX, units),
        i64::MIN
    );
}

// TRX-020 / TRX-060 — a unit price a small quantity gives a typed total, past what every
// computer reads, is refused as the price it is; a purchase total past i64 does not wrap
// into a figure that would pass.
#[test]
fn a_derived_price_or_total_past_the_limit_is_refused_not_wrapped() {
    use crate::shared::domain::amount::LARGEST_AMOUNT;
    // A million in total over half a millionth of a unit: a price of 2·10¹² units, which
    // fits an i64 but passes the limit.
    let err =
        Account::derive_unit_price_from_total(micro(1_000_000) as i128, 50, micro(1)).unwrap_err();
    assert!(matches!(err, AccountError::UnitPriceOutOfRange), "{err:?}");
    let total = Account::compute_purchase_total(
        from_surface(micro(1_000_000_000)),
        LARGEST_AMOUNT,
        LARGEST_AMOUNT,
        0,
    );
    assert!(total > LARGEST_AMOUNT, "saturated, not wrapped: {total}");
}

// TRX-020 — an opening balance's unit price and a corrected dividend's total, past
// i64, are held at its end and so refused, never wrapped into a figure that would pass.
#[test]
fn an_opening_balance_price_and_a_dividend_total_never_wrap() {
    use crate::shared::domain::amount::LARGEST_AMOUNT;
    let (unit_price, _) =
        Account::derive_opening_balance_from_total(LARGEST_AMOUNT, 1).expect("derived");
    assert!(
        unit_price > LARGEST_AMOUNT,
        "saturated, not wrapped: {unit_price}"
    );
    let paid_in = crate::context::account::PaidIn::new("USD", LARGEST_AMOUNT);
    let date = entered("2024-01-01");
    let terms = crate::context::account::PaymentTerms::new(date, LARGEST_AMOUNT, paid_in, None);
    let total = terms.amount_credited();
    assert!(total > LARGEST_AMOUNT, "saturated, not wrapped: {total}");
}

// TRX-020 — the opening balance draft refuses a unit price past the limit, as
// recording it would.
#[test]
fn the_opening_balance_draft_refuses_a_price_past_the_limit() {
    let err = Account::preview_opening_balance(
        "asset-1",
        entered("2024-01-01"),
        1,
        crate::shared::domain::amount::LARGEST_AMOUNT,
        1_000_000,
    )
    .unwrap_err();
    assert!(matches!(err, AccountError::AmountOutOfRange), "{err:?}");
}

// TRX-060 / SEL-050 — an exact .5 fraction rounds up
#[test]
fn derive_unit_price_from_total_rounds_half_up() {
    let derived =
        Account::derive_unit_price_from_total(3, from_surface(micro(2)), micro(1)).unwrap();
    assert_eq!(derived, 2);
}

// TRX-060 — a zero typed total is rejected
#[test]
fn buy_holding_with_total_rejects_non_positive_total() {
    let mut acc = cash_seeded_account();
    let err = acc
        .buy_holding(TradeOp {
            asset_id: "asset-1".to_string(),
            date: entered("2024-01-01"),
            quantity: from_surface(micro(1)),
            unit_price: 0,
            exchange_rate: micro(1),
            fees: 0,
            total_amount: Some(0),
            note: None,
        })
        .unwrap_err();
    assert!(
        err.downcast_ref::<AccountError>()
            .map(|e| matches!(e, AccountError::TotalAmountNotPositive))
            .unwrap_or(false),
        "expected TotalAmountNotPositive, got: {err}"
    );
}

// TRX-060 — a typed total below the fees would make the securities part negative
#[test]
fn buy_holding_with_total_rejects_total_below_fees() {
    let mut acc = cash_seeded_account();
    let err = acc
        .buy_holding(TradeOp {
            asset_id: "asset-1".to_string(),
            date: entered("2024-01-01"),
            quantity: from_surface(micro(1)),
            unit_price: 0,
            exchange_rate: micro(1),
            fees: micro(10),
            total_amount: Some(micro(5)),
            note: None,
        })
        .unwrap_err();
    assert!(
        err.downcast_ref::<AccountError>()
            .map(|e| matches!(e, AccountError::TotalAmountBelowFees))
            .unwrap_or(false),
        "expected TotalAmountBelowFees, got: {err}"
    );
}

// SEL-050 — a negative typed total is rejected
#[test]
fn sell_holding_with_total_rejects_non_positive_total() {
    let mut acc = cash_seeded_account();
    acc.buy_holding(TradeOp {
        asset_id: "asset-1".to_string(),
        date: entered("2024-01-01"),
        quantity: from_surface(micro(1)),
        unit_price: micro(100),
        exchange_rate: micro(1),
        fees: 0,
        total_amount: None,
        note: None,
    })
    .unwrap();
    let err = acc
        .sell_holding(TradeOp {
            asset_id: "asset-1".to_string(),
            date: entered("2024-06-01"),
            quantity: from_surface(micro(1)),
            unit_price: 0,
            exchange_rate: micro(1),
            fees: 0,
            total_amount: Some(-1),
            note: None,
        })
        .unwrap_err();
    assert!(
        err.downcast_ref::<AccountError>()
            .map(|e| matches!(e, AccountError::TotalAmountNotPositive))
            .unwrap_or(false),
        "expected TotalAmountNotPositive, got: {err}"
    );
}

// TRX-060 — a derived unit price beyond i64 range is rejected, nothing persisted
#[test]
fn buy_holding_with_total_rejects_out_of_range_derived_unit_price() {
    let mut acc = cash_seeded_account();
    let err = acc
        .buy_holding(
            TradeOp { asset_id: "asset-1".to_string(), date: entered("2024-01-01"), quantity: from_surface(1), unit_price: // 0.000001 units
            0, exchange_rate: 1, fees: // exchange rate 0.000001
            0, total_amount: Some(i64::MAX - 1), note: None },
        )
        .unwrap_err();
    assert!(
        err.downcast_ref::<AccountError>()
            .map(|e| matches!(e, AccountError::UnitPriceOutOfRange))
            .unwrap_or(false),
        "expected UnitPriceOutOfRange, got: {err}"
    );
    assert!(acc.pending_changes().is_empty());
    assert!(acc.transactions.iter().all(|t| t.asset_id != "asset-1"));
}

// TRX-060 — the derivation guard rejects a non-positive quantity before division
#[test]
fn buy_holding_with_total_rejects_non_positive_quantity() {
    let mut acc = cash_seeded_account();
    let err = acc
        .buy_holding(TradeOp {
            asset_id: "asset-1".to_string(),
            date: entered("2024-01-01"),
            quantity: 0,
            unit_price: 0,
            exchange_rate: micro(1),
            fees: 0,
            total_amount: Some(micro(100)),
            note: None,
        })
        .unwrap_err();
    assert!(
        err.downcast_ref::<AccountError>()
            .map(|e| matches!(e, AccountError::QuantityNotPositive))
            .unwrap_or(false),
        "expected QuantityNotPositive, got: {err}"
    );
}

// SEL-050 — the derivation guard rejects a non-positive exchange rate before division
#[test]
fn sell_holding_with_total_rejects_non_positive_exchange_rate() {
    let mut acc = cash_seeded_account();
    acc.buy_holding(TradeOp {
        asset_id: "asset-1".to_string(),
        date: entered("2024-01-01"),
        quantity: from_surface(micro(1)),
        unit_price: micro(100),
        exchange_rate: micro(1),
        fees: 0,
        total_amount: None,
        note: None,
    })
    .unwrap();
    let err = acc
        .sell_holding(TradeOp {
            asset_id: "asset-1".to_string(),
            date: entered("2024-06-01"),
            quantity: from_surface(micro(1)),
            unit_price: 0,
            exchange_rate: 0,
            fees: 0,
            total_amount: Some(micro(100)),
            note: None,
        })
        .unwrap_err();
    assert!(
        err.downcast_ref::<AccountError>()
            .map(|e| matches!(e, AccountError::ExchangeRateNotPositive))
            .unwrap_or(false),
        "expected ExchangeRateNotPositive, got: {err}"
    );
}

// TRX-060 + SEL-024 — a sell from a total-entered purchase uses the stored
// total through VWAP and realized P&L unchanged
#[test]
fn sell_from_total_entered_purchase_computes_realized_pnl_from_stored_total() {
    let mut acc = cash_seeded_account();
    acc.buy_holding(TradeOp {
        asset_id: "asset-1".to_string(),
        date: entered("2024-01-01"),
        quantity: from_surface(micro(2)),
        unit_price: 0,
        exchange_rate: micro(1),
        fees: micro(10),
        total_amount: Some(micro(210)),
        note: None,
    })
    .unwrap();
    let tx = acc
        .sell_holding(TradeOp {
            asset_id: "asset-1".to_string(),
            date: entered("2024-06-01"),
            quantity: from_surface(micro(1)),
            unit_price: micro(150),
            exchange_rate: micro(1),
            fees: 0,
            total_amount: None,
            note: None,
        })
        .unwrap();
    // VWAP from the typed total: 210 / 2 = 105; P&L = 150 − 105 = +45
    assert_eq!(tx.realized_pnl, Some(micro(45)));
}

// TRX-031 — correct_transaction recalculates holding
#[test]
fn correct_transaction_recalculates_holding() {
    let mut acc = cash_seeded_account();
    let tx = acc
        .buy_holding(TradeOp {
            asset_id: "asset-1".to_string(),
            date: entered("2024-01-01"),
            quantity: from_surface(micro(2)),
            unit_price: micro(100),
            exchange_rate: micro(1),
            fees: 0,
            total_amount: None,
            note: None,
        })
        .unwrap()
        .clone();

    // Correct: change unit_price to 200 → total = 400, VWAP = 200
    acc.correct_transaction(
        &tx.id,
        CorrectionTerms { date: entered("2024-01-01"), quantity: from_surface(micro(2)), unit_price: micro(200), exchange_rate: micro(1), fees: 0, total_amount: None, note: // total_amount (typed-total mode unused here)
        None },
    )
    .unwrap();

    let h = acc
        .holdings
        .iter()
        .find(|h| h.asset_id == "asset-1")
        .unwrap();
    assert_eq!(h.average_price, micro(200));
}

// TRX-061 — a typed purchase total is stored verbatim; the unit price is
// derived from it and the caller-supplied unit price is ignored.
#[test]
fn trx_061_correct_purchase_with_typed_total_derives_unit_price() {
    let mut acc = cash_seeded_account();
    let tx = acc
        .buy_holding(TradeOp {
            asset_id: "asset-1".to_string(),
            date: entered("2024-01-01"),
            quantity: from_surface(micro(2)),
            unit_price: micro(100),
            exchange_rate: micro(1),
            fees: 0,
            total_amount: None,
            note: None,
        })
        .unwrap()
        .clone();

    // 110 all-in over 2 units, no fees → 55/unit; caller unit_price (999) ignored.
    let corrected = acc
        .correct_transaction(
            &tx.id,
            CorrectionTerms {
                date: entered("2024-01-01"),
                quantity: from_surface(micro(2)),
                unit_price: micro(999),
                exchange_rate: micro(1),
                fees: 0,
                total_amount: Some(micro(110)),
                note: None,
            },
        )
        .unwrap()
        .clone();

    assert_eq!(corrected.total_amount, micro(110));
    assert_eq!(corrected.unit_price, micro(55));
}

// SEL-051 — a typed sell total is net proceeds: stored verbatim, the unit
// price is derived from the total with fees added back.
#[test]
fn sel_051_correct_sell_with_typed_total_derives_unit_price_from_net_plus_fees() {
    let mut acc = cash_seeded_account();
    acc.buy_holding(TradeOp {
        asset_id: "asset-1".to_string(),
        date: entered("2024-01-01"),
        quantity: from_surface(micro(5)),
        unit_price: micro(100),
        exchange_rate: micro(1),
        fees: 0,
        total_amount: None,
        note: None,
    })
    .unwrap();
    let sell = acc
        .sell_holding(TradeOp {
            asset_id: "asset-1".to_string(),
            date: entered("2024-02-01"),
            quantity: from_surface(micro(2)),
            unit_price: micro(150),
            exchange_rate: micro(1),
            fees: micro(10),
            total_amount: None,
            note: None,
        })
        .unwrap()
        .clone();

    // (290 net + 10 fees) over 2 units → 150/unit; total stored verbatim.
    let corrected = acc
        .correct_transaction(
            &sell.id,
            CorrectionTerms {
                date: entered("2024-02-01"),
                quantity: from_surface(micro(2)),
                unit_price: micro(999),
                exchange_rate: micro(1),
                fees: micro(10),
                total_amount: Some(micro(290)),
                note: None,
            },
        )
        .unwrap()
        .clone();

    assert_eq!(corrected.total_amount, micro(290));
    assert_eq!(corrected.unit_price, micro(150));
}

// TRX-061 — the correction path enforces the same total validation as TRX-060
// (independent inline copy, so it needs its own coverage).
#[test]
fn trx_061_correct_purchase_rejects_non_positive_total() {
    let mut acc = cash_seeded_account();
    let tx = acc
        .buy_holding(TradeOp {
            asset_id: "asset-1".to_string(),
            date: entered("2024-01-01"),
            quantity: from_surface(micro(2)),
            unit_price: micro(100),
            exchange_rate: micro(1),
            fees: 0,
            total_amount: None,
            note: None,
        })
        .unwrap()
        .clone();
    let err = acc
        .correct_transaction(
            &tx.id,
            CorrectionTerms {
                date: entered("2024-01-01"),
                quantity: from_surface(micro(2)),
                unit_price: micro(100),
                exchange_rate: micro(1),
                fees: 0,
                total_amount: Some(0),
                note: None,
            },
        )
        .unwrap_err();
    assert!(
        err.downcast_ref::<AccountError>()
            .map(|e| matches!(e, AccountError::TotalAmountNotPositive))
            .unwrap_or(false),
        "expected TotalAmountNotPositive, got: {err}"
    );
}

// TRX-061 — a typed total below the fees it includes is rejected on correction.
#[test]
fn trx_061_correct_purchase_rejects_total_below_fees() {
    let mut acc = cash_seeded_account();
    let tx = acc
        .buy_holding(TradeOp {
            asset_id: "asset-1".to_string(),
            date: entered("2024-01-01"),
            quantity: from_surface(micro(2)),
            unit_price: micro(100),
            exchange_rate: micro(1),
            fees: 0,
            total_amount: None,
            note: None,
        })
        .unwrap()
        .clone();
    let err = acc
        .correct_transaction(
            &tx.id,
            CorrectionTerms {
                date: entered("2024-01-01"),
                quantity: from_surface(micro(2)),
                unit_price: micro(100),
                exchange_rate: micro(1),
                fees: micro(50),
                total_amount: Some(micro(10)),
                note: None,
            },
        )
        .unwrap_err();
    assert!(
        err.downcast_ref::<AccountError>()
            .map(|e| matches!(e, AccountError::TotalAmountBelowFees))
            .unwrap_or(false),
        "expected TotalAmountBelowFees, got: {err}"
    );
}

// SEL-051 — the sell correction path rejects a non-positive typed total.
#[test]
fn sel_051_correct_sell_rejects_non_positive_total() {
    let mut acc = cash_seeded_account();
    acc.buy_holding(TradeOp {
        asset_id: "asset-1".to_string(),
        date: entered("2024-01-01"),
        quantity: from_surface(micro(5)),
        unit_price: micro(100),
        exchange_rate: micro(1),
        fees: 0,
        total_amount: None,
        note: None,
    })
    .unwrap();
    let sell = acc
        .sell_holding(TradeOp {
            asset_id: "asset-1".to_string(),
            date: entered("2024-02-01"),
            quantity: from_surface(micro(2)),
            unit_price: micro(150),
            exchange_rate: micro(1),
            fees: 0,
            total_amount: None,
            note: None,
        })
        .unwrap()
        .clone();
    let err = acc
        .correct_transaction(
            &sell.id,
            CorrectionTerms {
                date: entered("2024-02-01"),
                quantity: from_surface(micro(2)),
                unit_price: micro(150),
                exchange_rate: micro(1),
                fees: 0,
                total_amount: Some(0),
                note: None,
            },
        )
        .unwrap_err();
    assert!(
        err.downcast_ref::<AccountError>()
            .map(|e| matches!(e, AccountError::TotalAmountNotPositive))
            .unwrap_or(false),
        "expected TotalAmountNotPositive, got: {err}"
    );
}

// SEL-024 / SEL-030 — recalculation replays in chronological order regardless of the
// physical order of the input slice. A sell stored physically before its buy (as happens
// after a DB reload, which orders by date) must still validate against the holding as it
// stands at the sell's date, not its storage position.
#[test]
fn recalculate_holding_is_order_independent() {
    let acc = base_account();
    let buy = Transaction::restore(
        "buy-1".to_string(),
        acc.id.clone(),
        "asset-1".to_string(),
        TransactionType::Purchase,
        day("2024-06-01"),
        from_surface(micro(2)),
        micro(100),
        micro(1),
        0,
        micro(200),
        None,
        None,
        "2024-06-01T00:00:00.000001Z".to_string(),
    );
    let sell = Transaction::restore(
        "sell-1".to_string(),
        acc.id.clone(),
        "asset-1".to_string(),
        TransactionType::Sell,
        day("2024-07-01"),
        from_surface(micro(1)),
        micro(150),
        micro(1),
        0,
        micro(150),
        None,
        None,
        "2024-07-01T00:00:00.000002Z".to_string(),
    );

    // Physical order [sell, buy] — chronologically valid (buy precedes sell by date).
    let (holding, _pnl) = acc
        .recalculate_holding("asset-1", &[&sell, &buy])
        .expect("chronologically valid history must not oversell regardless of storage order");
    assert_eq!(
        holding.quantity,
        crate::shared::domain::quantity::from_surface(micro(1))
    );
}

// TDI-010 — holding_snapshot_as_of: as-of-date quantity + VWAP reconstruction.
fn snap_tx(
    id: &str,
    asset: &str,
    tx_type: TransactionType,
    date: &str,
    qty_units: i64,
    total_units: i64,
) -> Transaction {
    Transaction::restore(
        id.to_string(),
        "acc-1".to_string(),
        asset.to_string(),
        tx_type,
        day(date),
        from_surface(micro(qty_units)),
        0,
        micro(1),
        0,
        micro(total_units),
        None,
        None,
        format!("{date}T00:00:00.000001Z"),
    )
}

#[test]
fn holding_snapshot_as_of_includes_only_txs_on_or_before_the_date() {
    let txs = vec![
        snap_tx(
            "buy-1",
            "asset-1",
            TransactionType::Purchase,
            "2024-06-01",
            2,
            200,
        ),
        snap_tx(
            "buy-2",
            "asset-1",
            TransactionType::Purchase,
            "2024-08-01",
            2,
            400,
        ),
    ];
    // As of 2024-07-01 — only the first buy is in scope.
    let snap = Account::holding_snapshot_as_of(
        &txs,
        "asset-1",
        day("2024-07-01"),
        CostBasisMethod::WeightedAverage,
    );
    assert_eq!(
        snap.quantity,
        crate::shared::domain::quantity::from_surface(micro(2))
    );
    assert_eq!(snap.average_price, micro(100));
    // As of 2024-08-01 — both buys: VWAP = 600 / 4 = 150.
    let snap = Account::holding_snapshot_as_of(
        &txs,
        "asset-1",
        day("2024-08-01"),
        CostBasisMethod::WeightedAverage,
    );
    assert_eq!(
        snap.quantity,
        crate::shared::domain::quantity::from_surface(micro(4))
    );
    assert_eq!(snap.average_price, micro(150));
}

#[test]
fn holding_snapshot_as_of_is_empty_when_nothing_held() {
    let snap = Account::holding_snapshot_as_of(
        &[],
        "asset-1",
        day("2024-07-01"),
        CostBasisMethod::WeightedAverage,
    );
    assert_eq!(snap.quantity, 0);
    assert_eq!(snap.average_price, 0);
}

#[test]
fn holding_snapshot_as_of_preserves_vwap_after_a_sell() {
    let txs = vec![
        snap_tx(
            "buy-1",
            "asset-1",
            TransactionType::Purchase,
            "2024-06-01",
            2,
            200,
        ),
        snap_tx(
            "sell-1",
            "asset-1",
            TransactionType::Sell,
            "2024-07-01",
            1,
            150,
        ),
    ];
    let snap = Account::holding_snapshot_as_of(
        &txs,
        "asset-1",
        day("2024-07-15"),
        CostBasisMethod::WeightedAverage,
    );
    assert_eq!(
        snap.quantity,
        crate::shared::domain::quantity::from_surface(micro(1))
    ); // 1 unit remains
    assert_eq!(snap.average_price, micro(100)); // VWAP preserved across the sell (SEL-026)
}

#[test]
fn holding_snapshot_as_of_includes_a_tx_dated_exactly_on_the_cutoff() {
    let txs = vec![snap_tx(
        "buy-1",
        "asset-1",
        TransactionType::Purchase,
        "2024-06-01",
        2,
        200,
    )];
    // TDI-011 — inclusive cut-off.
    let snap = Account::holding_snapshot_as_of(
        &txs,
        "asset-1",
        day("2024-06-01"),
        CostBasisMethod::WeightedAverage,
    );
    assert_eq!(
        snap.quantity,
        crate::shared::domain::quantity::from_surface(micro(2))
    );
}

#[test]
fn holding_snapshot_as_of_ignores_other_assets() {
    let txs = vec![
        snap_tx(
            "buy-1",
            "asset-1",
            TransactionType::Purchase,
            "2024-06-01",
            2,
            200,
        ),
        snap_tx(
            "buy-2",
            "asset-2",
            TransactionType::Purchase,
            "2024-06-01",
            5,
            500,
        ),
    ];
    let snap = Account::holding_snapshot_as_of(
        &txs,
        "asset-1",
        day("2024-07-01"),
        CostBasisMethod::WeightedAverage,
    );
    assert_eq!(
        snap.quantity,
        crate::shared::domain::quantity::from_surface(micro(2))
    );
    // only asset-1's transactions
}

#[test]
fn holding_snapshot_as_of_dilutes_vwap_with_free_shares() {
    // Buy 2 @ cost 200 (avg 100), then receive 2 free shares at zero cost.
    let txs = vec![
        snap_tx(
            "buy-1",
            "asset-1",
            TransactionType::Purchase,
            "2024-06-01",
            2,
            200,
        ),
        snap_tx(
            "fsd-1",
            "asset-1",
            TransactionType::FreeShares,
            "2024-06-15",
            2,
            0,
        ),
    ];
    let snap = Account::holding_snapshot_as_of(
        &txs,
        "asset-1",
        day("2024-07-01"),
        CostBasisMethod::WeightedAverage,
    );
    assert_eq!(
        snap.quantity,
        crate::shared::domain::quantity::from_surface(micro(4))
    );
    assert_eq!(snap.average_price, micro(50)); // FSD-023 — VWAP dilutes to 200/4
}

#[test]
fn holding_snapshot_as_of_dilutes_vwap_with_interest() {
    // Buy 2 @ cost 200 (avg 100), then receive 2 interest units at zero cost.
    let txs = vec![
        snap_tx(
            "buy-1",
            "asset-1",
            TransactionType::Purchase,
            "2024-06-01",
            2,
            200,
        ),
        snap_tx(
            "int-1",
            "asset-1",
            TransactionType::Interest,
            "2024-06-15",
            2,
            0,
        ),
    ];
    let snap = Account::holding_snapshot_as_of(
        &txs,
        "asset-1",
        day("2024-07-01"),
        CostBasisMethod::WeightedAverage,
    );
    assert_eq!(
        snap.quantity,
        crate::shared::domain::quantity::from_surface(micro(4))
    );
    assert_eq!(snap.average_price, micro(50)); // INT-024 — VWAP dilutes to 200/4
}

// The cash line as of a date is read by the one cash computation: a purchase
// paid from it counts, and a transaction after the date does not.
#[test]
fn holding_snapshot_as_of_reads_the_cash_line_through_the_cash_balance() {
    let cash = crate::core::cash::system_cash_asset_id("EUR");
    let txs = vec![
        snap_tx(
            "dep-1",
            &cash,
            TransactionType::Deposit,
            "2024-06-01",
            100,
            100,
        ),
        snap_tx(
            "buy-1",
            "asset-1",
            TransactionType::Purchase,
            "2024-06-05",
            4,
            40,
        ),
        snap_tx(
            "wd-1",
            &cash,
            TransactionType::Withdrawal,
            "2024-06-10",
            30,
            30,
        ),
        snap_tx(
            "dep-2",
            &cash,
            TransactionType::Deposit,
            "2024-08-01",
            500,
            500,
        ),
    ];

    let snap = Account::holding_snapshot_as_of(
        &txs,
        &cash,
        day("2024-07-01"),
        CostBasisMethod::WeightedAverage,
    );

    assert_eq!(snap.quantity, micro(30));
    assert_eq!(snap.average_price, micro(1));
    assert_eq!(
        Account::quantity_held_as_of(&txs, &cash, day("2024-07-01")),
        0,
        "the non-cash reconstruction holds no cash arithmetic"
    );
}

// SEL-024 / SEL-030 — correcting a sell to a date that precedes its buy is rejected:
// the holding is empty at the sell's new chronological position, so it oversells.
// Guards the trap where moving a sell before its buy was silently accepted (the in-memory
// slice happened to list the buy first) and only blocked after a reload flipped the order.
#[test]
fn correct_transaction_rejects_moving_sell_before_its_buy() {
    let mut acc = cash_seeded_account();
    acc.buy_holding(TradeOp {
        asset_id: "asset-1".to_string(),
        date: entered("2024-06-01"),
        quantity: from_surface(micro(2)),
        unit_price: micro(100),
        exchange_rate: micro(1),
        fees: 0,
        total_amount: None,
        note: None,
    })
    .unwrap();
    let sell = acc
        .sell_holding(TradeOp {
            asset_id: "asset-1".to_string(),
            date: entered("2024-07-01"),
            quantity: from_surface(micro(1)),
            unit_price: micro(150),
            exchange_rate: micro(1),
            fees: 0,
            total_amount: None,
            note: None,
        })
        .unwrap()
        .clone();

    let err = acc
        .correct_transaction(
            &sell.id,
            CorrectionTerms { date: entered("2024-05-01"), quantity: from_surface(micro(1)), unit_price: micro(150), exchange_rate: micro(1), fees: 0, total_amount: None, note: // total_amount (typed-total mode unused here)
            None },
        )
        .unwrap_err();
    let op_err = err
        .downcast_ref::<AccountError>()
        .unwrap_or_else(|| panic!("expected AccountError, got: {err}"));
    // SEL-030 — nothing held before the buy: refused as its recording would be.
    assert!(
        matches!(op_err, AccountError::ClosedPosition),
        "expected ClosedPosition when moving a sell before its buy, got: {op_err}"
    );
}

// A failed correction must leave the history untouched: the original
// transaction stays in `transactions`, not the spliced-in replacement.
#[test]
fn correct_transaction_restores_original_on_recalculation_failure() {
    let mut acc = cash_seeded_account();
    acc.buy_holding(TradeOp {
        asset_id: "asset-1".to_string(),
        date: entered("2024-06-01"),
        quantity: from_surface(micro(2)),
        unit_price: micro(100),
        exchange_rate: micro(1),
        fees: 0,
        total_amount: None,
        note: None,
    })
    .unwrap();
    let sell = acc
        .sell_holding(TradeOp {
            asset_id: "asset-1".to_string(),
            date: entered("2024-07-01"),
            quantity: from_surface(micro(1)),
            unit_price: micro(150),
            exchange_rate: micro(1),
            fees: 0,
            total_amount: None,
            note: None,
        })
        .unwrap()
        .clone();

    // Moving the sell before its buy fails the cascading oversell check
    acc.correct_transaction(
        &sell.id,
        CorrectionTerms {
            date: entered("2024-05-01"),
            quantity: from_surface(micro(1)),
            unit_price: micro(150),
            exchange_rate: micro(1),
            fees: 0,
            total_amount: None,
            note: None,
        },
    )
    .unwrap_err();

    let stored = acc
        .transactions
        .iter()
        .find(|t| t.id == sell.id)
        .expect("sell must remain in history after a failed correction");
    assert_eq!(
        stored.date, sell.date,
        "failed correction must restore the original date, not keep the spliced one"
    );
    assert_eq!(stored.quantity, sell.quantity);
    assert_eq!(stored.unit_price, sell.unit_price);
    assert_eq!(stored.total_amount, sell.total_amount);
}

// TRX-034 — cancel_transaction removes holding when it was the last transaction
#[test]
fn cancel_transaction_removes_holding_when_last() {
    let mut acc = cash_seeded_account();
    let tx = acc
        .buy_holding(TradeOp {
            asset_id: "asset-1".to_string(),
            date: entered("2024-01-01"),
            quantity: from_surface(micro(1)),
            unit_price: micro(100),
            exchange_rate: micro(1),
            fees: 0,
            total_amount: None,
            note: None,
        })
        .unwrap()
        .clone();

    acc.cancel_transaction(&tx.id).unwrap();

    assert!(
        acc.holdings.iter().all(|h| h.asset_id != "asset-1"),
        "asset-1 holding should be removed"
    );
    assert!(
        acc.transactions.iter().all(|t| t.id != tx.id),
        "purchase transaction should be removed"
    );
}

// -------------------------------------------------------------------------
// Opening balance tests (TRX-042 through TRX-051)
// -------------------------------------------------------------------------

// TRX-044 — open_holding rejects quantity ≤ 0
// AccountError::QuantityNotPositive is checked via error message;
// the exact variant will be confirmed by the downcast once the impl imports it.
#[test]
fn open_holding_rejects_zero_quantity() {
    let mut acc = cash_seeded_account();
    let err = acc
        .open_holding(
            "asset-1".to_string(),
            entered("2024-01-01"),
            0,
            micro(100),
            1_000_000,
        )
        .unwrap_err();
    // Check via error message — AccountError::QuantityNotPositive message:
    // "Quantity must be strictly positive"
    assert!(
        err.to_string().contains("positive"),
        "expected QuantityNotPositive error, got: {err}"
    );
}

// TRX-044 — open_holding rejects negative quantity
#[test]
fn open_holding_rejects_negative_quantity() {
    let mut acc = cash_seeded_account();
    let err = acc
        .open_holding(
            "asset-1".to_string(),
            entered("2024-01-01"),
            from_surface(-micro(1)),
            micro(100),
            1_000_000,
        )
        .unwrap_err();
    assert!(
        err.to_string().contains("positive"),
        "expected QuantityNotPositive error, got: {err}"
    );
}

// TRX-045 — open_holding accepts a zero total_cost (mined / gifted / airdropped
// position); unit_price and cost basis are 0.
#[test]
fn open_holding_allows_zero_total_cost() {
    let mut acc = cash_seeded_account();
    let tx = acc
        .open_holding(
            "asset-1".to_string(),
            entered("2024-01-01"),
            from_surface(micro(1)),
            0,
            1_000_000,
        )
        .expect("zero-cost opening balance is valid");
    assert_eq!(tx.total_amount, 0, "zero-cost position has total_amount 0");
    assert_eq!(tx.unit_price, 0, "zero-cost position has unit_price 0");
}

// TRX-045 — open_holding rejects negative total_cost
#[test]
fn open_holding_rejects_negative_total_cost() {
    let mut acc = cash_seeded_account();
    let err = acc
        .open_holding(
            "asset-1".to_string(),
            entered("2024-01-01"),
            from_surface(micro(1)),
            -micro(1),
            1_000_000,
        )
        .unwrap_err();
    // AccountError is in scope via `use super::*` once implemented
    assert!(
        err.downcast_ref::<AccountError>()
            .map(|e| matches!(e, AccountError::InvalidTotalCost))
            .unwrap_or(false),
        "expected InvalidTotalCost, got: {err}"
    );
}

// CSH-061 — an opening balance cannot target the cash line.
#[test]
fn open_holding_rejects_cash_line() {
    let mut acc = cash_seeded_account();
    let cash_asset_id = acc.cash_asset_id();
    let err = acc
        .open_holding(
            cash_asset_id,
            entered("2024-01-01"),
            micro(1),
            micro(100),
            1_000_000,
        )
        .unwrap_err();
    assert!(
        err.downcast_ref::<AccountError>()
            .map(|e| matches!(e, AccountError::OpeningBalanceOnCashAsset))
            .unwrap_or(false),
        "expected OpeningBalanceOnCashAsset, got: {err}"
    );
}

// TRX-046 — open_holding rejects future date
#[test]
fn open_holding_rejects_future_date() {
    let mut acc = cash_seeded_account();
    let err = acc
        .open_holding(
            "asset-1".to_string(),
            entered_the_day_before("2099-12-31"),
            from_surface(micro(1)),
            micro(100),
            1_000_000,
        )
        .unwrap_err();
    // AccountError::DateInFuture message: "Transaction date cannot be in the future"
    assert!(
        err.to_string().contains("future"),
        "expected DateInFuture error, got: {err}"
    );
}

// TRX-046 — open_holding rejects date before 1900-01-01
#[test]
fn open_holding_rejects_date_too_old() {
    let mut acc = cash_seeded_account();
    let err = acc
        .open_holding(
            "asset-1".to_string(),
            entered("1899-12-31"),
            from_surface(micro(1)),
            micro(100),
            1_000_000,
        )
        .unwrap_err();
    // AccountError::DateTooOld message: "Transaction date cannot be before 1900-01-01"
    assert!(
        err.to_string().contains("1900-01-01"),
        "expected DateTooOld error, got: {err}"
    );
}

// TRX-047 — open_holding stores total_amount = total_cost directly
#[test]
fn open_holding_sets_total_amount_equal_to_total_cost() {
    let mut acc = cash_seeded_account();
    let total_cost = micro(500); // 500.000000 in account currency
    let tx = acc
        .open_holding(
            "asset-1".to_string(),
            entered("2024-01-01"),
            from_surface(micro(2)),
            total_cost,
            1_000_000,
        )
        .unwrap();
    assert_eq!(
        tx.total_amount, total_cost,
        "total_amount must equal total_cost"
    );
}

// TRX-047 — open_holding sets fees = 0
#[test]
fn open_holding_sets_fees_to_zero() {
    let mut acc = cash_seeded_account();
    let tx = acc
        .open_holding(
            "asset-1".to_string(),
            entered("2024-01-01"),
            from_surface(micro(2)),
            micro(500),
            1_000_000,
        )
        .unwrap();
    assert_eq!(tx.fees, 0, "fees must be 0 for OpeningBalance");
}

// TRX-047 — open_holding computes unit_price = floor(total_cost * MICRO / quantity)
#[test]
fn open_holding_computes_unit_price_as_floor_of_cost_over_qty() {
    let mut acc = cash_seeded_account();
    // quantity = 3_000_000 (3.0), total_cost = 10_000_000 (10.0)
    // unit_price = floor(10_000_000 * 1_000_000 / 3_000_000) = floor(3_333_333.33) = 3_333_333
    let quantity = 3 * 1_000_000i64;
    let total_cost = 10 * 1_000_000i64;
    let tx = acc
        .open_holding(
            "asset-1".to_string(),
            entered("2024-01-01"),
            from_surface(quantity),
            total_cost,
            1_000_000,
        )
        .unwrap();
    let expected_unit_price = (total_cost as i128 * 1_000_000 / quantity as i128) as i64;
    assert_eq!(
        tx.unit_price, expected_unit_price,
        "unit_price must be floor(total_cost*QUANTITY_UNIT/qty)"
    );
}

// TRX-047 — open_holding sets transaction_type = OpeningBalance
#[test]
fn open_holding_sets_transaction_type_to_opening_balance() {
    let mut acc = cash_seeded_account();
    let tx = acc
        .open_holding(
            "asset-1".to_string(),
            entered("2024-01-01"),
            from_surface(micro(1)),
            micro(100),
            1_000_000,
        )
        .unwrap();
    assert_eq!(tx.transaction_type, TransactionType::OpeningBalance);
}

// TRX-048 — OpeningBalance participates in VWAP identically to Purchase
// 1 OpeningBalance of 2 units @ total 200 + 1 Purchase of 2 units @ 200
// VWAP = (200 + 200) / 4 = 100
#[test]
fn open_holding_participates_in_vwap_identically_to_purchase() {
    let mut acc = cash_seeded_account();
    // OpeningBalance: 2 units, total_cost = 200
    acc.open_holding(
        "asset-1".to_string(),
        entered("2024-01-01"),
        from_surface(micro(2)),
        micro(200),
        1_000_000,
    )
    .unwrap();
    // Purchase: 2 units @ 100 each → total = 200
    acc.buy_holding(TradeOp {
        asset_id: "asset-1".to_string(),
        date: entered("2024-02-01"),
        quantity: from_surface(micro(2)),
        unit_price: micro(100),
        exchange_rate: micro(1),
        fees: 0,
        total_amount: None,
        note: None,
    })
    .unwrap();

    let h = acc
        .holdings
        .iter()
        .find(|h| h.asset_id == "asset-1")
        .unwrap();
    // VWAP = (200 + 200) / (2 + 2) = 100
    assert_eq!(
        h.quantity,
        crate::shared::domain::quantity::from_surface(micro(4)),
        "total quantity must accumulate"
    );
    assert_eq!(
        h.average_price,
        micro(100),
        "VWAP must include OpeningBalance"
    );
}

// TRX-049 — multiple OpeningBalance entries allowed for same (account, asset) pair
#[test]
fn open_holding_allows_multiple_for_same_pair() {
    let mut acc = cash_seeded_account();
    let r1 = acc
        .open_holding(
            "asset-1".to_string(),
            entered("2023-01-01"),
            from_surface(micro(1)),
            micro(100),
            1_000_000,
        )
        .cloned();
    let r2 = acc
        .open_holding(
            "asset-1".to_string(),
            entered("2023-06-01"),
            from_surface(micro(2)),
            micro(200),
            1_000_000,
        )
        .cloned();
    assert!(r1.is_ok(), "first open_holding must succeed");
    assert!(r2.is_ok(), "second open_holding must succeed for same pair");
    let h = acc
        .holdings
        .iter()
        .find(|h| h.asset_id == "asset-1")
        .unwrap();
    assert_eq!(
        h.quantity,
        crate::shared::domain::quantity::from_surface(micro(3)),
        "quantities must accumulate across multiple openings"
    );
}

// TRX-051 / DEBT-033 — an opening balance corrected with its typed total cost stores
// that total verbatim and derives the unit price by the TRX-047 rule.
#[test]
fn trx_051_opening_balance_correction_keeps_the_typed_total_and_derives_the_unit_price() {
    let mut acc = cash_seeded_account();
    let tx = acc
        .open_holding(
            "asset-1".to_string(),
            entered("2024-01-01"),
            from_surface(micro(2)),
            micro(200),
            1_000_000,
        )
        .unwrap()
        .clone();

    let corrected = acc
        .correct_transaction(
            &tx.id,
            CorrectionTerms {
                date: entered("2024-01-01"),
                quantity: from_surface(micro(3)),
                unit_price: 0,
                exchange_rate: 1_000_000,
                fees: 0,
                total_amount: Some(micro(100)),
                note: None,
            },
        )
        .unwrap();

    assert_eq!(corrected.total_amount, micro(100));
    assert_eq!(corrected.unit_price, 33_333_333, "floor(100 / 3) in micros");
}

// TRX-045 / DEBT-033 — a corrected opening balance rejects a negative total cost.
#[test]
fn trx_051_opening_balance_correction_rejects_a_negative_total() {
    let mut acc = cash_seeded_account();
    let tx = acc
        .open_holding(
            "asset-1".to_string(),
            entered("2024-01-01"),
            from_surface(micro(2)),
            micro(200),
            1_000_000,
        )
        .unwrap()
        .clone();

    let negative = acc.correct_transaction(
        &tx.id,
        CorrectionTerms {
            date: entered("2024-01-01"),
            quantity: from_surface(micro(2)),
            unit_price: 0,
            exchange_rate: 1_000_000,
            fees: 0,
            total_amount: Some(-1),
            note: None,
        },
    );
    assert!(negative.is_err());

    let zero_quantity = acc.correct_transaction(
        &tx.id,
        CorrectionTerms {
            date: entered("2024-01-01"),
            quantity: 0,
            unit_price: 0,
            exchange_rate: 1_000_000,
            fees: 0,
            total_amount: Some(micro(100)),
            note: None,
        },
    );
    assert!(
        zero_quantity.is_err(),
        "a zero quantity is refused, not divided by"
    );
}

// TRX-051 — a correction with no total cost keeps the recorded one, whatever unit price is
// sent, and the rate given values the holding without changing it.
#[test]
fn trx_051_opening_balance_correction_keeps_the_cost_whatever_the_price_and_the_rate() {
    let mut acc = cash_seeded_account();
    let tx = acc
        .open_holding(
            "asset-1".to_string(),
            entered("2024-01-01"),
            from_surface(micro(2)),
            micro(200),
            800_000,
        )
        .unwrap()
        .clone();

    let corrected = acc
        .correct_transaction(
            &tx.id,
            CorrectionTerms {
                date: entered("2024-01-01"),
                quantity: from_surface(micro(4)),
                unit_price: micro(75),
                exchange_rate: 900_000,
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .unwrap();

    assert_eq!(corrected.total_amount, micro(200));
    assert_eq!(corrected.unit_price, micro(50));
    assert_eq!(corrected.exchange_rate, 900_000);
}

// TRX-047 — the rate given is kept, and TRX-026 does not apply: it never changes the cost.
#[test]
fn trx_047_the_rate_of_an_opening_balance_leaves_its_cost() {
    let mut acc = cash_seeded_account();
    let tx = acc
        .open_holding(
            "asset-1".to_string(),
            entered("2024-01-01"),
            from_surface(micro(2)),
            micro(200),
            900_000,
        )
        .unwrap();
    assert_eq!(tx.exchange_rate, 900_000);
    assert_eq!(tx.total_amount, micro(200));
    assert_eq!(tx.unit_price, micro(100));
}

// SEL-026 — cancel_transaction retains holding at qty=0 when other transactions remain
#[test]
fn cancel_transaction_retains_holding_when_transactions_remain() {
    let mut acc = cash_seeded_account();
    acc.buy_holding(TradeOp {
        asset_id: "asset-1".to_string(),
        date: entered("2024-01-01"),
        quantity: from_surface(micro(2)),
        unit_price: micro(100),
        exchange_rate: micro(1),
        fees: 0,
        total_amount: None,
        note: None,
    })
    .unwrap();
    let sell_tx = acc
        .sell_holding(TradeOp {
            asset_id: "asset-1".to_string(),
            date: entered("2024-06-01"),
            quantity: from_surface(micro(2)),
            unit_price: micro(150),
            exchange_rate: micro(1),
            fees: 0,
            total_amount: None,
            note: None,
        })
        .unwrap()
        .clone();

    // Cancel the sell → holding should remain at qty=2 with VWAP=100
    acc.cancel_transaction(&sell_tx.id).unwrap();

    let h = acc
        .holdings
        .iter()
        .find(|h| h.asset_id == "asset-1")
        .unwrap();
    assert_eq!(
        h.quantity,
        crate::shared::domain::quantity::from_surface(micro(2))
    );
    assert_eq!(h.average_price, micro(100));
}

// -------------------------------------------------------------------------
// CSH spec coverage — dedicated assertions for the rules listed in
// docs/spec/cash-tracking.md. See docs/todo.md "(backend) Cash spec backend
// test coverage gaps" for the spec-checker run that surfaced them.
// -------------------------------------------------------------------------

// CSH-012 — Cash Holding lazy creation: a fresh account has no Cash Holding;
// the first Deposit creates it and sets quantity = deposited amount.
#[test]
fn csh_012_first_deposit_lazily_creates_cash_holding() {
    let mut acc = base_account();
    assert!(
        acc.holdings.is_empty(),
        "fresh account must have no holdings"
    );
    assert_eq!(acc.cash_holding_quantity(), 0);

    acc.record_deposit(entered("2020-01-01"), 500_000_000, None)
        .unwrap();

    assert_eq!(acc.cash_holding_quantity(), 500_000_000);
    let cash = acc
        .holdings
        .iter()
        .find(|h| h.asset_id == acc.cash_asset_id())
        .expect("cash holding must exist after first deposit");
    assert_eq!(cash.quantity, 500_000_000);
    assert_eq!(cash.average_price, 1_000_000, "cash VWAP is constant 1.0");
}

// CSH-013 — the Cash Holding persists for the account's lifetime: cancelling the
// last deposit leaves it at quantity 0, never deleted.
#[test]
fn csh_013_cash_holding_persists_at_zero_when_last_deposit_cancelled() {
    let mut acc = base_account();
    let dep = acc
        .record_deposit(entered("2020-01-01"), 500_000_000, None)
        .unwrap()
        .clone();
    assert!(acc.cash_holding_quantity() > 0);

    acc.cancel_transaction(&dep.id).unwrap();

    let cash = acc
        .holdings
        .iter()
        .find(|h| h.asset_id == acc.cash_asset_id())
        .expect("cash holding must persist after the last deposit is cancelled");
    assert_eq!(cash.quantity, 0, "cash holding stays at zero, not deleted");
    assert!(
        !acc.pending_changes.iter().any(|c| matches!(
            c,
            AccountChange::HoldingDeleted { asset_id, .. }
                if asset_id == &acc.cash_asset_id()
        )),
        "no HoldingDeleted change may be queued for the cash asset (CSH-013)"
    );
    assert!(
        acc.pending_changes.iter().any(|c| matches!(
            c,
            AccountChange::HoldingUpserted(h)
                if h.asset_id == acc.cash_asset_id() && h.quantity == 0
        )),
        "cash holding must be upserted at zero"
    );
}

// IMP-035 — a refused purchase leaves the account as it was: its transaction, its queued
// changes and the holding its replay had already upserted all gone.
#[test]
fn attempt_leaves_the_account_as_it_was_when_refused() {
    let mut acc = base_account();
    acc.seed_cash_holding();
    let (transactions, pending, holdings) = (
        acc.transactions.len(),
        acc.pending_changes.len(),
        acc.holdings.len(),
    );
    let refused = acc.attempt(|account| {
        account
            .buy_holding(TradeOp {
                asset_id: "asset-1".to_string(),
                date: entered("2024-01-02"),
                quantity: from_surface(1_000_000),
                unit_price: 1_000_000,
                exchange_rate: 1_000_000,
                fees: 0,
                total_amount: None,
                note: None,
            })
            .map(|_| ())
            .map_err(|_| AccountError::DatabaseError)
    });
    assert!(refused.is_err());
    assert_eq!(acc.transactions.len(), transactions);
    assert_eq!(acc.pending_changes.len(), pending);
    assert_eq!(acc.holdings.len(), holdings);
}

// IMP-035A — a day tried with the cash guard set aside takes a debit the cash does not
// cover, names it short, and leaves the account as it was once refused.
#[test]
fn imp_035a_a_day_tried_with_the_cash_aside_is_undone_when_refused() {
    let mut acc = cash_seeded_account();
    let transactions = acc.transactions.len();
    let before = acc.cash_holding_quantity();
    let withdrawal = Transaction::new_withdrawal(
        acc.id.clone(),
        acc.cash_asset_id(),
        entered("2024-01-02"),
        before + 1_000_000,
        None,
    )
    .expect("withdrawal");

    let tried: StdResult<(), bool> = acc.attempt_cash_aside(|account| {
        let taken = account.apply_cash_debit(withdrawal).is_ok();
        let short = account.cash_holding_quantity() < 0;
        Err(taken && short)
    });

    assert_eq!(tried, Err(true));
    assert_eq!(acc.cash_holding_quantity(), before);
    assert_eq!(acc.transactions.len(), transactions);
}

/// Withdrawals of `amounts` on 2024-03-01 put in `acc` with the cash guard set aside;
/// each as the day's cash judges it, with a deposit allowed or not.
fn day_debits(acc: &mut Account, amounts: &[(i64, bool)]) -> Vec<DayDebit> {
    let tried: StdResult<Vec<DayDebit>, ()> = acc.attempt_cash_aside(|account| {
        Ok(amounts
            .iter()
            .map(|(amount, fundable)| {
                let withdrawal = Transaction::new_withdrawal(
                    account.id.clone(),
                    account.cash_asset_id(),
                    entered("2024-03-01"),
                    *amount,
                    None,
                )
                .unwrap();
                let taken = account.apply_cash_debit(withdrawal).unwrap();
                DayDebit {
                    id: taken.id,
                    amount: *amount,
                    fundable: *fundable,
                }
            })
            .collect())
    });
    tried.unwrap()
}

// IMP-038 — each debit of a day takes the smallest deposit that covers it, counting
// the debits before it and the deposits added for them; one the cash covers takes none.
#[test]
fn imp_038_each_debit_takes_the_smallest_deposit_that_covers_it() {
    let mut acc = base_account();
    acc.record_deposit(entered("2024-03-01"), micro(100), None)
        .unwrap();
    let debits = day_debits(
        &mut acc,
        &[(micro(60), true), (micro(70) + 1, true), (micro(5), true)],
    );

    let rulings = acc.rule_day_debits(day("2024-03-01"), &debits);

    assert!(
        matches!(
            rulings.as_slice(),
            [
                None,
                Some(CashRuling::Funded(30_000_001)),
                Some(CashRuling::Funded(5_000_000)),
            ]
        ),
        "{rulings:?}"
    );
}

// IMP-035A / CSH-080 — a debit that takes no deposit is refused with the cash before
// it, and the debits after it are judged without it.
#[test]
fn imp_035a_a_debit_refused_leaves_its_cash_to_the_next() {
    let mut acc = base_account();
    acc.record_deposit(entered("2024-03-01"), micro(100), None)
        .unwrap();
    let debits = day_debits(
        &mut acc,
        &[(micro(60), false), (micro(70), false), (micro(40), false)],
    );

    let rulings = acc.rule_day_debits(day("2024-03-01"), &debits);

    assert!(
        matches!(
            rulings.as_slice(),
            [
                None,
                Some(CashRuling::Refused(AccountError::InsufficientCash {
                    current_balance_micros: 40_000_000,
                    ..
                })),
                None,
            ]
        ),
        "{rulings:?}"
    );
}

// CSH-012 — eager seed: a fresh account gains a 0-balance cash holding and an
// upsert change; calling twice is idempotent.
#[test]
fn csh_012_seed_cash_holding_creates_zero_balance_holding() {
    let mut acc = base_account();
    assert!(
        !acc.holdings
            .iter()
            .any(|h| h.asset_id == acc.cash_asset_id()),
        "fresh account has no cash holding before seeding"
    );

    acc.seed_cash_holding();

    let cash = acc
        .holdings
        .iter()
        .find(|h| h.asset_id == acc.cash_asset_id())
        .expect("seed_cash_holding must create the cash holding");
    assert_eq!(cash.quantity, 0);
    assert_eq!(cash.average_price, 1_000_000, "cash VWAP is constant 1.0");
    assert!(
        acc.pending_changes.iter().any(|c| matches!(
            c,
            AccountChange::HoldingUpserted(h)
                if h.asset_id == acc.cash_asset_id() && h.quantity == 0
        )),
        "HoldingUpserted must be queued for the seeded cash holding"
    );

    // Idempotent — a second call does not add a duplicate.
    acc.seed_cash_holding();
    assert_eq!(
        acc.holdings
            .iter()
            .filter(|h| h.asset_id == acc.cash_asset_id())
            .count(),
        1
    );
}

// CSH-022 — Deposit creation: cash quantity rises by amount; AccountChanges
// include TransactionInserted (the deposit) + HoldingUpserted (cash).
#[test]
fn csh_022_deposit_emits_transaction_and_holding_changes() {
    let mut acc = base_account();
    let tx = acc
        .record_deposit(entered("2020-01-01"), 750_000_000, None)
        .unwrap()
        .clone();

    assert_eq!(acc.cash_holding_quantity(), 750_000_000);
    assert_eq!(tx.transaction_type, TransactionType::Deposit);
    assert_eq!(tx.total_amount, 750_000_000);
    assert!(
        acc.pending_changes.iter().any(|c| matches!(
            c,
            AccountChange::TransactionInserted(t) if t.id == tx.id
        )),
        "TransactionInserted must be queued for the deposit"
    );
    assert!(
        acc.pending_changes.iter().any(|c| matches!(
            c,
            AccountChange::HoldingUpserted(h)
                if h.asset_id == acc.cash_asset_id() && h.quantity == 750_000_000
        )),
        "HoldingUpserted must reflect the new cash balance"
    );
}

// CSH-023 — Deposit edit re-applies chronological replay; the cash holding
// reflects the new amount.
#[test]
fn csh_023_deposit_edit_replays_cash_holding() {
    let mut acc = base_account();
    let dep = acc
        .record_deposit(entered("2020-01-01"), 500_000_000, None)
        .unwrap()
        .clone();

    acc.correct_transaction(
        &dep.id,
        CorrectionTerms { date: entered("2020-01-01"), quantity: from_surface(900_000_000), unit_price: 1_000_000, exchange_rate: 1_000_000, fees: 0, total_amount: None, note: // total_amount (typed-total mode unused here)
        None },
    )
    .unwrap();

    assert_eq!(
        acc.cash_holding_quantity(),
        crate::shared::domain::quantity::from_surface(900_000_000),
        "edited deposit must drive the new cash balance"
    );
}

// CSH-024 — Deposit delete is rejected when the chronological replay would
// leave a remaining Withdrawal in violation of CSH-080.
#[test]
fn csh_024_deposit_delete_rejected_when_replay_would_overdraw() {
    let mut acc = base_account();
    let dep = acc
        .record_deposit(entered("2020-01-01"), 1_000_000_000, None)
        .unwrap()
        .clone();
    acc.record_withdrawal(entered("2020-02-01"), 800_000_000, None)
        .unwrap();

    let err = acc.cancel_transaction(&dep.id).unwrap_err();
    assert!(
        matches!(
            err.downcast_ref::<AccountError>(),
            Some(AccountError::InsufficientCash { .. })
        ),
        "expected InsufficientCash, got: {err}"
    );
}

// CSH-032 — Withdrawal creation: cash quantity decreases by amount; queues
// both TransactionInserted and HoldingUpserted changes.
#[test]
fn csh_032_withdrawal_emits_transaction_and_holding_changes() {
    let mut acc = cash_seeded_account();
    let opening = acc.cash_holding_quantity();
    let wtx = acc
        .record_withdrawal(entered("2020-02-01"), 250_000_000, None)
        .unwrap()
        .clone();

    assert_eq!(acc.cash_holding_quantity(), opening - 250_000_000);
    assert_eq!(wtx.transaction_type, TransactionType::Withdrawal);
    assert!(
        acc.pending_changes.iter().any(|c| matches!(
            c,
            AccountChange::TransactionInserted(t) if t.id == wtx.id
        )),
        "TransactionInserted must be queued for the withdrawal"
    );
    assert!(
        acc.pending_changes.iter().any(|c| matches!(
            c,
            AccountChange::HoldingUpserted(h) if h.asset_id == acc.cash_asset_id()
        )),
        "HoldingUpserted must be queued reflecting the new balance"
    );
}

// CSH-033 — Withdrawal edit re-applies replay; updated amount is reflected
// in the cash balance.
#[test]
fn csh_033_withdrawal_edit_replays_cash_holding() {
    let mut acc = cash_seeded_account();
    let opening = acc.cash_holding_quantity();
    let wtx = acc
        .record_withdrawal(entered("2020-02-01"), 200_000_000, None)
        .unwrap()
        .clone();
    acc.correct_transaction(
        &wtx.id,
        CorrectionTerms { date: entered("2020-02-01"), quantity: 500_000_000, unit_price: 1_000_000, exchange_rate: 1_000_000, fees: 0, total_amount: None, note: // total_amount (typed-total mode unused here)
        None },
    )
    .unwrap();
    assert_eq!(acc.cash_holding_quantity(), opening - 500_000_000);
}

// CSH-034 — Withdrawal delete only ever raises the running balance, so it
// never produces an InsufficientCash rejection.
#[test]
fn csh_034_withdrawal_delete_never_raises_insufficient_cash() {
    let mut acc = cash_seeded_account();
    let opening = acc.cash_holding_quantity();
    let wtx = acc
        .record_withdrawal(entered("2020-02-01"), 400_000_000, None)
        .unwrap()
        .clone();
    acc.cancel_transaction(&wtx.id)
        .expect("deleting a withdrawal must succeed — it can only raise the cash balance");
    assert_eq!(acc.cash_holding_quantity(), opening);
}

// CSH-040 — Purchase debits cash by total_amount alongside its asset-side effect.
#[test]
fn csh_040_purchase_debits_cash_by_total_amount() {
    let mut acc = cash_seeded_account();
    let opening = acc.cash_holding_quantity();
    // 2 units × 100 = 200 base; × exchange_rate 1.0 + fees 0 → total = 200.
    acc.buy_holding(TradeOp {
        asset_id: "asset-1".to_string(),
        date: entered("2024-01-01"),
        quantity: from_surface(micro(2)),
        unit_price: micro(100),
        exchange_rate: micro(1),
        fees: 0,
        total_amount: None,
        note: None,
    })
    .unwrap();
    assert_eq!(
        acc.cash_holding_quantity(),
        opening - micro(200),
        "purchase must debit cash by total_amount (qty×price)"
    );
}

// CSH-041 — Purchase eligibility: rejected with InsufficientCash when no
// Cash Holding exists or its balance < total_amount.
#[test]
fn csh_041_purchase_rejected_with_insufficient_cash() {
    let mut acc = base_account(); // no cash deposit at all
    let err = acc
        .buy_holding(TradeOp {
            asset_id: "asset-1".to_string(),
            date: entered("2024-01-01"),
            quantity: from_surface(micro(1)),
            unit_price: micro(100),
            exchange_rate: micro(1),
            fees: 0,
            total_amount: None,
            note: None,
        })
        .unwrap_err();
    assert!(
        matches!(
            err.downcast_ref::<AccountError>(),
            Some(AccountError::InsufficientCash { .. })
        ),
        "expected InsufficientCash, got: {err}"
    );
}

// CSH-042 — Purchase edit re-runs the chronological replay; an edit that
// would leave a later cash-debit in violation is rejected.
#[test]
fn csh_042_purchase_edit_rejected_when_replay_would_overdraw() {
    // Start with a tight cash budget so the edit pushes us over.
    let mut acc = base_account();
    acc.record_deposit(entered("2020-01-01"), micro(300), None)
        .unwrap();
    let buy_tx = acc
        .buy_holding(TradeOp {
            asset_id: "asset-1".to_string(),
            date: entered("2024-01-01"),
            quantity: from_surface(micro(1)),
            unit_price: micro(100),
            exchange_rate: micro(1),
            fees: 0,
            total_amount: None,
            note: None,
        })
        .unwrap()
        .clone();
    // Re-edit to require 500 EUR — only 300 is available.
    let err = acc
        .correct_transaction(
            &buy_tx.id,
            CorrectionTerms { date: entered("2024-01-01"), quantity: from_surface(micro(5)), unit_price: micro(100), exchange_rate: micro(1), fees: 0, total_amount: None, note: // total_amount (typed-total mode unused here)
            None },
        )
        .unwrap_err();
    assert!(
        matches!(
            err.downcast_ref::<AccountError>(),
            Some(AccountError::InsufficientCash { .. })
        ),
        "expected InsufficientCash on overspending edit, got: {err}"
    );
}

// CSH-043 — Purchase delete returns cash; never violates CSH-080.
#[test]
fn csh_043_purchase_delete_returns_cash() {
    let mut acc = cash_seeded_account();
    let pre = acc.cash_holding_quantity();
    let buy_tx = acc
        .buy_holding(TradeOp {
            asset_id: "asset-1".to_string(),
            date: entered("2024-01-01"),
            quantity: from_surface(micro(2)),
            unit_price: micro(100),
            exchange_rate: micro(1),
            fees: 0,
            total_amount: None,
            note: None,
        })
        .unwrap()
        .clone();
    assert_eq!(acc.cash_holding_quantity(), pre - micro(200));
    acc.cancel_transaction(&buy_tx.id).unwrap();
    assert_eq!(
        acc.cash_holding_quantity(),
        pre,
        "deleting the buy must restore cash to its pre-buy balance"
    );
}

// CSH-050 — Sell credits cash and lazy-creates the Cash Holding when this
// is the first cash-affecting transaction (no prior Deposit).
#[test]
fn csh_050_sell_credits_cash_and_lazy_creates_holding() {
    // Seed a holding directly via open_holding so we can sell without the
    // CSH-041 cash-prerequisite of a Deposit.
    let mut acc = base_account();
    acc.open_holding(
        "asset-1".to_string(),
        entered("2024-01-01"),
        from_surface(micro(10)),
        micro(1_000),
        1_000_000,
    )
    .unwrap();
    assert_eq!(acc.cash_holding_quantity(), 0, "no cash before the sell");

    acc.sell_holding(TradeOp {
        asset_id: "asset-1".to_string(),
        date: entered("2024-06-01"),
        quantity: from_surface(micro(2)),
        unit_price: micro(150),
        exchange_rate: micro(1),
        fees: 0,
        total_amount: None,
        note: None,
    })
    .unwrap();

    // Sell of 2 × 150 = 300 credits cash by total_amount.
    assert_eq!(
        acc.cash_holding_quantity(),
        micro(300),
        "sell must credit cash by total_amount and lazy-create the holding"
    );
}

// CSH-080 — InsufficientCash payload's current_balance_micros equals the
// cash holding's balance immediately before the rejected mutation would have
// applied (so the FE can render it without a follow-up fetch).
#[test]
fn csh_080_insufficient_cash_payload_carries_pre_mutation_balance() {
    let mut acc = base_account();
    acc.record_deposit(entered("2020-01-01"), 300_000_000, None)
        .unwrap();
    // Withdrawal of 500 against a balance of 300 → reject with current=300.
    let err = acc
        .record_withdrawal(entered("2020-02-01"), 500_000_000, None)
        .unwrap_err();
    match err {
        AccountError::InsufficientCash {
            current_balance_micros,
            currency,
        } => {
            assert_eq!(current_balance_micros, 300_000_000);
            assert_eq!(currency, "EUR");
        }
        other => panic!("expected InsufficientCash{{300_000_000, EUR}}, got: {other:?}"),
    }
}

/// A purchase of one unit of `asset` at `price` on `date`.
fn buy_one(acc: &mut Account, asset: &str, date: &str, price: i64) {
    acc.buy_holding(TradeOp {
        asset_id: asset.to_string(),
        date: entered(date),
        quantity: from_surface(micro(1)),
        unit_price: price,
        exchange_rate: micro(1),
        fees: 0,
        total_amount: None,
        note: None,
    })
    .unwrap();
}

// CSH-082 — within a day every credit comes before every debit, whichever was entered
// first: a deposit entered after a purchase of its day funds it once the earlier
// deposit is removed.
#[test]
fn csh_082_a_days_deposit_entered_after_a_purchase_funds_it() {
    let mut acc = base_account();
    let first = acc
        .record_deposit(entered("2024-03-01"), micro(100), None)
        .unwrap();
    buy_one(&mut acc, "asset-1", "2024-03-01", micro(100));
    acc.record_deposit(entered("2024-03-01"), micro(100), None)
        .unwrap();

    acc.cancel_transaction(&first.id)
        .expect("the day's later deposit funds the purchase");

    assert_eq!(acc.cash_holding_quantity(), 0);
}

// CSH-082 — a sale's proceeds are a credit of their day: they fund a purchase entered
// before the sale.
#[test]
fn csh_082_a_days_sale_funds_a_purchase_entered_before_it() {
    let mut acc = base_account();
    acc.open_holding(
        "asset-1".to_string(),
        entered("2024-01-01"),
        from_surface(micro(10)),
        micro(1_000),
        1_000_000,
    )
    .unwrap();
    let deposit = acc
        .record_deposit(entered("2024-03-01"), micro(100), None)
        .unwrap();
    buy_one(&mut acc, "asset-2", "2024-03-01", micro(100));
    acc.sell_holding(TradeOp {
        asset_id: "asset-1".to_string(),
        date: entered("2024-03-01"),
        quantity: from_surface(micro(2)),
        unit_price: micro(150),
        exchange_rate: micro(1),
        fees: 0,
        total_amount: None,
        note: None,
    })
    .unwrap();

    acc.cancel_transaction(&deposit.id)
        .expect("the day's sale funds the purchase");

    assert_eq!(acc.cash_holding_quantity(), micro(200));
}

// CSH-080 / CSH-082 — the cash is short only when a day would end below zero; the
// refusal names the cash before the debit that cannot be covered, the day's credits in.
#[test]
fn csh_082_a_day_that_would_end_below_zero_is_refused() {
    let mut acc = base_account();
    let before = acc
        .record_deposit(entered("2024-03-01"), micro(200), None)
        .unwrap();
    acc.record_withdrawal(entered("2024-03-02"), micro(120), None)
        .unwrap();
    acc.record_deposit(entered("2024-03-02"), micro(50), None)
        .unwrap();

    let refused = acc.cancel_transaction(&before.id).unwrap_err();

    assert!(
        matches!(
            refused.downcast_ref::<AccountError>(),
            Some(AccountError::InsufficientCash {
                current_balance_micros: 50_000_000,
                ..
            })
        ),
        "{refused:?}"
    );
    assert_eq!(acc.cash_holding_quantity(), micro(130));
}

// CSH-031 — a withdrawal is judged on its date: the cash a later deposit brings does
// not cover it.
#[test]
fn csh_031_a_withdrawal_dated_before_the_deposit_is_refused() {
    let mut acc = base_account();
    acc.record_deposit(entered("2024-03-10"), micro(100), None)
        .unwrap();

    let refused = acc
        .record_withdrawal(entered("2024-03-05"), micro(50), None)
        .unwrap_err();

    assert!(
        matches!(
            refused,
            AccountError::InsufficientCash {
                current_balance_micros: 0,
                ..
            }
        ),
        "{refused:?}"
    );
    assert_eq!(acc.cash_holding_quantity(), micro(100));
}

// CSH-031 / CSH-080 — a withdrawal dated back that leaves a later day short is refused,
// with the cash before that day's debit.
#[test]
fn csh_031_a_withdrawal_dated_back_cannot_leave_a_later_day_short() {
    let mut acc = base_account();
    acc.record_deposit(entered("2024-03-01"), micro(100), None)
        .unwrap();
    acc.record_withdrawal(entered("2024-03-10"), micro(80), None)
        .unwrap();

    let refused = acc
        .record_withdrawal(entered("2024-03-05"), micro(50), None)
        .unwrap_err();

    assert!(
        matches!(
            refused,
            AccountError::InsufficientCash {
                current_balance_micros: 50_000_000,
                ..
            }
        ),
        "{refused:?}"
    );
    assert_eq!(acc.cash_holding_quantity(), micro(20));
}

// CSH-082A — a debit is judged with what is recorded: a purchase only a deposit of its
// day not yet recorded would fund is refused, and taken once the deposit is recorded.
#[test]
fn csh_082a_a_purchase_waits_for_the_deposit_of_its_day() {
    let mut unfunded = base_account();
    unfunded.seed_cash_holding();
    let refused = unfunded.buy_holding(TradeOp {
        asset_id: "asset-1".to_string(),
        date: entered("2024-03-01"),
        quantity: from_surface(micro(1)),
        unit_price: micro(100),
        exchange_rate: micro(1),
        fees: 0,
        total_amount: None,
        note: None,
    });
    assert!(refused.is_err());

    let mut acc = base_account();
    acc.record_deposit(entered("2024-03-01"), micro(100), None)
        .unwrap();
    buy_one(&mut acc, "asset-1", "2024-03-01", micro(100));

    assert_eq!(acc.cash_holding_quantity(), 0);
}

// CSH-051 — Sell delete triggers replay across both the sold-asset holding
// and the Cash Holding; cash returns to its pre-sell balance.
#[test]
fn csh_051_sell_delete_replays_cash_holding() {
    let mut acc = base_account();
    acc.open_holding(
        "asset-1".to_string(),
        entered("2024-01-01"),
        from_surface(micro(10)),
        micro(1_000),
        1_000_000,
    )
    .unwrap();
    let sell_tx = acc
        .sell_holding(TradeOp {
            asset_id: "asset-1".to_string(),
            date: entered("2024-06-01"),
            quantity: from_surface(micro(2)),
            unit_price: micro(150),
            exchange_rate: micro(1),
            fees: 0,
            total_amount: None,
            note: None,
        })
        .unwrap()
        .clone();
    assert_eq!(acc.cash_holding_quantity(), micro(300));

    acc.cancel_transaction(&sell_tx.id).unwrap();

    // After the sell is gone, no cash-affecting tx remains → cash holding
    // cleared per CSH-013.
    assert_eq!(
        acc.cash_holding_quantity(),
        0,
        "deleting the only cash-affecting tx must reset cash to 0"
    );
}

// --- apply_deposit / apply_cash_debit aggregate-method tests ---
// These cover the new aggregate-level entry points directly. CSH-021/CSH-031
// (AmountNotPositive) cases stay in the record_* wrapper tests since that
// framing lives in the wrapper, not in apply_*.

// CSH-022 — apply_deposit pushes to history, queues TransactionInserted,
// and replays the cash holding (lazy-creates per CSH-012).
#[test]
fn apply_deposit_pushes_tx_and_replays_cash_holding() {
    let mut acc = base_account();
    let tx = Transaction::new_deposit(
        acc.id.clone(),
        acc.cash_asset_id(),
        entered("2020-01-01"),
        micro(500),
        None,
    )
    .unwrap();
    let returned = acc.apply_deposit(tx.clone()).unwrap();
    assert_eq!(returned.id, tx.id);
    assert_eq!(acc.transactions.len(), 1);
    assert_eq!(acc.cash_holding_quantity(), micro(500));
    assert!(acc
        .pending_changes
        .iter()
        .any(|c| matches!(c, AccountChange::TransactionInserted(_))));
}

// CSH-080 — apply_cash_debit rejects when current cash balance is below the
// requested amount, and the rejected transaction is NOT left in
// self.transactions (eligibility runs before any mutation).
#[test]
fn apply_cash_debit_rejects_when_insufficient_cash() {
    let mut acc = base_account();
    // No deposit → cash balance is 0.
    let tx = Transaction::new_withdrawal(
        acc.id.clone(),
        acc.cash_asset_id(),
        entered("2020-01-01"),
        micro(100),
        None,
    )
    .unwrap();
    let err = acc.apply_cash_debit(tx).unwrap_err();
    assert!(
        matches!(
            err,
            AccountError::InsufficientCash {
                current_balance_micros: 0,
                ..
            }
        ),
        "expected InsufficientCash{{0,…}}, got: {err:?}"
    );
    assert!(acc.transactions.is_empty(), "rejected tx must not be kept");
}

// CSH-080 — apply_cash_debit succeeds when balance >= requested amount and
// the new running balance is reflected by the cash holding.
#[test]
fn apply_cash_debit_succeeds_when_balance_sufficient() {
    let mut acc = cash_seeded_account();
    let before = acc.cash_holding_quantity();
    let tx = Transaction::new_withdrawal(
        acc.id.clone(),
        acc.cash_asset_id(),
        entered("2020-02-01"),
        micro(200),
        None,
    )
    .unwrap();
    acc.apply_cash_debit(tx).unwrap();
    assert_eq!(acc.cash_holding_quantity(), before - micro(200));
}

// -------------------------------------------------------------------------
// DIV-023 / DIV-024 — apply_dividend aggregate-root method
// -------------------------------------------------------------------------

// DIV-023 — apply_dividend credits the cash holding by total_amount and
// lazy-creates the Cash Holding when absent (first cash event, CSH-012).
#[test]
fn div_023_apply_dividend_credits_cash_and_lazy_creates_holding() {
    let mut acc = base_account();
    // Open a non-cash position so the paying asset has a holding.
    acc.open_holding(
        "asset-aapl".to_string(),
        entered("2024-01-01"),
        from_surface(micro(10)),
        micro(1_000),
        1_000_000,
    )
    .unwrap();
    assert_eq!(
        acc.cash_holding_quantity(),
        0,
        "no cash before the dividend"
    );

    let tx = Transaction::dividend(
        acc.id.clone(),
        "asset-aapl".to_string(),
        PaymentTerms::new(
            entered("2024-06-15"),
            micro(200),
            PaidIn::new(
                "EUR", // 200 in asset ccy, rate=1 → 200 account ccy
                1_000_000,
            ),
            None,
        ),
    )
    .unwrap();
    acc.apply_dividend(tx.clone()).unwrap();

    assert_eq!(
        acc.cash_holding_quantity(),
        micro(200),
        "dividend must credit cash by total_amount"
    );
}

// DIV-024 — apply_dividend does NOT change the paying asset's holding
// quantity, average_price, or total_realized_pnl.
#[test]
fn div_024_apply_dividend_leaves_paying_asset_holding_unchanged() {
    let mut acc = base_account();
    acc.open_holding(
        "asset-aapl".to_string(),
        entered("2024-01-01"),
        from_surface(micro(10)),
        micro(1_000),
        1_000_000,
    )
    .unwrap();
    let holding_before = acc
        .holdings
        .iter()
        .find(|h| h.asset_id == "asset-aapl")
        .unwrap()
        .clone();

    let tx = Transaction::dividend(
        acc.id.clone(),
        "asset-aapl".to_string(),
        PaymentTerms::new(
            entered("2024-06-15"),
            micro(200),
            PaidIn::new("EUR", 1_000_000),
            None,
        ),
    )
    .unwrap();
    acc.apply_dividend(tx).unwrap();

    let holding_after = acc
        .holdings
        .iter()
        .find(|h| h.asset_id == "asset-aapl")
        .unwrap();
    assert_eq!(
        holding_after.quantity, holding_before.quantity,
        "dividend must not change paying asset quantity"
    );
    assert_eq!(
        holding_after.average_price, holding_before.average_price,
        "dividend must not change paying asset average_price"
    );
    assert_eq!(
        holding_after.total_realized_pnl, holding_before.total_realized_pnl,
        "dividend must not change paying asset realized_pnl"
    );
}

// DIV-023 — apply_dividend queues TransactionInserted and HoldingUpserted
// (for the cash holding) in pending_changes — no change for paying asset.
#[test]
fn div_023_apply_dividend_queues_correct_pending_changes() {
    let mut acc = base_account();
    acc.open_holding(
        "asset-aapl".to_string(),
        entered("2024-01-01"),
        from_surface(micro(10)),
        micro(1_000),
        1_000_000,
    )
    .unwrap();
    acc.pending_changes.clear(); // isolate from open_holding changes

    let tx = Transaction::dividend(
        acc.id.clone(),
        "asset-aapl".to_string(),
        PaymentTerms::new(
            entered("2024-06-15"),
            micro(200),
            PaidIn::new("EUR", 1_000_000),
            None,
        ),
    )
    .unwrap();
    let tx_id = tx.id.clone();
    acc.apply_dividend(tx).unwrap();

    assert!(
        acc.pending_changes.iter().any(|c| matches!(
            c,
            AccountChange::TransactionInserted(t) if t.id == tx_id
        )),
        "TransactionInserted must be queued for the dividend"
    );
    assert!(
        acc.pending_changes.iter().any(|c| matches!(
            c,
            AccountChange::HoldingUpserted(h) if h.asset_id == acc.cash_asset_id()
        )),
        "HoldingUpserted must be queued for the cash holding"
    );
    // No HoldingUpserted for the paying asset
    assert!(
        !acc.pending_changes.iter().any(|c| matches!(
            c,
            AccountChange::HoldingUpserted(h) if h.asset_id == "asset-aapl"
        )),
        "paying asset holding must NOT be updated by a dividend"
    );
}

// DIV-023 — replay across mixed transactions: Deposit → Dividend → Withdrawal.
// Cash after: deposit(500) + dividend(200) - withdrawal(300) = 400.
#[test]
fn div_023_replay_with_mixed_transactions_including_dividend() {
    let mut acc = base_account();
    acc.open_holding(
        "asset-aapl".to_string(),
        entered("2024-01-01"),
        from_surface(micro(10)),
        micro(1_000),
        1_000_000,
    )
    .unwrap();
    acc.record_deposit(entered("2024-03-01"), micro(500), None)
        .unwrap();

    let div_tx = Transaction::dividend(
        acc.id.clone(),
        "asset-aapl".to_string(),
        PaymentTerms::new(
            entered("2024-06-01"),
            micro(200),
            PaidIn::new("EUR", 1_000_000),
            None,
        ),
    )
    .unwrap();
    acc.apply_dividend(div_tx).unwrap();
    assert_eq!(
        acc.cash_holding_quantity(),
        micro(700),
        "deposit(500) + dividend(200) = 700"
    );

    acc.record_withdrawal(entered("2024-09-01"), micro(300), None)
        .unwrap();
    assert_eq!(
        acc.cash_holding_quantity(),
        micro(400),
        "deposit(500) + dividend(200) - withdrawal(300) = 400"
    );
}

// DIV-041 — deleting a dividend removes its cash credit; if the running
// balance would go strictly negative for a later debit, InsufficientCash
// is returned. (cancel_transaction must handle Dividend type in replay.)
#[test]
fn div_041_cancel_dividend_rejects_when_replay_would_overdraw() {
    let mut acc = base_account();
    acc.open_holding(
        "asset-aapl".to_string(),
        entered("2024-01-01"),
        from_surface(micro(10)),
        micro(1_000),
        1_000_000,
    )
    .unwrap();
    // Deposit 100, dividend 50 → cash = 150; then withdraw 120.
    acc.record_deposit(entered("2024-03-01"), micro(100), None)
        .unwrap();
    let div_tx = Transaction::dividend(
        acc.id.clone(),
        "asset-aapl".to_string(),
        PaymentTerms::new(
            entered("2024-04-01"),
            micro(50),
            PaidIn::new("EUR", 1_000_000),
            None,
        ),
    )
    .unwrap();
    let div_id = div_tx.id.clone();
    acc.apply_dividend(div_tx).unwrap();
    acc.record_withdrawal(entered("2024-06-01"), micro(120), None)
        .unwrap();
    // Cash = 100 + 50 - 120 = 30. Cancelling the dividend would replay as
    // 100 - 120 = -20 → InsufficientCash.
    let err = acc.cancel_transaction(&div_id).unwrap_err();
    assert!(
        matches!(
            err.downcast_ref::<AccountError>(),
            Some(AccountError::InsufficientCash { .. })
        ),
        "expected InsufficientCash when cancelling dividend would overdraw, got: {err}"
    );
}

// DIV-040 / DIV-045B (#774) — a dividend already dated before its asset was first held
// (a ledger already so) is judged on its new date when it is corrected;
// another one left so does not refuse a change to another transaction.
#[test]
fn div_040_a_dividend_already_before_any_holding_is_judged_on_its_new_date() {
    let mut acc = base_account();
    let opening = acc
        .open_holding(
            "asset-aapl".to_string(),
            entered("2024-03-01"),
            from_surface(micro(10)),
            micro(1_000),
            1_000_000,
        )
        .unwrap()
        .id
        .clone();
    let mut early = Vec::new();
    for date in ["2024-01-10", "2024-01-20"] {
        let dividend = Transaction::dividend(
            acc.id.clone(),
            "asset-aapl".to_string(),
            PaymentTerms::new(entered(date), micro(5), PaidIn::new("EUR", 1_000_000), None),
        )
        .unwrap();
        early.push(dividend.id.clone());
        acc.apply_dividend(dividend).unwrap();
    }
    let move_to = |acc: &mut Account, id: &str, date: &str, quantity: i64, price: i64| {
        acc.correct_transaction(
            id,
            CorrectionTerms {
                date: entered(date),
                quantity,
                unit_price: price,
                exchange_rate: 1_000_000,
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .map(|_| ())
    };
    let pay_on = |acc: &mut Account, id: &str, date: &str| {
        let terms = PaymentTerms::new(entered(date), micro(5), PaidIn::new("EUR", 1_000_000), None);
        acc.correct_payment(id, terms).map(|_| ())
    };

    let refused = pay_on(&mut acc, &early[0], "2024-02-01").unwrap_err();
    assert!(
        matches!(
            refused.downcast_ref::<AccountError>(),
            Some(AccountError::DividendBeforeHolding)
        ),
        "{refused}"
    );
    pay_on(&mut acc, &early[0], "2024-04-01").expect("after the first holding");
    // DIV-045B — the second dividend, still before any holding, refuses nothing.
    move_to(
        &mut acc,
        &opening,
        "2024-03-15",
        from_surface(micro(10)),
        micro(100),
    )
    .expect("another transaction's change");
}

// DIV-040 — correcting a dividend recomputes total_amount from the new
// amount (held in `dividend_amount`) and exchange_rate; the cash holding then
// reflects the corrected account-currency credit on replay.
#[test]
fn div_040_correct_dividend_recomputes_total_and_cash() {
    let mut acc = base_account();
    acc.open_holding(
        "asset-aapl".to_string(),
        entered("2024-01-01"),
        from_surface(micro(10)),
        micro(1_000),
        1_000_000,
    )
    .unwrap();
    let div_tx = Transaction::dividend(
        acc.id.clone(),
        "asset-aapl".to_string(),
        PaymentTerms::new(
            entered("2024-06-15"),
            micro(200),
            PaidIn::new("USD", 1_000_000), // 200 at rate 1 → 200 account ccy
            None,
        ),
    )
    .unwrap();
    let div_id = div_tx.id.clone();
    acc.apply_dividend(div_tx).unwrap();
    assert_eq!(
        acc.cash_holding_quantity(),
        micro(200),
        "cash credited 200 before correction"
    );

    // Correct to 300 in asset ccy at rate 2 → 600 account ccy.
    acc.correct_payment(
        &div_id,
        PaymentTerms::new(
            entered("2024-06-15"),
            micro(300),
            PaidIn::new("USD", 2_000_000),
            None,
        ),
    )
    .unwrap();

    let corrected = acc.transactions.iter().find(|t| t.id == div_id).unwrap();
    assert_eq!(
        corrected.total_amount,
        micro(600),
        "DIV-040: dividend total_amount = amount(300) × rate(2)"
    );
    assert_eq!(
        acc.cash_holding_quantity(),
        micro(600),
        "cash holding reflects the corrected dividend credit on replay"
    );
}

// DIV-022 (#465) — a correction to an amount that, converted, floors to nothing is
// refused, and the dividend stays as it was.
#[test]
fn div_022_a_correction_to_an_amount_that_converts_to_nothing_is_refused() {
    let mut acc = base_account();
    acc.open_holding(
        "asset-aapl".to_string(),
        entered("2024-01-01"),
        from_surface(micro(10)),
        micro(1_000),
        1_000_000,
    )
    .unwrap();
    let div_tx = Transaction::dividend(
        acc.id.clone(),
        "asset-aapl".to_string(),
        PaymentTerms::new(
            entered("2024-06-15"),
            micro(200),
            PaidIn::new("EUR", 1_000_000),
            None,
        ),
    )
    .unwrap();
    let div_id = div_tx.id.clone();
    acc.apply_dividend(div_tx).unwrap();

    // One micro at a rate of 0.5 floors to nothing in the account's currency.
    let terms = PaymentTerms::new(entered("2024-06-15"), 1, PaidIn::new("USD", 500_000), None);
    let refused = acc.correct_payment(&div_id, terms).map(|_| ());

    assert!(
        matches!(
            refused.map_err(|e| e.downcast::<AccountError>()),
            Err(Ok(AccountError::TotalAmountNotPositive))
        ),
        "refused as converting to nothing"
    );
    assert_eq!(acc.cash_holding_quantity(), micro(200), "nothing changed");
}

// -------------------------------------------------------------------------
// FSD-022/023/024/027/028/040/041 — apply_free_shares aggregate-root method
// -------------------------------------------------------------------------

// FSD-022a/023 — apply_free_shares increases holding quantity by distributed
// amount; cost basis is unchanged so the average price (VWAP) dilutes.
// Setup: buy 10 units at 100 each → cost_basis = 1000, VWAP = 100.
// Record 5 free shares → quantity = 15, cost_basis still = 1000, VWAP = 1000/15 ≈ 66.67.
#[test]
fn fsd_022_apply_free_shares_increases_quantity_and_dilutes_vwap() {
    // FSD-022 — holding.quantity += distributed_quantity
    // FSD-023 — cost basis unchanged; VWAP = cost_basis / new_quantity
    let mut acc = cash_seeded_account();
    // Buy 10 units @ 100 → total = 1_000, VWAP = 100
    acc.buy_holding(TradeOp {
        asset_id: "asset-xyz".to_string(),
        date: entered("2024-01-01"),
        quantity: from_surface(micro(10)),
        unit_price: micro(100),
        exchange_rate: micro(1),
        fees: 0,
        total_amount: None,
        note: None,
    })
    .unwrap();
    let holding_before = acc
        .holdings
        .iter()
        .find(|h| h.asset_id == "asset-xyz")
        .unwrap()
        .clone();
    let cost_basis_before =
        holding_before.quantity as i128 * holding_before.average_price as i128 / 100_000_000;

    // Record 5 free shares at zero cost (FSD-022a, FSD-023)
    let tx = Transaction::free_shares(
        acc.id.clone(),
        "asset-xyz".to_string(),
        entered("2024-06-15"),
        from_surface(micro(5)),
        None,
    )
    .unwrap();
    acc.apply_free_shares(tx).unwrap();

    let holding_after = acc
        .holdings
        .iter()
        .find(|h| h.asset_id == "asset-xyz")
        .unwrap();

    // FSD-022a — quantity must increase by the distributed amount
    assert_eq!(
        holding_after.quantity,
        crate::shared::domain::quantity::from_surface(micro(15)),
        "quantity must increase from 10 to 15 after free-share distribution"
    );

    // FSD-023 — underlying cost unchanged → VWAP dilutes to the exact floored
    // value (TRX-026 floor convention; the derived display cost may round down
    // by < 1 micro-unit per share).
    let expected_diluted_vwap =
        (cost_basis_before * 100_000_000 / holding_after.quantity as i128) as i64;
    assert_eq!(
        holding_after.average_price, expected_diluted_vwap,
        "average price must equal floor(cost_basis / new_quantity) after free-share distribution"
    );
    // VWAP = cost_basis_before / new_quantity; must be strictly less than before
    assert!(
        holding_after.average_price < holding_before.average_price,
        "average price must dilute after free-share distribution"
    );
}

// FSD-022d — apply_free_shares does NOT touch the Cash Holding.
#[test]
fn fsd_022d_apply_free_shares_leaves_cash_holding_unchanged() {
    // FSD-022d — a free-share distribution has no cash leg
    let mut acc = cash_seeded_account();
    acc.buy_holding(TradeOp {
        asset_id: "asset-xyz".to_string(),
        date: entered("2024-01-01"),
        quantity: from_surface(micro(10)),
        unit_price: micro(100),
        exchange_rate: micro(1),
        fees: 0,
        total_amount: None,
        note: None,
    })
    .unwrap();
    let cash_before = acc.cash_holding_quantity();

    let tx = Transaction::free_shares(
        acc.id.clone(),
        "asset-xyz".to_string(),
        entered("2024-06-15"),
        from_surface(micro(5)),
        None,
    )
    .unwrap();
    acc.apply_free_shares(tx).unwrap();

    assert_eq!(
        acc.cash_holding_quantity(),
        cash_before,
        "cash holding must be unchanged after free-share distribution (FSD-022d)"
    );
}

// FSD-022 — apply_free_shares queues TransactionInserted and HoldingUpserted
// for the distributing asset; no HoldingUpserted for the cash asset.
#[test]
fn fsd_022_apply_free_shares_queues_correct_pending_changes() {
    // FSD-022c — TransactionInserted must be queued for the distributing asset
    // FSD-022d — no cash change emitted
    let mut acc = cash_seeded_account();
    acc.buy_holding(TradeOp {
        asset_id: "asset-xyz".to_string(),
        date: entered("2024-01-01"),
        quantity: from_surface(micro(10)),
        unit_price: micro(100),
        exchange_rate: micro(1),
        fees: 0,
        total_amount: None,
        note: None,
    })
    .unwrap();
    acc.pending_changes.clear(); // isolate from buy changes

    let tx = Transaction::free_shares(
        acc.id.clone(),
        "asset-xyz".to_string(),
        entered("2024-06-15"),
        from_surface(micro(5)),
        None,
    )
    .unwrap();
    let tx_id = tx.id.clone();
    acc.apply_free_shares(tx).unwrap();

    assert!(
        acc.pending_changes.iter().any(|c| matches!(
            c,
            AccountChange::TransactionInserted(t) if t.id == tx_id
        )),
        "TransactionInserted must be queued for the free-shares transaction"
    );
    assert!(
        acc.pending_changes.iter().any(|c| matches!(
            c,
            AccountChange::HoldingUpserted(h) if h.asset_id == "asset-xyz"
        )),
        "HoldingUpserted must be queued for the distributing asset"
    );
    // FSD-022d — no holding change for the Cash Asset
    assert!(
        !acc.pending_changes.iter().any(|c| matches!(
            c,
            AccountChange::HoldingUpserted(h) if h.asset_id == acc.cash_asset_id()
        )),
        "cash holding must NOT be updated by a free-share distribution (FSD-022d)"
    );
}

// SPL-020 — apply_split rescales quantity by the factor and preserves the
// cost basis: the VWAP numerator is untouched, so the average rescales.
#[test]
fn spl_020_split_rescales_quantity_and_preserves_cost_basis() {
    let mut acc = cash_seeded_account();
    acc.buy_holding(TradeOp {
        asset_id: "asset-xyz".to_string(),
        date: entered("2024-01-01"),
        quantity: from_surface(micro(10)),
        unit_price: micro(100),
        exchange_rate: micro(1),
        fees: 0,
        total_amount: None,
        note: None,
    })
    .unwrap();

    // 20-for-1 split: 10 units @ 100 → 200 units @ 5, basis 1 000 unchanged.
    let tx = Transaction::split(
        acc.id.clone(),
        "asset-xyz".to_string(),
        entered("2024-06-15"),
        micro(20),
        None,
    )
    .unwrap();
    acc.apply_split(tx).unwrap();

    let h = acc
        .holdings
        .iter()
        .find(|h| h.asset_id == "asset-xyz")
        .unwrap();
    assert_eq!(
        h.quantity,
        crate::shared::domain::quantity::from_surface(micro(200))
    );
    assert_eq!(h.average_price, micro(5));
    assert_eq!(
        h.quantity as i128 * h.average_price as i128 / 100_000_000,
        1_000_000_000
    );
}

// SPL-020 — a reverse split concentrates the average by the same mechanics.
#[test]
fn spl_020_reverse_split_concentrates_average() {
    let mut acc = cash_seeded_account();
    acc.buy_holding(TradeOp {
        asset_id: "asset-xyz".to_string(),
        date: entered("2024-01-01"),
        quantity: from_surface(micro(10)),
        unit_price: micro(100),
        exchange_rate: micro(1),
        fees: 0,
        total_amount: None,
        note: None,
    })
    .unwrap();

    // 1-for-10 reverse split (factor ×0.1): 10 units @ 100 → 1 unit @ 1 000.
    let tx = Transaction::split(
        acc.id.clone(),
        "asset-xyz".to_string(),
        entered("2024-06-15"),
        100_000,
        None,
    )
    .unwrap();
    acc.apply_split(tx).unwrap();

    let h = acc
        .holdings
        .iter()
        .find(|h| h.asset_id == "asset-xyz")
        .unwrap();
    assert_eq!(
        h.quantity,
        crate::shared::domain::quantity::from_surface(micro(1))
    );
    assert_eq!(h.average_price, micro(1000));
}

// SPL-020 — a sell after the split consumes the rescaled average price.
#[test]
fn spl_020_sell_after_split_realizes_pnl_on_rescaled_average() {
    let mut acc = cash_seeded_account();
    acc.buy_holding(TradeOp {
        asset_id: "asset-xyz".to_string(),
        date: entered("2024-01-01"),
        quantity: from_surface(micro(10)),
        unit_price: micro(100),
        exchange_rate: micro(1),
        fees: 0,
        total_amount: None,
        note: None,
    })
    .unwrap();
    let tx = Transaction::split(
        acc.id.clone(),
        "asset-xyz".to_string(),
        entered("2024-02-01"),
        micro(2),
        None,
    )
    .unwrap();
    acc.apply_split(tx).unwrap();

    // 20 units @ avg 50; sell 10 @ 60 → pnl = 600 − 500 = 100.
    let sell = acc
        .sell_holding(TradeOp {
            asset_id: "asset-xyz".to_string(),
            date: entered("2024-03-01"),
            quantity: from_surface(micro(10)),
            unit_price: micro(60),
            exchange_rate: micro(1),
            fees: 0,
            total_amount: None,
            note: None,
        })
        .unwrap()
        .clone();
    assert_eq!(sell.realized_pnl, Some(micro(100)));
}

// SPL-012 — a split on a fully sold (closed) position is rejected.
#[test]
fn spl_012_split_on_closed_position_is_rejected() {
    let mut acc = cash_seeded_account();
    acc.buy_holding(TradeOp {
        asset_id: "asset-xyz".to_string(),
        date: entered("2024-01-01"),
        quantity: from_surface(micro(5)),
        unit_price: micro(100),
        exchange_rate: micro(1),
        fees: 0,
        total_amount: None,
        note: None,
    })
    .unwrap();
    acc.sell_holding(TradeOp {
        asset_id: "asset-xyz".to_string(),
        date: entered("2024-02-01"),
        quantity: from_surface(micro(5)),
        unit_price: micro(110),
        exchange_rate: micro(1),
        fees: 0,
        total_amount: None,
        note: None,
    })
    .unwrap();

    let tx = Transaction::split(
        acc.id.clone(),
        "asset-xyz".to_string(),
        entered("2024-03-01"),
        micro(2),
        None,
    )
    .unwrap();
    let err = acc.apply_split(tx).unwrap_err();
    assert!(
        err.downcast_ref::<AccountError>()
            .map(|e| matches!(e, AccountError::ClosedPosition))
            .unwrap_or(false),
        "expected ClosedPosition, got: {err}"
    );
}

// SPL-012 — the cash line cannot be split.
#[test]
fn spl_012_split_on_cash_line_is_rejected() {
    let mut acc = cash_seeded_account();
    let tx = Transaction::split(
        acc.id.clone(),
        acc.cash_asset_id(),
        entered("2024-03-01"),
        micro(2),
        None,
    )
    .unwrap();
    let err = acc.apply_split(tx).unwrap_err();
    assert!(
        err.downcast_ref::<AccountError>()
            .map(|e| matches!(e, AccountError::SplitOnCashAsset))
            .unwrap_or(false),
        "expected SplitOnCashAsset, got: {err}"
    );
}

// SPL-021 — a reverse split that floors an open position to zero is rejected.
#[test]
fn spl_021_collapsing_reverse_split_is_rejected() {
    let mut acc = cash_seeded_account();
    // Hold 0.005 units; a ×0.000001 reverse split would floor to 0.
    acc.buy_holding(TradeOp {
        asset_id: "asset-xyz".to_string(),
        date: entered("2024-01-01"),
        quantity: 500_000,
        unit_price: micro(100),
        exchange_rate: micro(1),
        fees: 0,
        total_amount: None,
        note: None,
    })
    .unwrap();
    let tx = Transaction::split(
        acc.id.clone(),
        "asset-xyz".to_string(),
        entered("2024-02-01"),
        1,
        None,
    )
    .unwrap();
    let err = acc.apply_split(tx).unwrap_err();
    assert!(
        err.downcast_ref::<AccountError>()
            .map(|e| matches!(e, AccountError::SplitCollapsesPosition))
            .unwrap_or(false),
        "expected SplitCollapsesPosition, got: {err}"
    );
}

// SPL-062 — the preview of a split is what recording it leaves: same quantity, same
// average price, on figures that do not divide evenly.
#[test]
fn spl_062_a_split_preview_equals_the_position_recording_leaves() {
    let mut acc = cash_seeded_account();
    acc.buy_holding(TradeOp {
        asset_id: "asset-xyz".to_string(),
        date: entered("2024-01-01"),
        quantity: from_surface(micro(7)),
        unit_price: 33_333_333,
        exchange_rate: micro(1),
        fees: micro(1),
        total_amount: None,
        note: None,
    })
    .unwrap();
    let before = acc
        .holdings
        .iter()
        .find(|h| h.asset_id == "asset-xyz")
        .map(|h| (h.quantity, h.average_price))
        .unwrap();

    let pending_before = (acc.pending_changes.len(), acc.transactions.len());

    // 3 for 2.
    let preview = acc
        .preview_split("asset-xyz", entered("2024-06-15"), 1_500_000)
        .expect("a held position can be split");
    assert_eq!(
        (acc.pending_changes.len(), acc.transactions.len()),
        pending_before,
        "a preview changes nothing"
    );
    assert_eq!((preview.old_quantity, preview.old_average_price), before);

    let tx = Transaction::split(
        acc.id.clone(),
        "asset-xyz".to_string(),
        entered("2024-06-15"),
        1_500_000,
        None,
    )
    .unwrap();
    acc.apply_split(tx).unwrap();
    let after = acc
        .holdings
        .iter()
        .find(|h| h.asset_id == "asset-xyz")
        .map(|h| (h.quantity, h.average_price))
        .unwrap();
    assert_eq!((preview.new_quantity, preview.new_average_price), after);
    assert_eq!(
        preview.new_quantity,
        crate::shared::domain::quantity::from_surface(10_500_000)
    );
}

// SPL-062 — a split is previewed on the position of its date: one dated before a later
// purchase rescales what was held then.
#[test]
fn spl_062_a_back_dated_split_preview_uses_the_position_of_its_date() {
    let mut acc = cash_seeded_account();
    for (date, quantity) in [("2024-01-01", 4), ("2024-09-01", 6)] {
        acc.buy_holding(TradeOp {
            asset_id: "asset-xyz".to_string(),
            date: entered(date),
            quantity: from_surface(micro(quantity)),
            unit_price: micro(10),
            exchange_rate: micro(1),
            fees: 0,
            total_amount: None,
            note: None,
        })
        .unwrap();
    }
    let preview = acc
        .preview_split("asset-xyz", entered("2024-06-15"), micro(2))
        .unwrap();
    assert_eq!(
        (preview.old_quantity, preview.new_quantity),
        (from_surface(micro(4)), from_surface(micro(8)))
    );
    assert_eq!(
        (preview.old_average_price, preview.new_average_price),
        (micro(10), micro(5))
    );
}

// SPL-062 — the preview refuses what recording refuses: nothing held on that date
// or a cash line (SPL-012), a rescale that leaves nothing (SPL-021), a factor of 1 or
// none (SPL-011).
#[test]
fn spl_062_a_split_preview_refuses_what_recording_refuses() {
    let mut acc = cash_seeded_account();
    acc.buy_holding(TradeOp {
        asset_id: "asset-xyz".to_string(),
        date: entered("2024-03-01"),
        quantity: 500_000,
        unit_price: micro(100),
        exchange_rate: micro(1),
        fees: 0,
        total_amount: None,
        note: None,
    })
    .unwrap();
    let refusal = |asset_id: &str, date: &str, factor: i64| {
        acc.preview_split(asset_id, entered(date), factor)
            .err()
            .and_then(|error| error.downcast::<AccountError>().ok())
    };
    assert!(matches!(
        refusal("asset-xyz", "2024-01-15", micro(2)),
        Some(AccountError::ClosedPosition)
    ));
    assert!(matches!(
        refusal("asset-xyz", "2024-06-15", 1),
        Some(AccountError::SplitCollapsesPosition)
    ));
    assert!(matches!(
        refusal("asset-xyz", "2024-06-15", micro(1)),
        Some(AccountError::SplitFactorIsOne)
    ));
    assert!(matches!(
        refusal("asset-xyz", "2024-06-15", 0),
        Some(AccountError::SplitFactorNotPositive)
    ));
    assert!(matches!(
        refusal("system-cash-eur", "2024-06-15", micro(2)),
        Some(AccountError::SplitOnCashAsset)
    ));
    assert!(acc
        .preview_split("asset-xyz", entered("2024-06-15"), micro(2))
        .is_ok());
}

// SPL-062 — a split dated before a later sale is replayed with it, as recording does:
// a reverse split that leaves less than was sold afterwards is refused.
#[test]
fn spl_062_a_split_preview_replays_what_came_after_its_date() {
    let mut acc = cash_seeded_account();
    acc.buy_holding(TradeOp {
        asset_id: "asset-xyz".to_string(),
        date: entered("2024-01-01"),
        quantity: from_surface(micro(10)),
        unit_price: micro(10),
        exchange_rate: micro(1),
        fees: 0,
        total_amount: None,
        note: None,
    })
    .unwrap();
    acc.sell_holding(TradeOp {
        asset_id: "asset-xyz".to_string(),
        date: entered("2024-09-01"),
        quantity: from_surface(micro(6)),
        unit_price: micro(10),
        exchange_rate: micro(1),
        fees: 0,
        total_amount: None,
        note: None,
    })
    .unwrap();
    // 1 for 2 on a date before the sale: 5 held, 6 sold afterwards.
    let refused = acc.preview_split("asset-xyz", entered("2024-06-15"), 500_000);
    assert!(
        refused.is_err(),
        "recording refuses it, so does the preview"
    );
    let mut recorded = acc.clone();
    let split = Transaction::split(
        acc.id.clone(),
        "asset-xyz".to_string(),
        entered("2024-06-15"),
        500_000,
        None,
    )
    .unwrap();
    assert_eq!(
        refused.unwrap_err().to_string(),
        recorded.apply_split(split).unwrap_err().to_string()
    );
}

// SPL-030 — correcting a split's factor replays the rescale.
#[test]
fn spl_030_correct_split_factor_replays_the_rescale() {
    let mut acc = cash_seeded_account();
    acc.buy_holding(TradeOp {
        asset_id: "asset-xyz".to_string(),
        date: entered("2024-01-01"),
        quantity: from_surface(micro(10)),
        unit_price: micro(100),
        exchange_rate: micro(1),
        fees: 0,
        total_amount: None,
        note: None,
    })
    .unwrap();
    let tx = Transaction::split(
        acc.id.clone(),
        "asset-xyz".to_string(),
        entered("2024-02-01"),
        micro(2),
        None,
    )
    .unwrap();
    let split_id = acc.apply_split(tx).unwrap().id.clone();

    acc.correct_transaction(
        &split_id,
        CorrectionTerms { date: entered("2024-02-01"), quantity: micro(4), unit_price: // new factor ×4
        0, exchange_rate: micro(1), fees: 0, total_amount: None, note: // total_amount (typed-total mode unused here)
        None },
    )
    .unwrap();

    let h = acc
        .holdings
        .iter()
        .find(|h| h.asset_id == "asset-xyz")
        .unwrap();
    assert_eq!(
        h.quantity,
        crate::shared::domain::quantity::from_surface(micro(40))
    );
    assert_eq!(h.average_price, micro(25));
}

// SPL-022 — moving a sell before the split re-validates against the
// pre-split quantity and cascades an oversell.
#[test]
fn spl_022_moving_sell_before_split_is_above_what_was_held() {
    let mut acc = cash_seeded_account();
    acc.buy_holding(TradeOp {
        asset_id: "asset-xyz".to_string(),
        date: entered("2024-01-01"),
        quantity: from_surface(micro(10)),
        unit_price: micro(100),
        exchange_rate: micro(1),
        fees: 0,
        total_amount: None,
        note: None,
    })
    .unwrap();
    let tx = Transaction::split(
        acc.id.clone(),
        "asset-xyz".to_string(),
        entered("2024-02-01"),
        micro(2),
        None,
    )
    .unwrap();
    acc.apply_split(tx).unwrap();
    // 20 units post-split; selling 15 is fine after the split…
    let sell = acc
        .sell_holding(TradeOp {
            asset_id: "asset-xyz".to_string(),
            date: entered("2024-03-01"),
            quantity: from_surface(micro(15)),
            unit_price: micro(60),
            exchange_rate: micro(1),
            fees: 0,
            total_amount: None,
            note: None,
        })
        .unwrap()
        .clone();
    // …but moving that sell before the split (only 10 held) is above what was held then.
    let err = acc
        .correct_transaction(
            &sell.id,
            CorrectionTerms { date: entered("2024-01-15"), quantity: from_surface(micro(15)), unit_price: micro(60), exchange_rate: micro(1), fees: 0, total_amount: None, note: // total_amount (typed-total mode unused here)
            None },
        )
        .unwrap_err();
    assert!(
        err.downcast_ref::<AccountError>()
            .map(|e| matches!(
                e,
                AccountError::Oversell {
                    available: 1_000_000_000,
                    requested: 1_500_000_000
                }
            ))
            .unwrap_or(false),
        "expected Oversell of the 10 held, got: {err}"
    );
}

// FSD-027 — chronological replay: a sell AFTER the distribution uses the
// diluted VWAP to compute realized P&L; a sell BEFORE the distribution is unaffected.
// Setup: buy 10 @ 100 (2024-01-01), record 5 free shares (2024-06-01),
//        sell 5 @ 80 (2024-09-01) → realized P&L against diluted VWAP.
#[test]
fn fsd_027_sell_after_distribution_uses_diluted_vwap() {
    // FSD-027 — sells dated after distribution replay against diluted average price
    let mut acc = cash_seeded_account();
    // Step 1: buy 10 @ 100 → VWAP = 100, total cost = 1_000
    acc.buy_holding(TradeOp {
        asset_id: "asset-xyz".to_string(),
        date: entered("2024-01-01"),
        quantity: from_surface(micro(10)),
        unit_price: micro(100),
        exchange_rate: micro(1),
        fees: 0,
        total_amount: None,
        note: None,
    })
    .unwrap();

    // Step 2: record 5 free shares (date after the buy)
    let fs_tx = Transaction::free_shares(
        acc.id.clone(),
        "asset-xyz".to_string(),
        entered("2024-06-01"),
        from_surface(micro(5)),
        None,
    )
    .unwrap();
    acc.apply_free_shares(fs_tx).unwrap();
    // Post-distribution: quantity=15, cost_basis=1_000, VWAP=1_000/15 (micro)

    let diluted_vwap = acc
        .holdings
        .iter()
        .find(|h| h.asset_id == "asset-xyz")
        .unwrap()
        .average_price;

    // Step 3: correct_transaction is NOT used here; instead we record the
    // sell AFTER the free shares in time. Use buy/sell directly.
    // Sell 5 units after the distribution: sell proceeds = 5 × 80 = 400.
    // realized_pnl = proceeds - diluted_vwap × qty = 400 - diluted_vwap × 5
    let sell_tx = acc
        .sell_holding(TradeOp {
            asset_id: "asset-xyz".to_string(),
            date: entered("2024-09-01"),
            quantity: from_surface(micro(5)),
            unit_price: micro(80),
            exchange_rate: micro(1),
            fees: 0,
            total_amount: None,
            note: None,
        })
        .unwrap();

    let expected_pnl = micro(400) - (diluted_vwap as i128 * micro(5) as i128 / 1_000_000) as i64;
    assert_eq!(
        sell_tx.realized_pnl,
        Some(expected_pnl),
        "sell after distribution must compute P&L against diluted VWAP (FSD-027)"
    );
}

// FSD-027 — a sell BEFORE the free-share distribution date is unaffected
// by the distribution when it is replayed chronologically.
// Setup: buy 10 @ 100 (2024-01-01), sell 2 @ 120 (2024-03-01),
//        then add 5 free shares (2024-06-01).
// The sell's realized P&L (computed at record time) should not change.
#[test]
fn fsd_027_sell_before_distribution_is_unaffected() {
    // FSD-027 — sells dated before the distribution are unaffected
    let mut acc = cash_seeded_account();
    acc.buy_holding(TradeOp {
        asset_id: "asset-xyz".to_string(),
        date: entered("2024-01-01"),
        quantity: from_surface(micro(10)),
        unit_price: micro(100),
        exchange_rate: micro(1),
        fees: 0,
        total_amount: None,
        note: None,
    })
    .unwrap();
    // Sell 2 @ 120 before the distribution; P&L = 2 × (120 - 100) = 40
    let sell_tx = acc
        .sell_holding(TradeOp {
            asset_id: "asset-xyz".to_string(),
            date: entered("2024-03-01"),
            quantity: from_surface(micro(2)),
            unit_price: micro(120),
            exchange_rate: micro(1),
            fees: 0,
            total_amount: None,
            note: None,
        })
        .unwrap()
        .clone();

    let pnl_before_distribution = sell_tx.realized_pnl;

    // Record 5 free shares after the sell
    let fs_tx = Transaction::free_shares(
        acc.id.clone(),
        "asset-xyz".to_string(),
        entered("2024-06-01"),
        from_surface(micro(5)),
        None,
    )
    .unwrap();
    acc.apply_free_shares(fs_tx).unwrap();

    // The sell's P&L must not change (replay puts the free shares after the sell)
    let sell_after_replay = acc
        .transactions
        .iter()
        .find(|t| t.id == sell_tx.id)
        .unwrap();
    assert_eq!(
        sell_after_replay.realized_pnl, pnl_before_distribution,
        "sell before distribution must be unaffected by later free shares (FSD-027)"
    );
}

// FSD-028 — reversibility: record → delete → compare.
// After cancel_transaction removes the free-shares row, the holding is
// restored EXACTLY to its pre-distribution state (quantity, average_price,
// cost_basis identical).
#[test]
fn fsd_028_cancel_free_shares_restores_holding_exactly() {
    // FSD-028 — deleting a distribution restores holding to pre-distribution state exactly
    let mut acc = cash_seeded_account();
    acc.buy_holding(TradeOp {
        asset_id: "asset-xyz".to_string(),
        date: entered("2024-01-01"),
        quantity: from_surface(micro(10)),
        unit_price: micro(100),
        exchange_rate: micro(1),
        fees: 0,
        total_amount: None,
        note: None,
    })
    .unwrap();

    let holding_before = acc
        .holdings
        .iter()
        .find(|h| h.asset_id == "asset-xyz")
        .unwrap()
        .clone();

    // Record free shares
    let fs_tx = Transaction::free_shares(
        acc.id.clone(),
        "asset-xyz".to_string(),
        entered("2024-06-15"),
        from_surface(micro(5)),
        None,
    )
    .unwrap();
    let fs_id = fs_tx.id.clone();
    acc.apply_free_shares(fs_tx).unwrap();

    // Verify distribution was applied
    let holding_mid = acc
        .holdings
        .iter()
        .find(|h| h.asset_id == "asset-xyz")
        .unwrap();
    assert_eq!(
        holding_mid.quantity,
        crate::shared::domain::quantity::from_surface(micro(15)),
        "sanity: distribution applied"
    );

    // Cancel the distribution
    acc.cancel_transaction(&fs_id).unwrap();

    let holding_after = acc
        .holdings
        .iter()
        .find(|h| h.asset_id == "asset-xyz")
        .unwrap();

    // FSD-028 — exact restoration
    assert_eq!(
        holding_after.quantity, holding_before.quantity,
        "quantity must be restored to pre-distribution value (FSD-028)"
    );
    assert_eq!(
        holding_after.average_price, holding_before.average_price,
        "average_price must be restored to pre-distribution value (FSD-028)"
    );
    // cost_basis = quantity × average_price / QUANTITY_UNIT
    let cost_after =
        holding_after.quantity as i128 * holding_after.average_price as i128 / 100_000_000;
    let cost_before =
        holding_before.quantity as i128 * holding_before.average_price as i128 / 100_000_000;
    assert_eq!(
        cost_after, cost_before,
        "cost basis must be restored exactly (FSD-028)"
    );
}

// FSD-041 — cancel_transaction on a free-share distribution is rejected with
// CascadingOversell when a later sell would be left oversold without the free shares.
// Setup: buy 5 (2024-01-01), record 5 free shares (2024-06-01), sell 8 (2024-09-01).
// After the distribution there are 10 units; the sell of 8 is valid.
// Cancelling the distribution would replay with 5 units → sell of 8 oversells → rejected.
#[test]
fn fsd_041_cancel_free_shares_rejected_when_later_sell_would_oversell() {
    // FSD-041 — removing free shares that a later sell depends on raises CascadingOversell
    let mut acc = cash_seeded_account();
    acc.buy_holding(TradeOp {
        asset_id: "asset-xyz".to_string(),
        date: entered("2024-01-01"),
        quantity: from_surface(micro(5)),
        unit_price: micro(100),
        exchange_rate: micro(1),
        fees: 0,
        total_amount: None,
        note: None,
    })
    .unwrap();

    let fs_tx = Transaction::free_shares(
        acc.id.clone(),
        "asset-xyz".to_string(),
        entered("2024-06-01"),
        from_surface(micro(5)),
        None,
    )
    .unwrap();
    let fs_id = fs_tx.id.clone();
    acc.apply_free_shares(fs_tx).unwrap();

    // Sell 8 (valid because 5 bought + 5 free = 10 available)
    acc.sell_holding(TradeOp {
        asset_id: "asset-xyz".to_string(),
        date: entered("2024-09-01"),
        quantity: from_surface(micro(8)),
        unit_price: micro(80),
        exchange_rate: micro(1),
        fees: 0,
        total_amount: None,
        note: None,
    })
    .unwrap();

    // Cancelling the free shares would leave only 5 - 8 = -3 → oversell
    let err = acc.cancel_transaction(&fs_id).unwrap_err();
    assert!(
            matches!(
                err.downcast_ref::<AccountError>(),
                Some(AccountError::CascadingOversell)
            ),
            "expected CascadingOversell when cancelling free shares that a later sell requires, got: {err}"
        );
}

// FSD-040 — correct_transaction handles FreeShares type:
// total_amount must remain 0 (no money moves) and the corrected quantity
// must update the holding accordingly on replay.
#[test]
fn fsd_040_correct_free_shares_transaction_updates_holding() {
    // FSD-040 — editable fields: date, quantity, note; total_amount stays 0
    let mut acc = cash_seeded_account();
    acc.buy_holding(TradeOp {
        asset_id: "asset-xyz".to_string(),
        date: entered("2024-01-01"),
        quantity: from_surface(micro(10)),
        unit_price: micro(100),
        exchange_rate: micro(1),
        fees: 0,
        total_amount: None,
        note: None,
    })
    .unwrap();

    let fs_tx = Transaction::free_shares(
        acc.id.clone(),
        "asset-xyz".to_string(),
        entered("2024-06-01"),
        from_surface(micro(5)),
        None,
    )
    .unwrap();
    let fs_id = fs_tx.id.clone();
    acc.apply_free_shares(fs_tx).unwrap();
    // Post: quantity = 15

    // Correct the distribution: change quantity from 5 to 3
    let corrected = acc
        .correct_transaction(
            &fs_id,
            CorrectionTerms { date: entered("2024-06-01"), quantity: from_surface(micro(3)), unit_price: // new quantity
            0, exchange_rate: // unit_price = 0 (free shares, no acquisition cost)
            1_000_000, fees: // exchange_rate = 1.0 (no FX leg)
            0, total_amount: // fees = 0
            None, note: // total_amount (typed-total mode unused here)
            Some("Corrected note".to_string()) },
        )
        .unwrap();

    // FSD-040 — total_amount must stay 0 (no money moved)
    assert_eq!(
        corrected.total_amount, 0,
        "corrected FreeShares total_amount must remain 0"
    );
    // Holding must now reflect 10 (buy) + 3 (corrected free) = 13
    let holding = acc
        .holdings
        .iter()
        .find(|h| h.asset_id == "asset-xyz")
        .unwrap();
    assert_eq!(
        holding.quantity,
        crate::shared::domain::quantity::from_surface(micro(13)),
        "holding quantity must reflect corrected free-shares count (FSD-040)"
    );
}

// -------------------------------------------------------------------------
// INT-023/024/040 — apply_interest aggregate-root method
// -------------------------------------------------------------------------

// INT-024 — apply_interest on a non-cash asset increases holding quantity by
// the credited amount; cost basis is unchanged so the average price dilutes
// (the FSD-023 mechanics).
#[test]
fn int_024_apply_interest_increases_quantity_and_dilutes_vwap() {
    let mut acc = cash_seeded_account();
    // Buy 10 units @ 100 → total = 1_000, VWAP = 100
    acc.buy_holding(TradeOp {
        asset_id: "asset-xyz".to_string(),
        date: entered("2024-01-01"),
        quantity: from_surface(micro(10)),
        unit_price: micro(100),
        exchange_rate: micro(1),
        fees: 0,
        total_amount: None,
        note: None,
    })
    .unwrap();
    let holding_before = acc
        .holdings
        .iter()
        .find(|h| h.asset_id == "asset-xyz")
        .unwrap()
        .clone();
    let cost_basis_before =
        holding_before.quantity as i128 * holding_before.average_price as i128 / 100_000_000;

    let tx = Transaction::interest(
        acc.id.clone(),
        "asset-xyz".to_string(),
        entered("2024-06-15"),
        from_surface(micro(5)),
        None,
    )
    .unwrap();
    acc.apply_interest(tx).unwrap();

    let holding_after = acc
        .holdings
        .iter()
        .find(|h| h.asset_id == "asset-xyz")
        .unwrap();
    assert_eq!(
        holding_after.quantity,
        crate::shared::domain::quantity::from_surface(micro(15)),
        "quantity must increase from 10 to 15 after the interest credit"
    );
    let expected_diluted_vwap =
        (cost_basis_before * 100_000_000 / holding_after.quantity as i128) as i64;
    assert_eq!(
        holding_after.average_price, expected_diluted_vwap,
        "average price must equal floor(cost_basis / new_quantity) after the interest credit"
    );
}

// INT-023 — apply_interest on the account's Cash Asset credits the cash
// balance by `quantity` on replay: deposit 1000, interest 50 dated later
// → cash balance = 1050.
#[test]
fn int_023_apply_interest_on_cash_line_credits_balance() {
    let mut acc = base_account();
    acc.record_deposit(entered("2024-01-01"), micro(1_000), None)
        .unwrap();

    let tx = Transaction::interest(
        acc.id.clone(),
        acc.cash_asset_id(),
        entered("2024-06-15"),
        micro(50),
        None,
    )
    .unwrap();
    let tx_id = tx.id.clone();
    acc.apply_interest(tx).unwrap();

    assert_eq!(
        acc.cash_holding_quantity(),
        micro(1_050),
        "cash replay must credit the interest quantity (INT-023)"
    );
    assert!(
        acc.pending_changes.iter().any(|c| matches!(
            c,
            AccountChange::TransactionInserted(t) if t.id == tx_id
        )),
        "TransactionInserted must be queued for the cash-line interest"
    );
}

// INT-040 — correct_transaction on an Interest row rebuilds through the
// identity-preserving interest factory: total_amount stays 0 and the
// corrected quantity drives the holding on replay.
#[test]
fn int_040_correct_interest_transaction_updates_holding() {
    let mut acc = cash_seeded_account();
    acc.buy_holding(TradeOp {
        asset_id: "asset-xyz".to_string(),
        date: entered("2024-01-01"),
        quantity: from_surface(micro(10)),
        unit_price: micro(100),
        exchange_rate: micro(1),
        fees: 0,
        total_amount: None,
        note: None,
    })
    .unwrap();

    let int_tx = Transaction::interest(
        acc.id.clone(),
        "asset-xyz".to_string(),
        entered("2024-06-01"),
        from_surface(micro(5)),
        None,
    )
    .unwrap();
    let int_id = int_tx.id.clone();
    acc.apply_interest(int_tx).unwrap();
    // Post: quantity = 15

    // Correct the credit: change quantity from 5 to 3.
    let corrected = acc
        .correct_transaction(
            &int_id,
            CorrectionTerms { date: entered("2024-06-01"), quantity: from_surface(micro(3)), unit_price: // new credited quantity
            0, exchange_rate: // unit_price = 0 (no acquisition cost)
            1_000_000, fees: // exchange_rate = 1.0 (no FX leg)
            0, total_amount: // fees = 0
            None, note: // total_amount (typed-total mode unused here)
            Some("Corrected interest".to_string()) },
        )
        .unwrap();

    assert_eq!(
        corrected.total_amount, 0,
        "corrected Interest total_amount must remain 0"
    );
    let holding = acc
        .holdings
        .iter()
        .find(|h| h.asset_id == "asset-xyz")
        .unwrap();
    assert_eq!(
        holding.quantity,
        crate::shared::domain::quantity::from_surface(micro(13)),
        "holding quantity must reflect the corrected interest credit (INT-040)"
    );
}

// CSH-080 — apply_cash_debit rolls back the pushed tx + pending_change when
// the chronological replay catches an interim shortfall the eager guard
// cannot see (back-dated withdrawal between two deposits: current balance
// covers it but the interim running balance at the back-dated date does not).
#[test]
fn apply_cash_debit_rolls_back_when_replay_overdraws_backdated() {
    let mut acc = base_account();
    acc.record_deposit(entered("2026-01-01"), micro(100), None)
        .unwrap();
    acc.record_deposit(entered("2026-03-01"), micro(200), None)
        .unwrap();
    // Current balance is 300 (>= 150) so the eager guard inside
    // apply_cash_debit passes; replay catches the back-dated shortfall
    // (100 < 150 at 2026-02-01, between the two deposits).
    let txs_before = acc.transactions.len();
    let changes_before = acc.pending_changes.len();
    let tx = Transaction::new_withdrawal(
        acc.id.clone(),
        acc.cash_asset_id(),
        entered("2026-02-01"),
        micro(150),
        None,
    )
    .unwrap();

    let err = acc.apply_cash_debit(tx).unwrap_err();

    assert!(
        matches!(
            err,
            AccountError::InsufficientCash {
                current_balance_micros: 100_000_000,
                ..
            }
        ),
        "expected InsufficientCash{{100_000_000,…}}, got: {err:?}"
    );
    assert_eq!(
        acc.transactions.len(),
        txs_before,
        "rejected tx must not be kept in self.transactions"
    );
    assert_eq!(
        acc.pending_changes.len(),
        changes_before,
        "rolled-back pending_change must not be kept"
    );
}

// TRX-014 / TRX-015 — the rate a transaction is recorded at, by the asset's currency.
#[test]
fn trx_014_the_rate_is_needed_between_two_currencies_and_one_within() {
    let acc = base_account();
    assert!(matches!(
        acc.exchange_rate_for("USD", None),
        Err(AccountError::ExchangeRateMissing { from_currency, to_currency })
            if from_currency == "USD" && to_currency == "EUR"
    ));
    for (currency, given, recorded) in [
        ("USD", Some(900_000), 900_000),
        ("EUR", None, 1_000_000),
        ("EUR", Some(1_000_000), 1_000_000),
    ] {
        let rate = acc.exchange_rate_for(currency, given).unwrap();
        assert_eq!(rate, recorded, "{currency} {given:?}");
    }
    assert!(matches!(
        acc.exchange_rate_for("EUR", Some(900_000)),
        Err(AccountError::ExchangeRateNotOne)
    ));
}

// TRX-047 / TRX-020 — an opening balance's rate is positive and within the limit of an amount.
#[test]
fn trx_047_an_opening_rate_out_of_bounds_is_refused() {
    let at =
        |rate| Account::ensure_opening_figures("asset-1", from_surface(micro(2)), micro(200), rate);
    assert!(at(900_000).is_ok());
    for rate in [0, -1] {
        assert!(matches!(
            at(rate),
            Err(AccountError::ExchangeRateNotPositive)
        ));
    }
    assert!(matches!(at(i64::MAX), Err(AccountError::AmountOutOfRange)));
}

/// An account that got 1,000 on 3 March, spent 900 on a purchase dated `bought`, and got
/// 5,000 more in June: its cash today says nothing of its cash in March.
fn funded_in_march_and_june(bought: &str) -> (Account, String, String) {
    let mut acc = base_account();
    let deposit = acc
        .record_deposit(entered("2024-03-03"), micro(1_000), None)
        .unwrap()
        .id;
    buy_one(&mut acc, "asset-1", bought, micro(900));
    let purchase = acc
        .transactions
        .iter()
        .find(|transaction| transaction.transaction_type == TransactionType::Purchase)
        .expect("the purchase")
        .id
        .clone();
    acc.record_deposit(entered("2024-06-01"), micro(5_000), None)
        .unwrap();
    (acc, deposit, purchase)
}

/// The cash a refusal for lack of cash names.
fn cash_named(refused: &AccountError) -> i64 {
    match refused {
        AccountError::InsufficientCash {
            current_balance_micros,
            ..
        } => *current_balance_micros,
        other => panic!("a lack of cash was expected, got {other:?}"),
    }
}

#[test]
fn csh_s1_a_purchase_corrected_to_a_larger_one_is_told_the_cash_of_its_date() {
    let (mut acc, _, purchase) = funded_in_march_and_june("2024-03-04");
    let refused = acc
        .correct_transaction(
            &purchase,
            CorrectionTerms {
                date: entered("2024-03-04"),
                quantity: from_surface(micro(1)),
                unit_price: micro(1_200),
                exchange_rate: micro(1),
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .unwrap_err();
    let named = cash_named(refused.downcast_ref().expect("an account error"));
    assert_eq!(named, micro(1_000));
    assert_eq!(acc.cash_holding_quantity(), micro(5_100));
}

#[test]
fn csh_s2_a_withdrawal_that_leaves_a_later_purchase_short_is_told_the_cash_left_for_it() {
    let (mut acc, _, _) = funded_in_march_and_june("2024-03-10");
    let refused = acc
        .record_withdrawal(entered("2024-03-05"), micro(300), None)
        .unwrap_err();
    assert_eq!(cash_named(&refused), micro(700));
    assert_eq!(acc.cash_holding_quantity(), micro(5_100));
}

#[test]
fn csh_s3_a_deposit_already_spent_is_not_removed() {
    let (mut acc, deposit, _) = funded_in_march_and_june("2024-03-04");
    let refused = acc.cancel_transaction(&deposit).unwrap_err();
    let named = cash_named(refused.downcast_ref().expect("an account error"));
    assert_eq!(named, 0);
    assert_eq!(acc.cash_holding_quantity(), micro(5_100));
}

// CSH-S4 — the purchase refused is recorded once the missing deposit is, on the same date.
#[test]
fn csh_s4_a_purchase_refused_is_recorded_after_the_deposit_it_lacked() {
    let mut acc = base_account();
    acc.record_deposit(entered("2024-12-01"), 1_340_500_000, None)
        .unwrap();
    let buy = |acc: &mut Account| {
        acc.buy_holding(TradeOp {
            asset_id: "asset-1".to_string(),
            date: entered("2024-12-14"),
            quantity: from_surface(micro(1)),
            unit_price: micro(2_253),
            exchange_rate: micro(1),
            fees: 0,
            total_amount: None,
            note: None,
        })
        .map(|_| ())
    };
    assert!(buy(&mut acc.clone()).is_err());
    acc.record_deposit(entered("2024-12-14"), micro(1_000), None)
        .unwrap();
    buy(&mut acc).unwrap();
    assert_eq!(acc.cash_holding_quantity(), 87_500_000);
}

// CSH-S6 — a correction refused is recorded once the missing deposit is, on the same date.
#[test]
fn csh_s6_a_correction_refused_is_recorded_after_the_deposit_it_lacked() {
    let mut acc = base_account();
    acc.record_deposit(entered("2024-03-03"), micro(1_000), None)
        .unwrap();
    buy_one(&mut acc, "asset-1", "2024-03-04", micro(900));
    let purchase = acc
        .transactions
        .iter()
        .find(|transaction| transaction.transaction_type == TransactionType::Purchase)
        .expect("the purchase")
        .id
        .clone();
    let correct = |acc: &mut Account| {
        acc.correct_transaction(
            &purchase,
            CorrectionTerms {
                date: entered("2024-03-04"),
                quantity: from_surface(micro(1)),
                unit_price: micro(1_200),
                exchange_rate: micro(1),
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .map(|_| ())
    };
    assert!(correct(&mut acc.clone()).is_err());
    acc.record_deposit(entered("2024-03-04"), micro(200), None)
        .unwrap();
    correct(&mut acc).unwrap();
    assert_eq!(acc.cash_holding_quantity(), 0);
}
