//! The cash of an account: its one Cash Holding, replayed over every transaction that moves
//! cash (CSH).

use super::super::journal::CashEffect;
use super::*;
use jiff::civil::Date;

/// Whether a replay of the cash enforces the insufficient-cash guard, as every write does, or
/// sets it aside while a day's recordings are tried together (IMP-035A): the balance may
/// then read below zero, until the day's cash is judged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Invariants {
    /// Reject the write that would break the guard.
    Enforced,
    /// Keep every transaction; the Cash Holding shows the break.
    Tolerated,
}

/// IMP-035A — a debit a day's recordings left in the ledger, as the day's cash judges it.
#[derive(Debug, Clone)]
pub struct DayDebit {
    /// The transaction.
    pub id: String,
    /// The cash it takes out (micro-units).
    pub amount: i64,
    /// IMP-038 — whether a deposit may be added for it.
    pub fundable: bool,
}

/// IMP-035A — what the cash makes of a debit it does not cover.
#[derive(Debug, Clone)]
pub enum CashRuling {
    /// IMP-038 — it takes this deposit before it (micro-units).
    Funded(i64),
    /// CSH-080 — it is refused.
    Refused(AccountError),
}

/// A cash movement as the replay orders it (CSH-082).
struct CashStep<'a> {
    date: Date,
    /// Whether it takes cash out: a day's credits come first.
    out: bool,
    /// When it was entered; empty for a credit that is only supposed, which no order needs.
    entered: &'a str,
    effect: CashEffect,
}

impl Account {
    /// Returns the deterministic asset_id of the system Cash Asset for this account's currency
    /// (CSH-011). Format: `system-cash-{ccy_lower}` (e.g. `system-cash-eur`).
    pub fn cash_asset_id(&self) -> String {
        crate::core::cash::system_cash_asset_id(&self.currency)
    }

    /// Returns the current cash balance for this account, or 0 if no Cash Holding exists yet.
    pub fn cash_holding_quantity(&self) -> i64 {
        self.holding_quantity(&self.cash_asset_id())
    }

    /// Seeds the account's Cash Holding at a zero balance (CSH-012). Idempotent —
    /// a no-op when a Cash Holding already exists. Enqueues a `HoldingUpserted`
    /// change so the eager 0-balance holding is persisted alongside the account.
    /// `average_price` is `1_000_000` (1.0 micros — cash is its own unit, ADR-001).
    #[expect(clippy::expect_used, reason = "a zero holding passes every check")]
    pub fn seed_cash_holding(&mut self) {
        let cash_asset_id = self.cash_asset_id();
        if self.holdings.iter().any(|h| h.asset_id == cash_asset_id) {
            return;
        }
        let holding = Holding::new(self.id.clone(), cash_asset_id, 0, 1_000_000, 0, None)
            .expect("0-balance cash holding has invariant-safe values (qty 0, price 1.0)");
        self.pending_changes
            .push(AccountChange::HoldingUpserted(holding.clone()));
        self.upsert_holding_in_memory(holding);
    }

    /// IMP-035A / IMP-038 — the cash's ruling on each of `debits`, a day's debits already in
    /// this ledger, in the order given: each is judged with the day's credits, the debits
    /// before it the cash covered and the deposits added for them. One the cash does not
    /// cover takes on `date`, the day, the smallest deposit that covers it when one may be
    /// added for it, and is refused otherwise (CSH-080); one it covers has no ruling.
    pub fn rule_day_debits(&self, date: Date, debits: &[DayDebit]) -> Vec<Option<CashRuling>> {
        let mut rulings = Vec::with_capacity(debits.len());
        let mut refused: Vec<String> = Vec::new();
        let mut added: i64 = 0;
        for (position, debit) in debits.iter().enumerate() {
            let later = debits.iter().skip(position + 1).map(|later| &later.id);
            let left_out: Vec<String> = refused.iter().chain(later).cloned().collect();
            let short = |funding: i64| {
                let credited = Some((date, added.saturating_add(funding)));
                self.cash_replayed(Invariants::Enforced, &left_out, credited)
                    .err()
            };
            let ruling = match short(0) {
                None => None,
                Some(refusal) if !debit.fundable => Some(CashRuling::Refused(refusal)),
                Some(_) => {
                    // A deposit of its own amount covers it, the cash covering the ledger
                    // without it: the smallest lies between none and that.
                    let (mut low, mut high) = (0, debit.amount);
                    while high - low > 1 {
                        let middle = low + (high - low) / 2;
                        if short(middle).is_none() {
                            high = middle;
                        } else {
                            low = middle;
                        }
                    }
                    Some(CashRuling::Funded(high))
                }
            };
            match &ruling {
                Some(CashRuling::Funded(funding)) => added = added.saturating_add(*funding),
                Some(CashRuling::Refused(_)) => refused.push(debit.id.clone()),
                None => {}
            }
            rulings.push(ruling);
        }
        rulings
    }

