//! The cost of each holding followed in the reference currency (ACC-027B to ACC-027F): what
//! came in at the rate of its date, then the same share leaving as leaves the account's cost.

use std::collections::{HashMap, HashSet};

use super::super::cost_basis::{share_of, CostBasis, MICRO};
use super::*;
use jiff::civil::Date;

/// A cost, or the part of one, followed in the reference currency.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct ReferenceCost {
    /// What had a rate on its date, in reference-currency micro-units × `QUANTITY_UNIT`.
    converted: i128,
    /// ACC-027F — what had none, in the account's currency, in the same unit.
    unrated: i128,
}

impl ReferenceCost {
    /// Its figure in the reference currency (micro-units), what had no rate on its date
    /// converted at `rate`, the read date's.
    fn at(self, rate: i64) -> i64 {
        let unrated = share_of(self.unrated, rate as i128, MICRO);
        crate::shared::domain::amount::saturate((self.converted + unrated) / QUANTITY_UNIT)
    }

    /// ACC-027F — whether a part of it had no rate on its date.
    fn is_partly_unrated(self) -> bool {
        self.unrated != 0
    }

    fn share(self, numerator: i128, denominator: i128) -> Self {
        if denominator == 0 {
            return self;
        }
        Self {
            converted: share_of(self.converted, numerator, denominator),
            unrated: share_of(self.unrated, numerator, denominator),
        }
    }

    fn plus(self, other: Self) -> Self {
        Self {
            converted: self.converted + other.converted,
            unrated: self.unrated + other.unrated,
        }
    }

    fn less(self, other: Self) -> Self {
        Self {
            converted: self.converted - other.converted,
            unrated: self.unrated - other.unrated,
        }
    }

    fn sum(parts: &[Self]) -> Self {
        parts
            .iter()
            .fold(Self::default(), |sum, part| sum.plus(*part))
    }
}

/// ACC-027A — an account's unrealized P&L in the reference currency.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ReferencePnl {
    /// In reference-currency micro-units, what the exchange rates brought included.
    pub amount: i64,
    /// ACC-027F — whether a cost it counts had no rate on its date.
    pub partly_unrated: bool,
}

impl ReferencePnl {
    /// The holdings' `value`, in the account's currency (micro-units), at `rate`, the read
    /// date's, less their `costs`.
    pub(crate) fn of(value: i64, rate: i64, costs: &[ReferenceCost]) -> Self {
        let value = share_of(value as i128, rate as i128, MICRO);
        let cost: i128 = costs.iter().map(|cost| cost.at(rate) as i128).sum();
        Self {
            amount: crate::shared::domain::amount::saturate(value - cost),
            partly_unrated: costs.iter().any(|cost| cost.is_partly_unrated()),
        }
    }
}

/// What the given side of a transfer or an exchange gave up: its cost in its account's currency
/// (micro-units), and its parts in the reference currency, one for each lot under FIFO.
struct GivenUp {
    cost: i64,
    parts: Vec<ReferenceCost>,
}

/// One holding replayed with its cost in the reference currency beside its cost basis.
struct Followed<'a> {
    account: &'a Account,
    asset_id: &'a str,
    transactions: Vec<&'a Transaction>,
    next: usize,
    basis: CostBasis,
    /// One part for each lot held under FIFO, in their order; one for the whole otherwise.
    parts: Vec<ReferenceCost>,
}

