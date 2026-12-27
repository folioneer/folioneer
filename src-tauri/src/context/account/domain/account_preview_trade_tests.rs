use super::*;
use crate::context::account::domain::{entered, entered_the_day_before};

const M: i64 = 1_000_000;

fn by_price(unit_price: i64, exchange_rate: i64, fees: i64) -> EnteredAmount {
    EnteredAmount::UnitPrice {
        unit_price,
        exchange_rate,
        fees,
    }
}

fn by_total(total: i64, exchange_rate: i64, fees: i64) -> EnteredAmount {
    EnteredAmount::Total {
        total,
        exchange_rate,
        fees,
    }
}

// TRX-024 — one hundred-millionth of a unit, a satoshi, is recorded, replayed and sold
// without being lost to the old scale; the money it moves stays in millionths.
#[test]
fn trx_024c_a_holding_past_what_storage_holds_is_refused() {
    let mut account =
        Account::new("Account".into(), String::new(), "EUR".into(), false).expect("account");
    const A_BILLION: i64 = crate::shared::domain::quantity::LARGEST_QUANTITY;
    for _ in 0..92 {
        account
            .open_holding(
                "asset".into(),
                entered("2026-01-02"),
                A_BILLION,
                M,
                1_000_000,
            )
            .expect("ninety-two billion units fit");
    }
    let refused = account
        .open_holding(
            "asset".into(),
            entered("2026-01-02"),
            A_BILLION,
            M,
            1_000_000,
        )
        .expect_err("ninety-three billion do not");
    assert!(matches!(
        refused.downcast_ref::<AccountError>(),
        Some(AccountError::QuantityOutOfRange)
    ));
    assert_eq!(account.holding_quantity("asset"), 92 * A_BILLION);
}

#[test]
fn trx_024_a_satoshi_survives_recording_replay_and_sale() {
    let mut account =
        Account::new("Account".into(), String::new(), "EUR".into(), false).expect("account");
    // Fifty thousand euros a unit: one satoshi is worth half a millionth of a thousand.
    account
        .open_holding("btc".into(), entered("2026-01-02"), 300, 150_000, 1_000_000)
        .expect("three satoshis");
    assert_eq!(account.holding_quantity("btc"), 300);

    assert_eq!(
        account.transactions.first().expect("recorded").quantity,
        300
    );

    account
        .sell_holding(TradeOp {
            asset_id: "btc".into(),
            date: entered("2026-01-03"),
            quantity: 1,
            unit_price: 50_000 * M,
            exchange_rate: M,
            fees: 0,
            total_amount: None,
            note: None,
        })
        .expect("one satoshi sold");
    assert_eq!(account.holding_quantity("btc"), 299);
    let sale = account.transactions.last().expect("recorded");
    assert_eq!(sale.total_amount, 500);
}

// TRX-024 — a fee's removal reaches a surface in millionths.
#[test]
fn trx_024b_a_removal_reads_as_decimal_text() {
    let read = serde_json::to_value(ManagementFeeRemoval {
        held_quantity: 2_500_000_001,
        removed_quantity: 50_000_000,
        percent_micros: 2_000_000,
    })
    .unwrap();
    assert_eq!(read["held_quantity"], "25.00000001");
    assert_eq!(read["removed_quantity"], "0.5");
    assert_eq!(read["percent_micros"], 2_000_000);
}

// TRX-024B — a refusal states every decimal of what is held, even below a millionth.
#[test]
fn trx_024b_an_oversell_reads_as_decimal_text() {
    let refusal = Account::ensure_held(1, 150_000_000).expect_err("oversell");
    let error = refusal
        .downcast_ref::<AccountError>()
        .expect("account error");
    let read = serde_json::to_value(error).unwrap();
    assert_eq!(read["available"], "0.00000001");
    assert_eq!(read["requested"], "1.5");
}

// TRX-062 / TRX-026 — a purchase by unit price: total = qty × price × rate + fees.
#[test]
fn trx_062_a_purchase_by_unit_price_previews_its_total() {
    let preview = Account::preview_trade(
        TransactionType::Purchase,
        entered("2026-01-02"),
        crate::shared::domain::quantity::from_surface(2 * M),
        by_price(50 * M, M, 3 * M),
    );
    let preview = preview.expect("valid");
    assert_eq!(preview, (50 * M, 103 * M));
}

