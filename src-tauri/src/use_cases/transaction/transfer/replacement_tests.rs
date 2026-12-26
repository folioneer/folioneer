use super::*;
use crate::shared::domain::iso_date::day;
use crate::shared::domain::quantity::from_surface;

const ONE: i64 = 1_000_000;

fn step(kind: TransactionType, account: &str, asset: &str, date: &str) -> Transaction {
    Transaction::restore(
        format!("{kind:?}"),
        account.to_string(),
        asset.to_string(),
        kind,
        day(date),
        from_surface(10 * ONE),
        ONE,
        ONE,
        0,
        10 * ONE,
        None,
        None,
        format!("{date}T00:00:00Z"),
    )
}

/// A sale and a withdrawal in one account, a deposit and a purchase in another.
fn four() -> [Transaction; 4] {
    [
        step(TransactionType::Sell, "bank", "ardent", "2024-03-01"),
        step(TransactionType::Withdrawal, "bank", "cash", "2024-03-04"),
        step(TransactionType::Deposit, "broker", "cash", "2024-05-02"),
        step(TransactionType::Purchase, "broker", "ardent", "2024-02-01"),
    ]
}

/// Why the four, one of them changed, are no transfer.
fn refusal(change: impl FnOnce(&mut [Transaction; 4])) -> String {
    let mut four = four();
    change(&mut four);
    FourSteps::of(four.to_vec()).expect_err("no transfer")
}

// AGT-090 — whatever their order and their dates, the four are shown from the sale to the
// purchase.
#[test]
fn agt_090_the_four_steps_are_read_in_any_order() {
    let mut given = four().to_vec();
    given.reverse();
    let steps = FourSteps::of(given).expect("a transfer");
    assert_eq!(steps.ids(), ["Sell", "Withdrawal", "Deposit", "Purchase"]);
}

// AGT-090 — a step that is missing is named.
#[test]
fn agt_090_a_missing_step_is_named() {
    for (missing, name) in ["sale", "withdrawal", "deposit", "purchase"]
        .into_iter()
        .enumerate()
    {
        let mut given = four().to_vec();
        given.remove(missing);
        let refusal = FourSteps::of(given).expect_err("three");
        assert_eq!(refusal, format!("the four transactions hold no {name}"));
    }
}

// AGT-090 — four of the right kinds that move no holding to another account say why.
#[test]
fn agt_090_four_that_are_no_transfer_say_what_they_lack() {
    assert_eq!(
        refusal(|four| four[1].account_id = "broker".to_string()),
        "the withdrawal is not in the sale's account"
    );
    assert_eq!(
        refusal(|four| four[2].account_id = "bank".to_string()),
        "the deposit is not in the purchase's account"
    );
    assert_eq!(
        refusal(|four| four
            .iter_mut()
            .for_each(|step| step.account_id = "bank".to_string())),
        "the sale and the purchase are in one account: a transfer moves a holding to another"
    );
    assert_eq!(
        refusal(|four| four[3].asset_id = "belmont".to_string()),
        "the sale and the purchase are not of one asset"
    );
}
