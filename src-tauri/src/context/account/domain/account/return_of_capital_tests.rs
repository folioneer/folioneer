use super::*;
use crate::context::account::domain::entered;
use crate::context::account::domain::{PaidIn, PaymentTerms};
use crate::shared::domain::iso_date::day;
use crate::shared::domain::quantity::from_surface;

const ARDENT: &str = "asset-ardent";
const RATE: i64 = 1_000_000;

fn micro(v: i64) -> i64 {
    v * 1_000_000
}

fn account(method: CostBasisMethod, cash: i64) -> Account {
    let mut acc = Account::restore_with_positions(
        "acc-1".to_string(),
        "Broker".to_string(),
        String::new(),
        "EUR".to_string(),
        false,
        vec![],
        vec![],
    )
    .with_cost_basis_method(method);
    if cash > 0 {
        acc.record_deposit(entered("2020-01-01"), micro(cash), None)
            .expect("a deposit");
    }
    acc
}

fn buy(acc: &mut Account, date: &str, shares: i64, total: i64) -> String {
    acc.buy_holding(TradeOp {
        asset_id: ARDENT.to_string(),
        date: entered(date),
        quantity: from_surface(micro(shares)),
        unit_price: 0,
        exchange_rate: RATE,
        fees: 0,
        total_amount: Some(micro(total)),
        note: None,
    })
    .expect("a purchase")
    .id
    .clone()
}

fn sell(acc: &mut Account, date: &str, shares: i64, total: i64) -> String {
    acc.sell_holding(TradeOp {
        asset_id: ARDENT.to_string(),
        date: entered(date),
        quantity: from_surface(micro(shares)),
        unit_price: 0,
        exchange_rate: RATE,
        fees: 0,
        total_amount: Some(micro(total)),
        note: None,
    })
    .expect("a sale")
    .id
    .clone()
}

fn pay_back(acc: &mut Account, date: &str, amount: i64) -> Result<Transaction> {
    acc.record_return_of_capital(ARDENT.to_string(), terms(date, amount, RATE))
}

fn terms(date: &str, amount: i64, rate: i64) -> PaymentTerms {
    PaymentTerms::new(entered(date), micro(amount), PaidIn::new("EUR", rate), None)
}

fn ardent(acc: &Account) -> Holding {
    acc.holdings
        .iter()
        .find(|h| h.asset_id == ARDENT)
        .cloned()
        .expect("Ardent's holding")
}

fn cash(acc: &Account) -> i64 {
    acc.holdings
        .iter()
        .find(|h| crate::core::cash::is_cash_asset(&h.asset_id))
        .map_or(0, |h| h.quantity)
}

fn stored(acc: &Account, id: &str) -> Transaction {
    acc.transactions
        .iter()
        .find(|t| t.id == id)
        .cloned()
        .expect("the transaction")
}

fn error_of<T: std::fmt::Debug>(result: Result<T>) -> AccountError {
    result
        .expect_err("a refusal")
        .downcast::<AccountError>()
        .expect("an account error")
}

// ROC-020 / ROC-021 — the cash is credited, the quantity stays, the cost falls by it.
#[test]
fn roc_021_the_cash_is_credited_and_the_cost_falls() {
    let mut acc = account(CostBasisMethod::WeightedAverage, 2_000);
    buy(&mut acc, "2026-01-12", 100, 2_000);
    let recorded = pay_back(&mut acc, "2026-03-02", 30).expect("a return of capital");
    assert_eq!(cash(&acc), micro(30));
    let holding = ardent(&acc);
    assert_eq!(holding.quantity, from_surface(micro(100)));
    assert_eq!(holding.average_price, 19_700_000);
    assert_eq!(holding.total_realized_pnl, 0);
    assert_eq!(recorded.realized_pnl, Some(0));
    assert_eq!(recorded.received_currency.as_deref(), Some("EUR"));
}

