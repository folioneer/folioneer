use super::*;
use crate::shared::domain::iso_date::day;
use crate::shared::domain::quantity::from_surface;

fn step(kind: TransactionType, account: &str, date: &str) -> Transaction {
    Transaction::restore(
        format!("{kind:?}"),
        account.to_string(),
        "system-cash-EUR".to_string(),
        kind,
        day(date),
        from_surface(100 * ONE),
        ONE,
        ONE,
        0,
        100 * ONE,
        None,
        None,
        format!("{date}T00:00:00Z"),
    )
}

fn withdrawal() -> Transaction {
    step(TransactionType::Withdrawal, "bank", "2024-03-29")
}

fn deposit(account: &str, date: &str) -> Transaction {
    step(TransactionType::Deposit, account, date)
}

fn refusal(two: Vec<Transaction>) -> String {
    TwoSteps::of(two).expect_err("no cash transfer")
}

// AGT-094 — whatever the order they are given in, the withdrawal is shown first.
#[test]
fn agt_094_a_withdrawal_and_a_deposit_are_read_in_either_order() {
    let steps = TwoSteps::of(vec![deposit("broker", "2024-03-29"), withdrawal()]).expect("two");
    assert_eq!(steps.ids(), ["Withdrawal", "Deposit"]);
}

// AGT-094 — the deposit comes on the withdrawal's day, or up to five days after it.
#[test]
fn agt_094_the_deposit_comes_within_five_days() {
    let on = |date: &str| TwoSteps::of(vec![withdrawal(), deposit("broker", date)]);
    assert!(on("2024-03-29").is_ok());
    assert!(on("2024-04-03").is_ok());
    let six_days = on("2024-04-04").expect_err("six days");
    assert_eq!(
        six_days,
        "the deposit is more than 5 days after the withdrawal"
    );
    let before = on("2024-03-28").expect_err("the day before");
    assert_eq!(before, "the deposit is dated before the withdrawal");
}

// AGT-094 — what the two lack is named.
#[test]
fn agt_094_two_that_are_no_cash_transfer_say_what_they_lack() {
    let there = || deposit("broker", "2024-03-29");
    assert_eq!(
        refusal(vec![there(), there()]),
        "the two transactions hold no withdrawal"
    );
    assert_eq!(
        refusal(vec![withdrawal(), withdrawal()]),
        "the two transactions hold no deposit"
    );
    assert_eq!(
        refusal(vec![withdrawal(), deposit("bank", "2024-03-29")]),
        "the withdrawal and the deposit are in one account: a transfer moves cash to another"
    );
}