impl Followed<'_> {
    fn is_fifo(&self) -> bool {
        self.account.cost_basis_method == CostBasisMethod::Fifo
    }

    /// Units in, each lot with its cost in the reference currency.
    fn enter(&mut self, lots: &[CarriedLot], costs: &[ReferenceCost]) {
        for (lot, cost) in lots.iter().zip(costs) {
            if self.is_fifo() {
                let held = self.basis.lots();
                let at = held
                    .iter()
                    .position(|one| one.acquired_on > lot.acquired_on);
                self.parts.insert(at.unwrap_or(held.len()), *cost);
            } else {
                self.parts = vec![ReferenceCost::sum(&self.parts).plus(*cost)];
            }
            self.basis.acquire_carried(std::slice::from_ref(lot));
        }
    }

    /// ACC-027C — a cost leaves the account's basis by `leaving`: the same share of each part
    /// leaves with it, and is returned.
    fn leave(&mut self, leaving: impl FnOnce(&mut CostBasis)) -> Vec<ReferenceCost> {
        let cost = self.basis.cost();
        let lots: Vec<i128> = self.basis.lots().iter().map(|lot| lot.cost).collect();
        leaving(&mut self.basis);
        let taken: Vec<(i128, i128)> = if self.is_fifo() {
            let takes = self.basis.last_takes().iter().map(|take| take.cost);
            takes.zip(lots.iter().copied()).collect()
        } else {
            // Nothing held: the whole leaves, with what the average price rounded.
            let left = if self.basis.quantity() > 0 {
                self.basis.cost()
            } else {
                0
            };
            vec![(cost - left, cost)]
        };
        let mut left = Vec::with_capacity(taken.len());
        for (part, (taken, before)) in self.parts.iter_mut().zip(taken) {
            // Two costs in money micro-units: their finer unit would overflow the product.
            let share = part.share(taken / QUANTITY_UNIT, before / QUANTITY_UNIT);
            *part = part.less(share);
            left.push(share);
        }
        if self.is_fifo() {
            // The lots taken whole are the oldest: they leave with their parts.
            self.parts.drain(..lots.len() - self.basis.lots().len());
        }
        left
    }
}

/// ACC-027B to ACC-027F — the cost in the `reference` currency of every holding but the cash of
/// `accounts`, each given with its transactions, by account and asset. `rate_on` gives the
/// latest rate from a currency to the reference one recorded on or before a date.
pub(crate) fn reference_costs(
    accounts: &[(Account, Vec<Transaction>)],
    reference: &str,
    rate_on: impl Fn(&str, Date) -> Option<i64>,
) -> HashMap<(String, String), ReferenceCost> {
    let mut holdings = holdings_of(accounts);
    let given_sides: HashSet<&str> = accounts
        .iter()
        .flat_map(|(_, transactions)| transactions)
        .filter(|t| t.transaction_type.is_given_side())
        .filter_map(operation_of)
        .collect();
    let mut given: HashMap<String, GivenUp> = HashMap::new();
    let mut alone = false;
    // A side received waits for the side given, wherever it is held. Should two ever wait for
    // each other, the first is taken as one whose other side is gone.
    while holdings.iter().any(|one| one.next < one.transactions.len()) {
        let mut moved = false;
        for holding in &mut holdings {
            let is_reference = holding.account.currency == reference;
            while let Some(t) = holding.transactions.get(holding.next).copied() {
                let operation = operation_of(t)
                    .filter(|_| t.transaction_type.is_received_side() && !is_reference);
                let waits =
                    operation.is_some_and(|id| given_sides.contains(id) && !given.contains_key(id));
                if waits && !std::mem::take(&mut alone) {
                    break;
                }
                let convert = |cost: i64, date: Date| {
                    let cost = cost as i128 * QUANTITY_UNIT;
                    let currency = holding.account.currency.as_str();
                    let rate = (!is_reference).then(|| rate_on(currency, date));
                    match rate {
                        None => ReferenceCost {
                            converted: cost,
                            unrated: 0,
                        },
                        Some(Some(rate)) => ReferenceCost {
                            converted: share_of(cost, rate as i128, MICRO),
                            unrated: 0,
                        },
                        Some(None) => ReferenceCost {
                            converted: 0,
                            unrated: cost,
                        },
                    }
                };
                let given_up = operation.and_then(|id| given.get(id));
                if let Some((id, up)) = step(holding, t, given_up, convert) {
                    given.insert(id, up);
                }
                holding.next += 1;
                moved = true;
            }
        }
        alone = !moved;
    }
    holdings
        .into_iter()
        .map(|one| {
            let key = (one.account.id.clone(), one.asset_id.to_string());
            (key, ReferenceCost::sum(&one.parts))
        })
        .collect()
}

