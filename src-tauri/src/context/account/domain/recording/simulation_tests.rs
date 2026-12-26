use super::*;
use crate::context::account::domain::entered;
use crate::context::account::domain::TradeOp;
use crate::context::account::domain::{PaidIn, PaymentTerms};

const DAY: &str = "2024-03-01";
const UNIT: i64 = 1_000_000;

fn account() -> Account {
    Account::new("Broker".into(), String::new(), "EUR".into(), false).expect("account")
}

fn step(op: RecordingOp) -> RecordingStep {
    RecordingStep {
        needs_held: matches!(op, RecordingOp::Dividend { .. }),
        op,
    }
}

/// A purchase of one share of ACM for `price` euros, on the day.
fn purchase(price: i64) -> RecordingStep {
    step(RecordingOp::Buy(TradeOp {
        asset_id: "acm".into(),
        date: entered(DAY),
        quantity: crate::shared::domain::quantity::QUANTITY_UNIT as i64,
        unit_price: price * UNIT,
        exchange_rate: UNIT,
        fees: 0,
        total_amount: None,
        note: None,
    }))
}

fn deposit(amount: i64) -> RecordingStep {
    step(RecordingOp::Deposit {
        date: entered(DAY),
        amount: amount * UNIT,
        note: None,
    })
}

fn dividend() -> RecordingStep {
    step(RecordingOp::Dividend {
        asset_id: "acm".into(),
        terms: PaymentTerms::new(entered(DAY), UNIT, PaidIn::new("EUR", UNIT), None),
    })
}

/// What each step became, the deposits needed in whole euros.
fn said(judgments: &[RecordingJudgment]) -> Vec<String> {
    judgments
        .iter()
        .map(|judgment| match judgment {
            RecordingJudgment::Ready { funding: None } => "ready".to_string(),
            RecordingJudgment::Ready {
                funding: Some(funding),
            } => format!("ready with {}", funding / UNIT),
            RecordingJudgment::Refused(refusal) => format!("refused: {refusal}"),
            RecordingJudgment::NotHeld => "not held".to_string(),
        })
        .collect()
}

// IMP-035A / CSH-082 — the day's cash is judged together: a deposit after the purchase in the
// day's order pays for it.
#[test]
fn imp_035a_a_deposit_of_the_day_pays_for_a_purchase_before_it() {
    let judged = account().record_in_turn(&[purchase(100), deposit(100)], true);
    assert_eq!(said(&judged), ["ready", "ready"]);
}

// IMP-038 / CSH-041 — short of cash, a purchase is ready with the deposit it needs, or refused
// when none is added.
#[test]
fn imp_038_a_purchase_short_of_cash_needs_a_deposit_or_is_refused() {
    let steps = [deposit(30), purchase(100)];
    let previewed = account().record_in_turn(&steps, true);
    assert_eq!(said(&previewed), ["ready", "ready with 70"]);

    let mut account = account();
    let judged = account.record_in_turn(&steps, false);
    assert!(
        matches!(
            judged.as_slice(),
            [
                RecordingJudgment::Ready { funding: None },
                RecordingJudgment::Refused(AccountError::InsufficientCash { .. })
            ]
        ),
        "{judged:?}"
    );
    // The step taken stays on the account, the one refused left nothing.
    assert_eq!(account.transactions.len(), 1);
}

// DIV-011 / IMP-035 — a step sees what the ones before it made of the account.
#[test]
fn div_011_a_dividend_needs_its_asset_held_by_the_steps_before_it() {
    let alone = account().record_in_turn(&[dividend()], true);
    assert_eq!(said(&alone), ["not held"]);
    let after = account().record_in_turn(&[deposit(100), purchase(100), dividend()], true);
    assert_eq!(said(&after), ["ready", "ready", "ready"]);
}