// ROC-011 — an asset never held on its date or before it refuses it, nothing recorded.
#[test]
fn roc_011_an_asset_never_held_on_its_date_or_before_is_refused() {
    let mut acc = account(CostBasisMethod::WeightedAverage, 2_000);
    buy(&mut acc, "2026-01-12", 100, 2_000);
    let before = acc.transactions.len();
    let refused = error_of(pay_back(&mut acc, "2026-01-05", 30));
    assert!(matches!(
        refused,
        AccountError::ReturnOfCapitalBeforeHolding
    ));
    assert_eq!(acc.transactions.len(), before);
    assert_eq!(cash(&acc), 0);
}

// ROC-011 / ROC-021 — paid after the position was sold it is accepted: all is beyond cost,
// and the position stays closed on the day of its sale.
#[test]
fn roc_011_paid_after_the_sale_it_is_all_beyond_cost() {
    let mut acc = account(CostBasisMethod::WeightedAverage, 2_000);
    buy(&mut acc, "2026-01-12", 100, 2_000);
    sell(&mut acc, "2026-03-10", 100, 2_100);
    let recorded = pay_back(&mut acc, "2026-06-15", 40).expect("a return of capital");
    assert_eq!(recorded.realized_pnl, Some(micro(40)));
    let holding = ardent(&acc);
    assert_eq!(holding.quantity, 0);
    assert_eq!(holding.total_realized_pnl, micro(140));
    assert_eq!(holding.last_sold_date, Some(day("2026-03-10")));
}

// ROC-025 — a return of capital dated before a sale already recorded lowers the cost that
// sale took: its realized result follows.
#[test]
fn roc_025_a_later_sale_already_recorded_takes_the_lowered_cost() {
    let mut acc = account(CostBasisMethod::WeightedAverage, 2_000);
    buy(&mut acc, "2026-01-12", 100, 2_000);
    let sale = sell(&mut acc, "2026-04-01", 50, 1_100);
    assert_eq!(stored(&acc, &sale).realized_pnl, Some(micro(100)));
    pay_back(&mut acc, "2026-03-02", 30).expect("a return of capital");
    assert_eq!(stored(&acc, &sale).realized_pnl, Some(micro(115)));
    assert_eq!(ardent(&acc).total_realized_pnl, micro(115));
}

// ROC-030 — its total received and its rate are corrected, its currency with them;
// the holding and the cash follow.
#[test]
fn roc_030_a_correction_recomputes_the_cost_the_cash_and_the_currency() {
    let mut acc = account(CostBasisMethod::WeightedAverage, 2_000);
    buy(&mut acc, "2026-01-12", 100, 2_000);
    let id = pay_back(&mut acc, "2026-03-02", 300)
        .expect("a return of capital")
        .id;
    assert_eq!(ardent(&acc).average_price, 17_000_000);
    let corrected = acc
        .correct_payment(
            &id,
            PaymentTerms::new(
                entered("2026-03-03"),
                micro(60),
                PaidIn::new("USD", 500_000),
                Some("in dollars".to_string()),
            ),
        )
        .expect("a correction");
    assert_eq!(corrected.id, id);
    assert_eq!(corrected.date, day("2026-03-03"));
    assert_eq!(corrected.received_amount, Some(micro(60)));
    assert_eq!(corrected.received_currency.as_deref(), Some("USD"));
    assert_eq!(corrected.total_amount, micro(30));
    assert_eq!(corrected.note.as_deref(), Some("in dollars"));
    assert_eq!(ardent(&acc).average_price, 19_700_000);
    assert_eq!(cash(&acc), micro(30));
    let again = acc
        .correct_payment(&id, terms("2026-03-03", 30, RATE))
        .expect("a correction");
    assert_eq!(again.received_currency.as_deref(), Some("EUR"));
}