    /// Aggregate-root method: applies a pre-built Deposit transaction to this
    /// account (CSH-022). The transaction must have been built via
    /// `Transaction::new_deposit` so TRX-020 is already validated. Pushes to
    /// history, queues the `TransactionInserted` change, and replays the cash
    /// holding (CSH-012 — credits the account's always-present Cash Holding).
    ///
    /// Returns a `Result` for signature symmetry with `apply_cash_debit`, but
    /// the only failure path (`replay_cash_holding` raising `InsufficientCash`)
    /// is unreachable for a Deposit: deposits only add to the running balance,
    /// so back-dating one cannot create an interim shortfall.
    pub fn apply_deposit(&mut self, tx: Transaction) -> StdResult<Transaction, AccountError> {
        self.transactions.push(tx.clone());
        self.pending_changes
            .push(AccountChange::TransactionInserted(tx.clone()));
        self.replay_cash_holding()?;
        Ok(tx)
    }

    /// Applies a pre-built transaction that takes cash out — a Withdrawal (CSH-032), an
    /// Account Fee (AFE-020). The cash replay judges it on its date (CSH-031, CSH-082); a
    /// rejected transaction is never left in `self.transactions`.
    pub fn apply_cash_debit(&mut self, tx: Transaction) -> StdResult<Transaction, AccountError> {
        self.transactions.push(tx.clone());
        self.pending_changes
            .push(AccountChange::TransactionInserted(tx.clone()));
        if let Err(e) = self.replay_cash_holding() {
            self.transactions.pop();
            self.pending_changes.pop();
            return Err(e);
        }
        Ok(tx)
    }

    /// Replays the cash holding from scratch over every transaction that moves cash
    /// (`cash_effect`; an opening balance moves none, CSH-060), in the order CSH-082 gives.
    /// Raises `InsufficientCash` when a day would end below zero (CSH-080).
    ///
    /// On success, queues a `HoldingUpserted` change and updates `self.holdings` in
    /// memory. CSH-013: the Cash Holding is never deleted here — it persists at
    /// quantity 0 when no cash remains (removed only when the account is deleted).
    ///
    /// Returns a typed `AccountError` rather than `anyhow::Result` because
    /// `InsufficientCash` is the only failure mode and callers benefit from knowing it
    /// statically.
    pub(super) fn replay_cash_holding(&mut self) -> Result<(), AccountError> {
        if self.cash_aside {
            self.replay_cash_holding_tolerantly();
            return Ok(());
        }
        let running = self.replayed_cash_balance(Invariants::Enforced)?;
        self.upsert_cash_holding(running, Invariants::Enforced)
    }

    /// `replay_cash_holding` with the insufficient-cash guard set aside (IMP-035A):
    /// the balance may go below zero.
    pub(super) fn replay_cash_holding_tolerantly(&mut self) {
        let running = self
            .replayed_cash_balance(Invariants::Tolerated)
            .unwrap_or(0);
        // A tolerated replay raises no guard, so it cannot fail.
        let _ = self.upsert_cash_holding(running, Invariants::Tolerated);
    }

    /// The cash balance the ledger replays to, walking the cash-affecting transactions day
    /// by day, a day's credits before its debits (CSH-082). `Invariants::Enforced` raises
    /// `InsufficientCash` at the debit a day's cash cannot cover (CSH-080);
    /// `Invariants::Tolerated` lets it.
    pub(super) fn replayed_cash_balance(
        &self,
        invariants: Invariants,
    ) -> Result<i64, AccountError> {
        self.cash_replayed(invariants, &[], None)
    }

