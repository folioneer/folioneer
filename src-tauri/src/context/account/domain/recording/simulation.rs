//! Recordings tried in order on an account in memory, as entering each by hand after the ones
//! before it would go (IMP-035), a day's cash judged together (IMP-035A, CSH-082).

use jiff::civil::Date;

use super::op::RecordingOp;
use crate::context::account::domain::{Account, CashEffect, CashRuling, DayDebit, Transaction};
use crate::context::account::error::AccountError;

/// One recording to judge in turn, nothing written (IMP-035).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordingStep {
    /// The recording to judge.
    pub op: RecordingOp,
    /// DIV-011 — a dividend's asset must be held, the rows before it included.
    pub needs_held: bool,
}

/// What the account makes of one recording step (IMP-035, IMP-038).
#[derive(Debug, Clone)]
pub enum RecordingJudgment {
    /// Manual entry takes it; `funding` is the deposit a purchase the cash cannot fund
    /// needs (IMP-038).
    Ready {
        /// The deposit added before the purchase, in the account's currency (micro-units).
        funding: Option<i64>,
    },
    /// Manual entry refuses it, with its reason.
    Refused(AccountError),
    /// DIV-011 — the dividend's asset is not held.
    NotHeld,
}

impl Account {
    /// IMP-035 — what recording `steps` in order would make of each: a purchase the cash cannot
    /// fund is ready with the deposit it needs (IMP-038). The account tried on is dropped.
    pub fn preview_recordings(mut self, steps: &[RecordingStep]) -> Vec<RecordingJudgment> {
        self.record_in_turn(steps, true)
    }

    /// IMP-035 — `steps` judged in order, every one taken applied to the account; the steps of
    /// one date are judged together (`judge_day`). With `add_deposits`, a purchase the cash
    /// cannot fund is taken after the deposit it needs, marked as added (IMP-038, IMP-051);
    /// without, it is refused as manual entry refuses it (CSH-041).
    pub(crate) fn record_in_turn(
        &mut self,
        steps: &[RecordingStep],
        add_deposits: bool,
    ) -> Vec<RecordingJudgment> {
        steps
            .chunk_by(|a, b| a.op.date() == b.op.date())
            .flat_map(|day| judge_day(self, day, add_deposits))
            .collect()
    }
}

/// DIV-011 — the account held the step's asset on its date or before it, the steps taken
/// before it included.
fn holds(account: &Account, op: &RecordingOp) -> bool {
    let RecordingOp::Dividend { asset_id, date, .. } = op else {
        return true;
    };
    Account::held_on_or_before(&account.transactions, asset_id, *date)
}

/// IMP-035A — the steps of one date judged together, every one taken applied to `account`:
/// the day is tried with the cash guard set aside, then its cash judged apart; each ruling
/// the cash gives has the day tried again from where it began, until it gives none. A step
/// is ruled once, so the tries end.
fn judge_day(account: &mut Account, day: &[RecordingStep], fund: bool) -> Vec<RecordingJudgment> {
    let mut rulings: Vec<Option<CashRuling>> = vec![None; day.len()];
    loop {
        let tried = account.attempt_cash_aside(|account| try_day(account, day, &rulings, fund));
        match tried {
            Ok(judgments) => return judgments,
            Err(ruled) => {
                for (step, ruling) in ruled {
                    if let Some(slot) = rulings.get_mut(step) {
                        *slot = Some(ruling);
                    }
                }
            }
        }
    }
}

/// A transaction a step of the day recorded that moves cash.
struct CashMove {
    /// The step's place in its day.
    step: usize,
    /// The transaction.
    id: String,
    /// The cash it moves.
    effect: CashEffect,
    /// IMP-038 — whether a deposit may be added for it: a purchase the cash has not ruled on.
    fundable: bool,
}

