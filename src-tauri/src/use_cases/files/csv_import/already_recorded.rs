//! What only an import asks before recording a file: which rows the account already holds
//! (IMP-036 to IMP-036D), and the sale of an archived asset, refused (SEL-037).

use crate::shared::domain::iso_date::iso_text;
use std::collections::HashMap;

use iso_currency::Currency;
use jiff::civil::Date;

use crate::context::account::{
    Account, AccountError, EnteredAmount, RecordingJudgment, RecordingOp, RecordingStep, TradeOp,
    TransactionType,
};

/// IMP-036B — how many days apart a row and the cash transfer it is a side of may be.
const TRANSFER_DAYS: i32 = 5;

/// One unit of a currency, in micro-units.
const MICRO_UNITS: u64 = 1_000_000;

/// A row of the file to record, with what only an import asks of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ImportStep {
    /// The recording it stands for.
    pub(super) op: RecordingOp,
    /// DIV-011 — a dividend's asset must be held, the rows before it included.
    pub(super) needs_held: bool,
    /// SEL-037 — a sale of an archived asset, refused unless already recorded (IMP-036).
    pub(super) archived_sale: bool,
}

/// What an import makes of a row (IMP-035, IMP-036).
#[derive(Debug, Clone)]
pub(super) enum RowJudgment {
    /// The account holds a transaction it matches (IMP-036).
    AlreadyRecorded {
        /// The date of the cash transfer it is a side of, when it is not the row's
        /// (IMP-036B).
        transfer_date: Option<Date>,
    },
    /// The account judged it.
    Judged(RecordingJudgment),
}

/// The rows known before any is recorded: those the account already holds (IMP-036), and the
/// sales of an archived asset, refused (SEL-037).
pub(super) struct KnownRows(Vec<Option<RowJudgment>>);

impl KnownRows {
    /// The rows of `steps` known on `account`, and the others, left to record in order.
    pub(super) fn of(account: &Account, steps: Vec<ImportStep>) -> (Self, Vec<RecordingStep>) {
        let held = already_held(account, &steps);
        let mut left = Vec::new();
        let known = steps
            .into_iter()
            .zip(held)
            .map(|(step, held)| {
                if let Some(held) = held {
                    return Some(RowJudgment::AlreadyRecorded {
                        transfer_date: held.transfer_date,
                    });
                }
                if step.archived_sale {
                    return Some(RowJudgment::Judged(RecordingJudgment::Refused(
                        AccountError::ArchivedAssetSell,
                    )));
                }
                left.push(RecordingStep {
                    op: step.op,
                    needs_held: step.needs_held,
                });
                None
            })
            .collect();
        (Self(known), left)
    }

    /// Every row's judgment in the order of the steps: `judged` holds those of the rows left.
    pub(super) fn with(self, judged: Vec<RecordingJudgment>) -> Vec<Option<RowJudgment>> {
        let mut judged = judged.into_iter();
        self.0
            .into_iter()
            .map(|known| known.or_else(|| judged.next().map(RowJudgment::Judged)))
            .collect()
    }
}

/// The transaction the account already holds for a step.
#[derive(Debug, Clone, PartialEq, Eq)]
struct AlreadyHeld {
    /// IMP-036B — the date of the cash transfer it is, when it is not the step's.
    transfer_date: Option<Date>,
}

/// IMP-036C — what the account already holds for each of the file's steps, each transaction
/// matched once: the same transactions first, whatever the step's place, then a fee the
/// withdrawal it is, or a withdrawal the fee, then the sides of the cash transfers for the
/// deposits and withdrawals left.
fn already_held(account: &Account, steps: &[ImportStep]) -> Vec<Option<AlreadyHeld>> {
    let cash_asset_id = account.cash_asset_id();
    let mut recorded = RecordedTransactions::of(account);
    let mut held: Vec<Option<AlreadyHeld>> = steps
        .iter()
        .map(|step| {
            recorded_key(&step.op, &cash_asset_id)
                .is_some_and(|key| recorded.take(key))
                .then_some(AlreadyHeld {
                    transfer_date: None,
                })
        })
        .collect();
    match_fees_and_withdrawals(steps, &cash_asset_id, &mut recorded, &mut held);
    match_transfer_sides(account, steps, &mut held);
    held
}