    /// `replayed_cash_balance` over the ledger without the transactions `left_out` and with
    /// `added`, an amount credited on a date.
    pub(super) fn cash_replayed(
        &self,
        invariants: Invariants,
        left_out: &[String],
        added: Option<(Date, i64)>,
    ) -> Result<i64, AccountError> {
        // Every transaction that moves cash, `cash_effect` alone saying which, in date order
        // and within a day the credits before the debits, each group in the order entered
        // (CSH-082).
        let mut by_day: Vec<CashStep> = self
            .transactions
            .iter()
            .filter(|transaction| !left_out.contains(&transaction.id))
            .map(|transaction| (transaction, Self::cash_effect(transaction)))
            .filter(|(_, effect)| !matches!(effect, CashEffect::None))
            .map(|(transaction, effect)| CashStep {
                date: transaction.date,
                out: matches!(effect, CashEffect::Out(_)),
                entered: &transaction.created_at,
                effect,
            })
            .collect();
        if let Some((date, amount)) = added {
            by_day.push(CashStep {
                date,
                out: false,
                entered: "",
                effect: CashEffect::In(amount),
            });
        }
        by_day.sort_by(|a, b| (a.date, a.out, a.entered).cmp(&(b.date, b.out, b.entered)));

        let mut running: i64 = 0;
        for step in by_day {
            match step.effect {
                CashEffect::In(amount) => running = running.saturating_add(amount),
                CashEffect::Out(amount) => {
                    if invariants == Invariants::Enforced && running < amount {
                        return Err(AccountError::InsufficientCash {
                            current_balance_micros: running,
                            currency: self.currency.clone(),
                        });
                    }
                    running = running.saturating_sub(amount);
                }
                CashEffect::None => {}
            }
        }
        Ok(running)
    }

    /// Upserts the Cash Holding at `running` with average_price = 1.0,
    /// total_realized_pnl = 0, last_sold_date = None — invariants from the spec entity
    /// definition. CSH-013 — the Cash Holding persists for the account's lifetime: unlike
    /// other holdings (TRX-034) it is never deleted by transaction cleanup; it stays at
    /// quantity 0 when the account holds no cash and is removed only with the account.
    /// Enforced, the holding is validated like any write; tolerated, an overdrawn
    /// balance is kept as the arithmetic says.
    pub(super) fn upsert_cash_holding(
        &mut self,
        running: i64,
        invariants: Invariants,
    ) -> Result<(), AccountError> {
        let cash_asset_id = self.cash_asset_id();
        let existing_id = self
            .holdings
            .iter()
            .find(|h| h.asset_id == cash_asset_id)
            .map(|existing| existing.id.clone());
        let holding = match (invariants, existing_id) {
            (Invariants::Enforced, Some(id)) => Holding::with_id(
                id,
                self.id.clone(),
                cash_asset_id,
                running,
                1_000_000,
                0,
                None,
            )?,
            (Invariants::Enforced, None) => {
                Holding::new(self.id.clone(), cash_asset_id, running, 1_000_000, 0, None)?
            }
            (Invariants::Tolerated, id) => Holding::restore(
                id.unwrap_or_else(|| Uuid::new_v4().to_string()),
                self.id.clone(),
                cash_asset_id,
                running,
                1_000_000,
                0,
                None,
            ),
        };
        self.pending_changes
            .push(AccountChange::HoldingUpserted(holding.clone()));
        self.upsert_holding_in_memory(holding);
        Ok(())
    }

