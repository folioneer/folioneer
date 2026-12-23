use super::*;
use crate::context::account::domain::Transaction;
use crate::shared::domain::iso_date::day;

const CENT: i64 = 10_000;

fn micro(units: i64) -> i64 {
    units * 1_000_000
}

/// An account in `currency` holding cash transfers' sides: type, date and amount.
fn holding(currency: &str, sides: &[(TransactionType, &str, i64)]) -> Account {
    let mut account = Account::new(
        "Broker".to_string(),
        String::new(),
        currency.to_string(),
        false,
    )
    .expect("account");
    for (at, (side, date, amount)) in sides.iter().enumerate() {
        let side = Transaction::new_cash_transfer_side(
            account.id.clone(),
            account.cash_asset_id(),
            *side,
            day(date),
            *amount,
            1_000_000,
            None,
            format!("transfer-{at}"),
        )
        .expect("side");
        account.transactions.push(side);
    }
    account
}

fn step(op: RecordingOp) -> RecordingStep {
    RecordingStep {
        op,
        needs_held: false,
        archived_sale: false,
    }
}

fn deposit(date: &str, amount: i64) -> RecordingStep {
    step(RecordingOp::Deposit {
        date: day(date),
        amount,
        note: None,
    })
}

fn withdrawal(date: &str, amount: i64) -> RecordingStep {
    step(RecordingOp::Withdrawal {
        date: day(date),
        amount,
        note: None,
    })
}

/// Already held, the transfer's date given when it is not the row's.
fn held(transfer_date: Option<&str>) -> Option<AlreadyHeld> {
    Some(AlreadyHeld {
        transfer_date: transfer_date.map(|date| date.parse().expect("date")),
    })
}

const IN: TransactionType = TransactionType::TransferIn;
const OUT: TransactionType = TransactionType::TransferOut;

// IMP-036B — a deposit is a transfer in of its amount dated its day or up to 5 days before.
#[test]
fn imp_036b_a_deposit_is_the_transfer_in_of_the_five_days_before() {
    let account = holding("EUR", &[(IN, "2026-04-07", micro(300))]);
    for (date, expected) in [
        ("2026-04-06", None),
        ("2026-04-07", held(None)),
        ("2026-04-08", held(Some("2026-04-07"))),
        ("2026-04-12", held(Some("2026-04-07"))),
        ("2026-04-13", None),
    ] {
        let found = already_held(&account, &[deposit(date, micro(300))]);
        assert_eq!(found, [expected], "deposit of {date}");
    }
}

// IMP-036B — a withdrawal is a transfer out of its amount within 5 days, before or after.
#[test]
fn imp_036b_a_withdrawal_is_the_transfer_out_within_five_days() {
    let account = holding("EUR", &[(OUT, "2026-06-06", micro(500))]);
    for (date, expected) in [
        ("2026-05-31", None),
        ("2026-06-01", held(Some("2026-06-06"))),
        ("2026-06-06", held(None)),
        ("2026-06-11", held(Some("2026-06-06"))),
        ("2026-06-12", None),
    ] {
        let found = already_held(&account, &[withdrawal(date, micro(500))]);
        assert_eq!(found, [expected], "withdrawal of {date}");
    }
}

// IMP-036B — a row is never a side of the other direction.
#[test]
fn imp_036b_a_deposit_is_no_transfer_out() {
    let account = holding("EUR", &[(OUT, "2026-06-06", micro(500))]);
    let found = already_held(&account, &[deposit("2026-06-06", micro(500))]);
    assert_eq!(found, [None]);
}