/// IMP-036D — gives the steps left in `held` the withdrawal a fee was recorded as, or the fee
/// a withdrawal was.
fn match_fees_and_withdrawals(
    steps: &[ImportStep],
    cash_asset_id: &str,
    recorded: &mut RecordedTransactions,
    held: &mut [Option<AlreadyHeld>],
) {
    for (step, slot) in steps.iter().zip(held).filter(|(_, slot)| slot.is_none()) {
        let taken = recorded_key(&step.op, cash_asset_id).is_some_and(|key| {
            key.transaction_type
                .fee_or_withdrawal_alike()
                .is_some_and(|alike| {
                    recorded.take(RecordedKey {
                        transaction_type: alike,
                        ..key
                    })
                })
        });
        if taken {
            *slot = Some(AlreadyHeld {
                transfer_date: None,
            });
        }
    }
}

/// A step and a cash transfer's side that may be one, ordered as IMP-036C takes them: the
/// nearest day, then the closest amount, then the order the steps are judged in.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct SideMatch {
    days: i32,
    amount_gap: u64,
    step: usize,
    side: usize,
}

/// IMP-036B / IMP-036C — gives the steps left in `held` the cash transfers' sides they are.
fn match_transfer_sides(account: &Account, steps: &[ImportStep], held: &mut [Option<AlreadyHeld>]) {
    let smallest = smallest_amount(&account.currency);
    let sides: Vec<_> = account
        .transactions
        .iter()
        .filter(|transaction| transaction.is_cash_transfer_side())
        .map(|side| (side, side.date))
        .collect();
    let mut matches = Vec::new();
    for (at, (step, _)) in steps
        .iter()
        .zip(held.iter())
        .enumerate()
        .filter(|(_, (_, held))| held.is_none())
    {
        let Some((side_type, date, amount)) = cash_row(&step.op) else {
            continue;
        };
        for (side_at, (side, side_date)) in sides.iter().enumerate() {
            let amount_gap = side.total_amount.abs_diff(amount);
            if side.transaction_type != side_type || amount_gap >= smallest {
                continue;
            }
            if let Some(days) = days_apart(side_type, date, *side_date) {
                matches.push(SideMatch {
                    days,
                    amount_gap,
                    step: at,
                    side: side_at,
                });
            }
        }
    }
    matches.sort_unstable();
    let mut taken = vec![false; sides.len()];
    for found in matches {
        let (Some(slot), Some(taken), Some((_, side_date))) = (
            held.get_mut(found.step),
            taken.get_mut(found.side),
            sides.get(found.side),
        ) else {
            continue;
        };
        if slot.is_none() && !*taken {
            *taken = true;
            *slot = Some(AlreadyHeld {
                transfer_date: (found.days != 0).then_some(*side_date),
            });
        }
    }
}

/// The side of a cash transfer a deposit or a withdrawal may be, with its date and amount.
fn cash_row(op: &RecordingOp) -> Option<(TransactionType, Date, i64)> {
    let (side, date, amount) = match op {
        RecordingOp::Deposit { date, amount, .. } => (TransactionType::TransferIn, date, amount),
        RecordingOp::Withdrawal { date, amount, .. } => {
            (TransactionType::TransferOut, date, amount)
        }
        _ => return None,
    };
    Some((side, date.date(), *amount))
}

/// IMP-036B — the days between a row and a side within reach of it: the money arrives on the
/// transfer's day or after it; it leaves before or after it. `None` out of reach.
fn days_apart(side: TransactionType, row: Date, transfer: Date) -> Option<i32> {
    let days = (row - transfer).get_days();
    let in_reach = match side {
        TransactionType::TransferIn => (0..=TRANSFER_DAYS).contains(&days),
        _ => days.abs() <= TRANSFER_DAYS,
    };
    in_reach.then(|| days.abs())
}