// ROC-030 — a correction is checked as a recording is: one dated before the asset was
// first held is refused, and the return of capital stays as it was.
#[test]
fn roc_030_a_correction_dated_before_the_holding_is_refused() {
    let mut acc = account(CostBasisMethod::WeightedAverage, 2_000);
    buy(&mut acc, "2026-01-12", 100, 2_000);
    let id = pay_back(&mut acc, "2026-03-02", 30)
        .expect("a return of capital")
        .id;
    let refused = error_of(acc.correct_payment(&id, terms("2026-01-05", 30, RATE)));
    assert!(matches!(
        refused,
        AccountError::ReturnOfCapitalBeforeHolding
    ));
    assert_eq!(stored(&acc, &id).date, day("2026-03-02"));
}

// ROC-030 — only a return of capital is corrected as one; the correction every other type
// takes refuses it.
#[test]
fn roc_030_it_is_corrected_by_its_own_correction_only() {
    let mut acc = account(CostBasisMethod::WeightedAverage, 2_000);
    let purchase = buy(&mut acc, "2026-01-12", 100, 2_000);
    let id = pay_back(&mut acc, "2026-03-02", 30)
        .expect("a return of capital")
        .id;
    let not_one = error_of(acc.correct_payment(&purchase, terms("2026-03-02", 30, RATE)));
    assert!(matches!(not_one, AccountError::TransactionNotFound));
    let generic = acc
        .correct_transaction(
            &id,
            CorrectionTerms {
                date: entered("2026-03-02"),
                quantity: micro(30),
                unit_price: 0,
                exchange_rate: RATE,
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .map(|_| ());
    assert!(matches!(
        error_of(generic),
        AccountError::TotalAmountNotPositive
    ));
    assert_eq!(stored(&acc, &id).total_amount, micro(30));
}

// ROC-031 — a purchase moved after its asset's return of capital, or removed, is refused
// with ROC-011's error.
#[test]
fn roc_031_a_change_leaving_it_before_the_holding_is_refused() {
    let mut acc = account(CostBasisMethod::WeightedAverage, 2_000);
    let purchase = buy(&mut acc, "2026-01-12", 100, 2_000);
    pay_back(&mut acc, "2026-05-04", 30).expect("a return of capital");
    let moved = acc
        .correct_transaction(
            &purchase,
            CorrectionTerms {
                date: entered("2026-06-01"),
                quantity: from_surface(micro(100)),
                unit_price: 0,
                exchange_rate: RATE,
                fees: 0,
                total_amount: Some(micro(2_000)),
                note: None,
            },
        )
        .map(|_| ());
    assert!(matches!(
        error_of(moved),
        AccountError::ReturnOfCapitalBeforeHolding
    ));
    assert!(matches!(
        error_of(acc.cancel_transaction(&purchase)),
        AccountError::ReturnOfCapitalBeforeHolding
    ));
    assert_eq!(stored(&acc, &purchase).date, day("2026-01-12"));
}

// ROC-031 — a sale recorded before it leaves it with nothing held: accepted, and what it
// realizes follows once the account's returns of capital are restated.
#[test]
fn roc_031_a_sale_before_it_leaves_it_all_beyond_cost() {
    let mut acc = account(CostBasisMethod::WeightedAverage, 2_000);
    buy(&mut acc, "2026-01-12", 100, 2_000);
    let id = pay_back(&mut acc, "2026-05-04", 30)
        .expect("a return of capital")
        .id;
    assert_eq!(stored(&acc, &id).realized_pnl, Some(0));
    sell(&mut acc, "2026-03-10", 100, 2_000);
    acc.restate_realized_results();
    assert_eq!(stored(&acc, &id).realized_pnl, Some(micro(30)));
    assert_eq!(ardent(&acc).total_realized_pnl, micro(30));
    assert!(acc.pending_changes().iter().any(
        |change| matches!(change, AccountChange::TransactionUpdated(tx) if tx.id == id && tx.realized_pnl == Some(micro(30)))
    ));
}

// ROC-040 — deleted, the holding's cost is what it was; a deletion that would leave a later
// purchase short of cash is refused.
#[test]
fn roc_040_deleted_the_cost_returns_and_the_cash_is_guarded() {
    let mut acc = account(CostBasisMethod::WeightedAverage, 2_000);
    buy(&mut acc, "2026-01-12", 100, 2_000);
    let id = pay_back(&mut acc, "2026-03-02", 30)
        .expect("a return of capital")
        .id;
    acc.cancel_transaction(&id).expect("a deletion");
    assert_eq!(ardent(&acc).average_price, 20_000_000);
    assert_eq!(cash(&acc), 0);

    let id = pay_back(&mut acc, "2026-03-02", 30)
        .expect("a return of capital")
        .id;
    buy(&mut acc, "2026-03-05", 1, 30);
    assert!(matches!(
        error_of(acc.cancel_transaction(&id)),
        AccountError::InsufficientCash { .. }
    ));
}

// ROC-050 / ROC-022 — under FIFO the replay gives the quantity held, the cost before, the
// cost lowered and each lot's share; the removal lots carry them with no units taken.
#[test]
fn roc_050_the_replay_gives_its_raw_values_lot_by_lot() {
    let mut acc = account(CostBasisMethod::Fifo, 2_000);
    buy(&mut acc, "2026-01-12", 60, 1_200);
    buy(&mut acc, "2026-02-09", 40, 800);
    let id = pay_back(&mut acc, "2026-03-02", 30)
        .expect("a return of capital")
        .id;
    let figures = Account::return_of_capital_figures_in(&acc.transactions, CostBasisMethod::Fifo);
    assert_eq!(
        figures.get(&id),
        Some(&ReturnOfCapitalFigures {
            quantity_held: "100".to_string(),
            cost_before: micro(2_000),
            cost_lowered: micro(30),
            lots: vec![
                LoweredLot {
                    acquired_on: day("2026-01-12"),
                    cost_lowered: micro(18),
                },
                LoweredLot {
                    acquired_on: day("2026-02-09"),
                    cost_lowered: micro(12),
                },
            ],
        })
    );
    let lots: Vec<(i64, i64)> = Account::removal_lots_in(&acc.transactions, CostBasisMethod::Fifo)
        .into_iter()
        .filter(|lot| lot.transaction_id == id)
        .map(|lot| (lot.quantity, lot.cost))
        .collect();
    assert_eq!(lots, vec![(0, micro(18)), (0, micro(12))]);
    // CBM-034 — each lot shows the cost it now carries.
    let shown: Vec<i64> = acc.lots_of(ARDENT).iter().map(|lot| lot.cost).collect();
    assert_eq!(shown, vec![micro(1_182), micro(788)]);
}

// ROC-050 — under the weighted average it has no lot, and its other values all the same.
#[test]
fn roc_050_under_the_weighted_average_it_lowers_no_lot() {
    let mut acc = account(CostBasisMethod::WeightedAverage, 2_000);
    buy(&mut acc, "2026-01-12", 100, 2_000);
    let id = pay_back(&mut acc, "2026-03-02", 30)
        .expect("a return of capital")
        .id;
    let figures =
        Account::return_of_capital_figures_in(&acc.transactions, CostBasisMethod::WeightedAverage);
    let found = figures.get(&id).expect("its figures");
    assert_eq!(
        (
            found.quantity_held.as_str(),
            found.cost_before,
            found.cost_lowered
        ),
        ("100", micro(2_000), micro(30))
    );
    assert!(found.lots.is_empty());
}

// ROC-010 — the cash line pays no capital back.
#[test]
fn roc_010_a_cash_asset_is_refused() {
    let mut acc = account(CostBasisMethod::WeightedAverage, 2_000);
    let refused = acc.record_return_of_capital(
        crate::core::cash::system_cash_asset_id("EUR"),
        terms("2026-03-02", 30, RATE),
    );
    assert!(refused.is_err());
    assert_eq!(cash(&acc), micro(2_000));
}