/// One transaction of `holding`; a side that gives returns what it gave up, by its operation.
fn step(
    holding: &mut Followed<'_>,
    t: &Transaction,
    given_up: Option<&GivenUp>,
    convert: impl Fn(i64, Date) -> ReferenceCost,
) -> Option<(String, GivenUp)> {
    let entering = |free: bool| CarriedLot {
        acquired_on: t.date,
        quantity: t.quantity,
        cost: if free { 0 } else { t.total_amount },
        free,
    };
    match t.transaction_type {
        TransactionType::Purchase | TransactionType::OpeningBalance => {
            holding.enter(&[entering(false)], &[convert(t.total_amount, t.date)]);
        }
        TransactionType::TransferIn | TransactionType::ShareExchangeReceived => {
            let lots = if t.carries_its_lots() {
                t.carried_lots.clone()
            } else {
                vec![entering(false)]
            };
            let costs = match given_up {
                Some(given_up) => brought(given_up, t, &lots),
                // ACC-027E — the other side is gone: only FIFO holds the lots' own dates.
                None => lots
                    .iter()
                    .map(|lot| {
                        let is_fifo = holding.is_fifo();
                        convert(lot.cost, if is_fifo { lot.acquired_on } else { t.date })
                    })
                    .collect(),
            };
            holding.enter(&lots, &costs);
        }
        TransactionType::FreeShares | TransactionType::Interest => {
            holding.enter(&[entering(true)], &[ReferenceCost::default()]);
        }
        TransactionType::TransferOut | TransactionType::ShareExchangeGiven => {
            let parts = holding.leave(|basis| {
                if t.is_spin_off_given() {
                    basis.lower(t.spin_off_percentage.unwrap_or(0));
                } else {
                    basis.take(t.quantity);
                }
            });
            let cost = t.total_amount;
            return operation_of(t).map(|id| (id.to_string(), GivenUp { cost, parts }));
        }
        TransactionType::Sell | TransactionType::Fraction | TransactionType::WriteOff => {
            holding.leave(|basis| {
                basis.take(t.quantity);
            });
        }
        // ACC-027C — a return of capital takes the same share of the cost in the reference
        // currency; with no unit held the cost stays (ROC-021).
        TransactionType::ReturnOfCapital if holding.basis.quantity() > 0 => {
            holding.leave(|basis| {
                basis.pay_back(t.total_amount);
            });
        }
        TransactionType::ManagementFee => {
            holding.basis.shrink(t.quantity);
        }
        TransactionType::Split => holding.basis.split(t.factor()),
        TransactionType::Deposit
        | TransactionType::Withdrawal
        | TransactionType::AccountFee
        | TransactionType::Dividend
        | TransactionType::ReturnOfCapital
        | TransactionType::ShareExchangeCash => {}
    }
    None
}

/// ACC-027D — what the received side `t` brings, a cost for each of `lots`: what its other side
/// gave up, less, on an exchange, the share its cash part took. ACC-027F — what had no rate on
/// its date is followed in the currency of the account that now holds it.
fn brought(given_up: &GivenUp, t: &Transaction, lots: &[CarriedLot]) -> Vec<ReferenceCost> {
    let (kept, whole) = (t.total_amount as i128, given_up.cost as i128);
    let is_transfer = t.transaction_type == TransactionType::TransferIn;
    let costs: Vec<ReferenceCost> = given_up
        .parts
        .iter()
        .map(|part| {
            let share = part.share(kept, whole);
            let converted = if is_transfer {
                part.converted
            } else {
                share.converted
            };
            ReferenceCost { converted, ..share }
        })
        .collect();
    if costs.len() == lots.len() {
        return costs;
    }
    // One side by lots and not the other: the whole, each lot by its share of the cost.
    let mut left = ReferenceCost::sum(&costs);
    let mut cost_left: i128 = lots.iter().map(|lot| lot.cost as i128).sum();
    lots.iter()
        .map(|lot| {
            let part = left.share(lot.cost as i128, cost_left);
            left = left.less(part);
            cost_left -= lot.cost as i128;
            part
        })
        .collect()
}

fn holdings_of(accounts: &[(Account, Vec<Transaction>)]) -> Vec<Followed<'_>> {
    let mut holdings: Vec<Followed<'_>> = Vec::new();
    for (account, transactions) in accounts {
        let mut by_asset: std::collections::BTreeMap<&str, Vec<&Transaction>> = Default::default();
        for t in transactions {
            if !crate::core::cash::is_cash_asset(&t.asset_id) {
                by_asset.entry(&t.asset_id).or_default().push(t);
            }
        }
        for (asset_id, mut transactions) in by_asset {
            transactions.sort_by(|a, b| a.replay_order(b));
            holdings.push(Followed {
                account,
                asset_id,
                transactions,
                next: 0,
                basis: CostBasis::new(account.cost_basis_method),
                parts: Vec::new(),
            });
        }
    }
    holdings
}

/// The transfer or the share exchange `t` is a side of.
fn operation_of(t: &Transaction) -> Option<&str> {
    t.transfer_id.as_deref().or(t.share_exchange_id.as_deref())
}

#[cfg(test)]
#[path = "reference_cost_tests.rs"]
mod tests;