// TRX-062 / SEL-023 — a sale by unit price: total = qty × price × rate − fees.
#[test]
fn trx_062_a_sale_by_unit_price_previews_its_net_total() {
    let preview = Account::preview_trade(
        TransactionType::Sell,
        entered("2026-01-02"),
        crate::shared::domain::quantity::from_surface(2 * M),
        by_price(50 * M, M, 3 * M),
    );
    let preview = preview.expect("valid");
    assert_eq!(preview, (50 * M, 97 * M));
}

// TRX-062 / TRX-060 — a purchase by total keeps the total and derives the unit price.
#[test]
fn trx_062_a_purchase_by_total_derives_the_unit_price() {
    let preview = Account::preview_trade(
        TransactionType::Purchase,
        entered("2026-01-02"),
        crate::shared::domain::quantity::from_surface(2 * M),
        by_total(103 * M, M, 3 * M),
    );
    let preview = preview.expect("valid");
    assert_eq!(preview, (50 * M, 103 * M));
}

// TRX-062 — the rejections recording would meet, before anything is written.
#[test]
fn trx_062_the_recording_rejections_apply_to_a_draft() {
    let preview = |kind, date, quantity, entered| {
        Account::preview_trade(
            kind,
            date,
            crate::shared::domain::quantity::from_surface(quantity),
            entered,
        )
    };
    assert!(matches!(
        preview(
            TransactionType::Purchase,
            entered("2026-01-02"),
            0,
            by_price(50 * M, M, 0)
        ),
        Err(AccountError::QuantityNotPositive)
    ));
    assert!(matches!(
        preview(
            TransactionType::Purchase,
            entered("2026-01-02"),
            M,
            by_price(50 * M, 0, 0)
        ),
        Err(AccountError::ExchangeRateNotPositive)
    ));
    assert!(matches!(
        preview(
            TransactionType::Purchase,
            entered_the_day_before("2999-01-01"),
            M,
            by_price(50 * M, M, 0)
        ),
        Err(AccountError::DateInFuture)
    ));
    assert!(matches!(
        preview(
            TransactionType::Purchase,
            entered("2026-01-02"),
            M,
            by_total(2 * M, M, 3 * M)
        ),
        Err(AccountError::TotalAmountBelowFees)
    ));
    assert!(matches!(
        preview(
            TransactionType::Sell,
            entered("2026-01-02"),
            M,
            by_total(0, M, 0)
        ),
        Err(AccountError::TotalAmountNotPositive)
    ));
    // A sale whose fees eat the whole proceeds, negative fees, and a typed total
    // whose unit price cannot be stored.
    assert!(matches!(
        preview(
            TransactionType::Sell,
            entered("2026-01-02"),
            M,
            by_price(M, M, M)
        ),
        Err(AccountError::TotalAmountNotPositive)
    ));
    assert!(matches!(
        preview(
            TransactionType::Purchase,
            entered("2026-01-02"),
            M,
            by_price(M, M, -1)
        ),
        Err(AccountError::FeesNegative)
    ));
    assert!(matches!(
        preview(
            TransactionType::Purchase,
            entered("2026-01-02"),
            1,
            by_total(i64::MAX, 1, 0)
        ),
        Err(AccountError::UnitPriceOutOfRange)
    ));
}

// TRX-062 — the first problem follows one order: the date before the quantity,
// the quantity before the fees, the fees before the exchange rate.
#[test]
fn trx_062_the_first_problem_follows_the_listed_order() {
    let first = |date, quantity, fees, rate| {
        Account::preview_trade(
            TransactionType::Purchase,
            date,
            crate::shared::domain::quantity::from_surface(quantity),
            by_price(M, rate, fees),
        )
    };
    assert!(matches!(
        first(entered_the_day_before("2999-01-01"), 0, -1, 0),
        Err(AccountError::DateInFuture)
    ));
    assert!(matches!(
        first(entered("2026-01-02"), 0, -1, 0),
        Err(AccountError::QuantityNotPositive)
    ));
    assert!(matches!(
        first(entered("2026-01-02"), M, -1, 0),
        Err(AccountError::FeesNegative)
    ));
    assert!(matches!(
        first(entered("2026-01-02"), M, 0, 0),
        Err(AccountError::ExchangeRateNotPositive)
    ));
}