// IMP-036B — two amounts are the same under the smallest amount the currency writes.
#[test]
fn imp_036b_amounts_are_the_same_under_the_currencys_smallest_amount() {
    for (currency, side, row, same) in [
        ("USD", 360_563_061, 360_560_000, true),
        ("USD", micro(360), micro(360) + CENT, false),
        ("USD", micro(360) + CENT, micro(360), false),
        ("JPY", 54_000_700, micro(54), true),
        ("JPY", micro(55), micro(54), false),
    ] {
        let account = holding(currency, &[(IN, "2026-06-06", side)]);
        let found = already_held(&account, &[deposit("2026-06-06", row)]);
        assert_eq!(found[0].is_some(), same, "{currency} {side} {row}");
    }
}

// IMP-036B — each side matches one row.
#[test]
fn imp_036b_a_side_matches_one_row() {
    let account = holding("EUR", &[(IN, "2026-05-05", micro(200))]);
    let rows = [
        deposit("2026-05-05", micro(200)),
        deposit("2026-05-05", micro(200)),
    ];
    assert_eq!(already_held(&account, &rows), [held(None), None]);
}

// IMP-036C — a recorded deposit is taken before a transfer's side, which the other row takes.
#[test]
fn imp_036c_a_recorded_deposit_is_taken_before_a_transfer() {
    let mut account = holding("EUR", &[(IN, "2026-05-04", micro(200))]);
    let recorded = Transaction::new(
        account.id.clone(),
        account.cash_asset_id(),
        TransactionType::Deposit,
        day("2026-05-06"),
        micro(200),
        1_000_000,
        1_000_000,
        0,
        micro(200),
        None,
        None,
    )
    .expect("deposit");
    account.transactions.push(recorded);
    let rows = [
        deposit("2026-05-05", micro(200)),
        deposit("2026-05-06", micro(200)),
    ];
    assert_eq!(
        already_held(&account, &rows),
        [held(Some("2026-05-04")), held(None)]
    );
}

// IMP-036C — the side of the row's own day goes to that row, wherever the file writes it.
#[test]
fn imp_036c_a_side_goes_to_the_row_of_the_nearest_day() {
    let account = holding("EUR", &[(OUT, "2026-06-06", micro(500))]);
    let rows = [
        withdrawal("2026-06-04", micro(500)),
        withdrawal("2026-06-06", micro(500)),
    ];
    assert_eq!(already_held(&account, &rows), [None, held(None)]);
}

// IMP-036C — of two rows of one day, the closest amount takes the side.
#[test]
fn imp_036c_of_one_day_the_closest_amount_takes_the_side() {
    let account = holding("EUR", &[(IN, "2026-06-06", micro(500))]);
    let rows = [
        deposit("2026-06-07", micro(500) + 4_000),
        deposit("2026-06-07", micro(500)),
    ];
    assert_eq!(
        already_held(&account, &rows),
        [None, held(Some("2026-06-06"))]
    );
}

// IMP-036C — of two sides in reach, a row takes the one of the nearest day.
#[test]
fn imp_036c_a_row_takes_the_side_of_the_nearest_day() {
    let account = holding(
        "EUR",
        &[
            (OUT, "2026-06-03", micro(500)),
            (OUT, "2026-06-09", micro(500)),
        ],
    );
    let found = already_held(&account, &[withdrawal("2026-06-07", micro(500))]);
    assert_eq!(found, [held(Some("2026-06-09"))]);
}

// IMP-036C — a withdrawal takes the fee of its day and amount before a transfer's side.
#[test]
fn imp_036c_a_withdrawal_takes_a_fee_before_a_transfer() {
    let mut account = holding("EUR", &[(OUT, "2026-06-05", micro(20))]);
    let fee = Transaction::new_account_fee(
        account.id.clone(),
        account.cash_asset_id(),
        day("2026-06-06"),
        micro(20),
        None,
    )
    .expect("fee");
    account.transactions.push(fee);
    let rows = [
        withdrawal("2026-06-06", micro(20)),
        withdrawal("2026-06-06", micro(20)),
    ];
    assert_eq!(
        already_held(&account, &rows),
        [held(None), held(Some("2026-06-05"))]
    );
}