    /// The cash a transaction moves on the account's cash line: Deposit / Sell / Dividend /
    /// a return of capital (ROC-020) bring in their total, Withdrawal / Account Fee / Purchase take out theirs, a cash transfer's sides
    /// bring in and take out theirs (TRF-073), interest on the cash line brings in its
    /// quantity (INT-023); every other type moves no cash (SPL-010).
    pub(crate) fn cash_effect(transaction: &Transaction) -> CashEffect {
        match transaction.transaction_type {
            // SHX-021 — a share exchange's cash part credits what was paid.
            TransactionType::Deposit
            | TransactionType::Sell
            | TransactionType::Fraction
            | TransactionType::Dividend
            | TransactionType::ReturnOfCapital
            | TransactionType::ShareExchangeCash => CashEffect::In(transaction.total_amount),
            TransactionType::Withdrawal
            | TransactionType::AccountFee
            | TransactionType::Purchase => CashEffect::Out(transaction.total_amount),
            // TRF-073 — a cash transfer in is a credit and a cash transfer out a debit; a
            // transfer of any other asset moves no cash (TRF-020).
            TransactionType::TransferIn if transaction.is_cash_transfer_side() => {
                CashEffect::In(transaction.total_amount)
            }
            TransactionType::TransferOut if transaction.is_cash_transfer_side() => {
                CashEffect::Out(transaction.total_amount)
            }
            // INT-023 — interest on the cash line credits the balance by `quantity`;
            // interest on a non-cash asset never touches cash.
            TransactionType::Interest
                if crate::core::cash::is_cash_asset(&transaction.asset_id) =>
            {
                CashEffect::In(transaction.quantity)
            }
            TransactionType::Interest
            | TransactionType::OpeningBalance
            | TransactionType::FreeShares
            | TransactionType::ManagementFee
            | TransactionType::Split
            | TransactionType::WriteOff
            | TransactionType::TransferOut
            | TransactionType::TransferIn
            | TransactionType::ShareExchangeGiven
            | TransactionType::ShareExchangeReceived => CashEffect::None,
        }
    }

    /// Cash balance as of `as_of_date` (inclusive), reconstructed from the cash effect of
    /// each transaction (`cash_effect`).  Clamped at 0. A read-only
    /// valuation over already-validated history, mirroring the placement of
    /// `reconstruct_holding_as_of`.
    pub(crate) fn cash_balance_as_of(transactions: &[Transaction], as_of_date: Date) -> i64 {
        let mut balance: i128 = 0;
        for transaction in transactions {
            if transaction.date > as_of_date {
                continue;
            }
            balance += Self::cash_effect(transaction).signed() as i128;
        }
        let value = balance.max(0);
        debug_assert!(
            value <= i64::MAX as i128 && value >= i64::MIN as i128,
            "cash_balance_as_of overflows i64: {value}"
        );
        value as i64
    }
}

/// Test-only convenience helpers for cash recording. Production code composes
/// the same logic at the application layer (`AccountService::record_deposit` /
/// `record_withdrawal`); these helpers exist purely so existing tests can
/// continue to call `acc.record_deposit(...)` without spelling out the
/// factory + apply two-step on every line. They return `AccountError`
/// directly (the only possible non-input failure source on valid test data);
/// factory failures are `.expect()`-ed since test inputs are assumed valid.
#[cfg(test)]
impl Account {
    /// Test-only helper mirroring the legacy production wrapper. `pub(crate)`
    /// so non-test code in other crates can never accidentally call it.
    /// Tests passing `amount <= 0` will panic via the factory's
    /// `AmountNotPositive` (caught by `.expect()`); to assert that error type
    /// directly, call `Transaction::new_deposit` instead of this helper.
    pub(crate) fn record_deposit(
        &mut self,
        date: EntryDate,
        amount: i64,
        note: Option<String>,
    ) -> StdResult<Transaction, AccountError> {
        let tx =
            Transaction::new_deposit(self.id.clone(), self.cash_asset_id(), date, amount, note)
                .expect("test transaction inputs must be valid");
        self.apply_deposit(tx)
    }

    /// Test-only helper mirroring the legacy production wrapper. See
    /// `record_deposit` for the panic-on-invalid-input contract.
    pub(crate) fn record_withdrawal(
        &mut self,
        date: EntryDate,
        amount: i64,
        note: Option<String>,
    ) -> StdResult<Transaction, AccountError> {
        let tx =
            Transaction::new_withdrawal(self.id.clone(), self.cash_asset_id(), date, amount, note)
                .expect("test transaction inputs must be valid");
        self.apply_cash_debit(tx)
    }
}