/// IMP-036B — the smallest amount a currency writes, a cent or a yen (micro-units).
fn smallest_amount(currency: &str) -> u64 {
    let decimals = Currency::from_code(currency)
        .and_then(|currency| currency.exponent())
        .unwrap_or(2);
    10_u64
        .checked_pow(u32::from(decimals))
        .and_then(|units| MICRO_UNITS.checked_div(units))
        .unwrap_or(1)
}

/// IMP-036 — what a transaction must hold to be the one a step records: its type, date and
/// asset, with its quantity and total for a trade, its amount otherwise.
struct RecordedKey {
    transaction_type: TransactionType,
    date: Date,
    asset_id: String,
    quantity: Option<i64>,
    total_amount: i64,
}

/// The key of a step, its total computed as manual entry computes it (TRX-026, SEL-023);
/// `None` for a step that cannot compute one, which manual entry then refuses.
fn recorded_key(op: &RecordingOp, cash_asset_id: &str) -> Option<RecordedKey> {
    let trade = |transaction_type: TransactionType, trade: &TradeOp| {
        let entered = EnteredAmount::UnitPrice {
            unit_price: trade.unit_price,
            exchange_rate: trade.exchange_rate,
            fees: trade.fees,
        };
        let (_, total_amount) =
            Account::preview_trade(transaction_type, trade.date, trade.quantity, entered).ok()?;
        Some(RecordedKey {
            transaction_type,
            date: trade.date.date(),
            asset_id: trade.asset_id.clone(),
            quantity: Some(trade.quantity),
            total_amount,
        })
    };
    let cash = |transaction_type: TransactionType, date: Date, amount: i64| {
        Some(RecordedKey {
            transaction_type,
            date,
            asset_id: cash_asset_id.to_string(),
            quantity: None,
            total_amount: amount,
        })
    };
    match op {
        RecordingOp::Buy(op) => trade(TransactionType::Purchase, op),
        RecordingOp::Sell(op) => trade(TransactionType::Sell, op),
        RecordingOp::Deposit { date, amount, .. } => {
            cash(TransactionType::Deposit, date.date(), *amount)
        }
        RecordingOp::Withdrawal { date, amount, .. } => {
            cash(TransactionType::Withdrawal, date.date(), *amount)
        }
        RecordingOp::AccountFee { date, amount, .. } => {
            cash(TransactionType::AccountFee, date.date(), *amount)
        }
        RecordingOp::Dividend {
            asset_id,
            date,
            amount,
            ..
        } => Some(RecordedKey {
            transaction_type: TransactionType::Dividend,
            date: date.date(),
            asset_id: asset_id.clone(),
            quantity: None,
            total_amount: *amount,
        }),
        _ => None,
    }
}

/// IMP-036 — the transactions the account held when judging began, each matched once.
#[derive(Default)]
struct RecordedTransactions {
    /// The quantities held under each type, date, asset and total.
    quantities: HashMap<(TransactionType, String, String, i64), Vec<i64>>,
}

impl RecordedTransactions {
    fn of(account: &Account) -> Self {
        let mut recorded = Self::default();
        for transaction in &account.transactions {
            recorded
                .quantities
                .entry((
                    transaction.transaction_type,
                    iso_text(transaction.date),
                    transaction.asset_id.clone(),
                    transaction.total_amount,
                ))
                .or_default()
                .push(transaction.quantity);
        }
        recorded
    }

    /// Whether a transaction not matched yet is the one `key` records; found, it is taken.
    fn take(&mut self, key: RecordedKey) -> bool {
        let found = key.quantity;
        let Some(quantities) = self.quantities.get_mut(&(
            key.transaction_type,
            iso_text(key.date),
            key.asset_id,
            key.total_amount,
        )) else {
            return false;
        };
        let at = match found {
            Some(quantity) => quantities.iter().position(|held| *held == quantity),
            // Matched by the key alone: any quantity held will do.
            None => quantities.len().checked_sub(1),
        };
        at.map(|at| quantities.swap_remove(at)).is_some()
    }
}

#[cfg(test)]
#[path = "already_recorded_tests.rs"]
mod tests;