/// One try of a day's steps on `account`, the cash guard set aside, then the day's cash
/// (IMP-035A, CSH-082): the judgments when the cash covers every debit taken, else the
/// rulings of those it does not cover, by their step's place.
fn try_day(
    account: &mut Account,
    day: &[RecordingStep],
    rulings: &[Option<CashRuling>],
    fund: bool,
) -> Result<Vec<RecordingJudgment>, Vec<(usize, CashRuling)>> {
    let (judgments, moves) = try_steps(account, day, rulings, fund);
    let debits: Vec<(usize, DayDebit)> = moves
        .iter()
        .filter_map(|moved| match moved.effect {
            CashEffect::Out(amount) => Some((
                moved.step,
                DayDebit {
                    id: moved.id.clone(),
                    amount,
                    fundable: moved.fundable,
                },
            )),
            _ => None,
        })
        .collect();
    let (places, debits): (Vec<usize>, Vec<DayDebit>) = debits.into_iter().unzip();
    let debit_ids: Vec<String> = debits.iter().map(|debit| debit.id.clone()).collect();
    // The ledger short without the day's debits: no row of the day cures it, and
    // each that moves cash is refused as manual entry refuses it.
    if let Some(refusal) = account.cash_shortfall(&debit_ids) {
        if moves.is_empty() {
            return Ok(judgments);
        }
        return Err(moves
            .iter()
            .map(|moved| (moved.step, CashRuling::Refused(refusal.clone())))
            .collect());
    }
    let Some(date) = day.first().map(|first| first.op.date()) else {
        return Ok(judgments);
    };
    let ruled: Vec<(usize, CashRuling)> = places
        .into_iter()
        .zip(account.rule_day_debits(date, &debits))
        .filter_map(|(place, ruling)| ruling.map(|ruling| (place, ruling)))
        .collect();
    if ruled.is_empty() {
        Ok(judgments)
    } else {
        Err(ruled)
    }
}

/// A day's steps applied in their order to `account`, the cash guard set aside: the
/// holdings judge each as manual entry would (IMP-035), `rulings` holding what the cash
/// made of the tries before. Returns the judgments and the cash each step taken moves.
fn try_steps(
    account: &mut Account,
    day: &[RecordingStep],
    rulings: &[Option<CashRuling>],
    fund: bool,
) -> (Vec<RecordingJudgment>, Vec<CashMove>) {
    let mut judgments = Vec::with_capacity(day.len());
    let mut moves: Vec<CashMove> = Vec::new();
    for (index, (step, ruling)) in day.iter().zip(rulings).enumerate() {
        let judgment = match ruling {
            // Before the cash's refusal: a purchase refused by an earlier try may leave a
            // dividend's asset not held.
            _ if step.needs_held && !holds(account, &step.op) => RecordingJudgment::NotHeld,
            Some(CashRuling::Refused(refusal)) => RecordingJudgment::Refused(refusal.clone()),
            ruling => {
                let funding = match ruling {
                    Some(CashRuling::Funded(funding)) => Some(*funding),
                    _ => None,
                };
                let taken = account.attempt(|account| {
                    if let Some(funding) = funding {
                        add_deposit(account, step.op.date(), funding)?;
                    }
                    step.op.clone().apply_to(account)
                });
                match taken {
                    Ok(taken) => {
                        let effect = Account::cash_effect(&taken);
                        if effect != CashEffect::None {
                            moves.push(CashMove {
                                step: index,
                                id: taken.id,
                                effect,
                                fundable: fund
                                    && ruling.is_none()
                                    && matches!(step.op, RecordingOp::Buy(_)),
                            });
                        }
                        RecordingJudgment::Ready { funding }
                    }
                    Err(refusal) => RecordingJudgment::Refused(refusal),
                }
            }
        };
        judgments.push(judgment);
    }
    (judgments, moves)
}

/// IMP-051 — the deposit a purchase needs, on its date and marked as added.
fn add_deposit(
    account: &mut Account,
    date: Date,
    amount: i64,
) -> Result<Transaction, AccountError> {
    let deposit = Transaction::new_deposit(
        account.id.clone(),
        account.cash_asset_id(),
        date,
        amount,
        None,
    )?
    .with_added_deposit(true);
    account.apply_deposit(deposit)
}

#[cfg(test)]
#[path = "simulation_tests.rs"]
mod tests;
