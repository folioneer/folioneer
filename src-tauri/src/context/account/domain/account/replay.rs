//! A holding's transactions replayed in chronological order: what it holds, its average price,
//! what it realized and the day it closed (SEL-024, TRX-036, CBM).

use super::super::cost_basis::{share_of, CostBasis, LotTake, PaidBack};
use super::*;
use jiff::civil::Date;

/// CBM-024 — the lots each transfer out carries, by transaction id.
pub(super) type CarriedByTransfer = std::collections::HashMap<String, Vec<CarriedLot>>;

/// What `Account::replay_pair` gives for one (account, asset) pair.
pub(super) struct ReplayedPair {
    pub(super) quantity: i128,
    pub(super) average_price: i64,
    pub(super) total_realized_pnl: i64,
    pub(super) last_sold_date: Option<Date>,
    /// A sale's or write-off's realized P&L, a return of capital beyond cost, a transfer
    /// out's cost, by transaction id.
    pub(super) pnl_map: std::collections::HashMap<String, i64>,
    /// The cost basis as the replay left it: its lots are read only when shown (CBM-034).
    pub(super) basis: CostBasis,
    /// EXP-026 — what each removal took, and each return of capital lowered, lot by lot, by
    /// transaction id; none under the weighted average.
    pub(super) takes: std::collections::HashMap<String, Vec<LotTake>>,
    /// ROC-050 — what each return of capital found and took at its place, by transaction id.
    pub(super) paid_back: std::collections::HashMap<String, PaidBack>,
    /// CBM-024 — the lots each transfer out carries, by transaction id; none under the
    /// weighted average.
    pub(super) carried: CarriedByTransfer,
    /// DIV-074 — the dividends counted for what is held, in money micro-units.
    pub(super) dividends_counted: i64,
}

/// What a holding held before a transaction: what a removal's share is taken of.
struct Before {
    quantity: i128,
    /// In money micro-units.
    cost: i128,
}

impl Before {
    fn of(basis: &CostBasis) -> Self {
        Self {
            quantity: basis.quantity(),
            cost: basis.cost() / QUANTITY_UNIT,
        }
    }

    /// DIV-074 to DIV-077 — the dividends counted after `t`, of the `counted` ones before it:
    /// a dividend adds its own, and what takes a part of the cost away takes the same part of
    /// them, or the part of the units it takes when they cost nothing; none once nothing is
    /// held.
    fn dividends_left(&self, counted: i64, t: &Transaction, basis: &CostBasis) -> i64 {
        if basis.quantity() <= 0 {
            return 0;
        }
        if t.transaction_type == TransactionType::Dividend {
            return counted.saturating_add(t.total_amount);
        }
        if !t.transaction_type.takes_cost_away() {
            return counted;
        }
        let (left, before) = if self.cost > 0 {
            (basis.cost() / QUANTITY_UNIT, self.cost)
        } else {
            (basis.quantity(), self.quantity)
        };
        let left = left.clamp(0, before);
        share_of(counted as i128, left, before.max(1)) as i64
    }
}

impl Account {
    /// DIV-071 / DIV-074 — the dividends of `asset_id` that still count for what the account
    /// holds of it, on `as_of` when given: those received while it was held, less the share of
    /// each removal. Nothing is refused.
    pub(crate) fn dividends_counted(
        transactions: &[Transaction],
        asset_id: &str,
        as_of: Option<Date>,
        method: CostBasisMethod,
    ) -> i64 {
        let pair: Vec<&Transaction> = transactions
            .iter()
            .filter(|t| t.asset_id == asset_id && as_of.is_none_or(|date| t.date <= date))
            .collect();
        // Tolerated, the replay refuses nothing.
        Self::replay_pair(&pair, method, false).map_or(0, |replayed| replayed.dividends_counted)
    }

    /// Full chronological recalculation of Holding state and realized P&L for the given
    /// transaction slice (TRX-030, SEL-024, SEL-025, SEL-026, SEL-027, SEL-032).
    ///
    /// Returns `(updated_holding, sell_tx_id → realized_pnl)`.
    /// Returns `AccountError::CascadingOversell` if any sell exceeds running qty.
    pub(super) fn recalculate_holding(
        &self,
        asset_id: &str,
        transactions: &[&Transaction],
    ) -> Result<(Holding, std::collections::HashMap<String, i64>)> {
        self.replay_holding_with_lots(asset_id, transactions)
            .map(|(holding, pnl_map, _)| (holding, pnl_map))
    }

    /// `recalculate_holding`, with the lots each transfer out carries (CBM-024).
    pub(super) fn replay_holding_with_lots(
        &self,
        asset_id: &str,
        transactions: &[&Transaction],
    ) -> Result<(
        Holding,
        std::collections::HashMap<String, i64>,
        CarriedByTransfer,
    )> {
        let replayed = Self::replay_pair(transactions, self.cost_basis_method, true)?;
        let total_quantity = replayed.quantity;
        let average_price = replayed.average_price;
        let total_realized_pnl = replayed.total_realized_pnl;
        let last_sold_date = replayed.last_sold_date;
        let pnl_map = replayed.pnl_map;
        let carried = replayed.carried;

        // TRX-024C — a holding past what storage holds is refused.
        let quantity =
            i64::try_from(total_quantity).map_err(|_| AccountError::QuantityOutOfRange)?;

        let existing_id = self
            .holdings
            .iter()
            .find(|h| h.asset_id == asset_id)
            .map(|existing| existing.id.clone());
        let holding = match existing_id {
            Some(id) => Holding::with_id(
                id,
                self.id.clone(),
                asset_id.to_string(),
                quantity,
                average_price,
                total_realized_pnl,
                last_sold_date,
            )?,
            None => Holding::new(
                self.id.clone(),
                asset_id.to_string(),
                quantity,
                average_price,
                total_realized_pnl,
                last_sold_date,
            )?,
        };

        Ok((holding, pnl_map, carried))
    }

    /// One (account, asset) pair replayed in chronological order (SEL-024, TRX-036) under
    /// `method` (CBM): its quantity, average price, realized P&L and closing date, and for
    /// each sale, write-off and return of capital its realized P&L and for each transfer out
    /// the cost it moved, by id (TRF-020/023). `enforced`, a sale, a fee or a transfer beyond
    /// the position, a split on a closed position or one that collapses it is refused
    /// (SEL-030/031, FEE-027, SPL-012/021); otherwise the arithmetic stands.
    #[expect(clippy::too_many_lines, reason = "not cut yet")]
    pub(super) fn replay_pair(
        transactions: &[&Transaction],
        method: CostBasisMethod,
        enforced: bool,
    ) -> Result<ReplayedPair> {
        let mut txs_by_date: Vec<&Transaction> = transactions.to_vec();
        txs_by_date.sort_by(|a, b| a.replay_order(b));
        let mut basis = CostBasis::new(method);
        let mut last_vwap: i64 = 0;
        let mut pnl_map = std::collections::HashMap::new();
        // EXP-026 — what each removal took, lot by lot, under FIFO.
        let mut takes = std::collections::HashMap::new();
        let mut carried = std::collections::HashMap::new();
        let mut paid_back = std::collections::HashMap::new();
        let mut total_realized_pnl: i64 = 0;
        let mut last_sold_date: Option<Date> = None;
        let mut dividends_counted: i64 = 0;
        let beyond =
            |basis: &CostBasis, t: &Transaction| enforced && t.quantity as i128 > basis.quantity();
        for t in &txs_by_date {
            let before = Before::of(&basis);
            match t.transaction_type {
                // TRX-030/048, TRF-020, CBM-020 — units in at their cost.
                TransactionType::Purchase | TransactionType::OpeningBalance => {
                    basis.acquire(t.date, t.quantity, t.total_amount)
                }
                // CBM-024 — a transfer in brings the lots it carries, each at its date; one
                // that carries none, one lot dated the transfer.
                // SHX-022 / SHX-023 — a share exchange's received side, the same way.
                TransactionType::TransferIn | TransactionType::ShareExchangeReceived
                    if t.carries_its_lots() =>
                {
                    basis.acquire_carried(&t.carried_lots)
                }
                TransactionType::TransferIn | TransactionType::ShareExchangeReceived => {
                    basis.acquire(t.date, t.quantity, t.total_amount)
                }
                // TRF-020/023/024, SHX-020 — a transfer out and a share exchange's given side
                // leave at their cost (CBM-022), the cost moved kept in the map under the id;
                // they realize nothing and, leaving nothing held, close the position as a sale
                // does.
                // SHX-020A / SHX-012A — a spin-off's given side takes no units and moves the
                // percentage of the cost, lot by lot under FIFO; the original must still be
                // held at its date. It closes nothing.
                TransactionType::ShareExchangeGiven if t.is_spin_off_given() => {
                    if enforced && basis.quantity() <= 0 {
                        return Err(AccountError::CascadingOversell.into());
                    }
                    let taken = basis.lower(t.spin_off_percentage.unwrap_or(0));
                    if !basis.last_takes().is_empty() {
                        // EXP-026 / SHX-053 — the export's lots: no units taken, the cost
                        // given; the lots carried keep the units held for SHX-023A.
                        let exported = basis
                            .last_takes()
                            .iter()
                            .map(|take| LotTake {
                                quantity: 0,
                                ..take.clone()
                            })
                            .collect();
                        takes.insert(t.id.clone(), exported);
                        carried.insert(
                            t.id.clone(),
                            CarriedLot::taken(basis.last_takes(), taken.cost),
                        );
                    }
                    pnl_map.insert(t.id.clone(), taken.cost);
                }
                TransactionType::TransferOut | TransactionType::ShareExchangeGiven => {
                    if beyond(&basis, t) {
                        return Err(AccountError::CascadingOversell.into());
                    }
                    let taken = basis.take(t.quantity);
                    if !basis.last_takes().is_empty() {
                        takes.insert(t.id.clone(), basis.last_takes().to_vec());
                        carried.insert(
                            t.id.clone(),
                            CarriedLot::taken(basis.last_takes(), taken.cost),
                        );
                    }
                    last_vwap = taken.average_before;
                    pnl_map.insert(t.id.clone(), taken.cost);
                    if basis.quantity() <= 0 {
                        last_sold_date = Some(t.date);
                    }
                }
                // SEL-024, WOF-020/021, CBM-022 — a sale realizes its proceeds minus the cost
                // of what it took; a write-off is a sale with no proceeds.
                TransactionType::Sell | TransactionType::Fraction | TransactionType::WriteOff => {
                    if beyond(&basis, t) {
                        return Err(AccountError::CascadingOversell.into());
                    }
                    let taken = basis.take(t.quantity);
                    if !basis.last_takes().is_empty() {
                        takes.insert(t.id.clone(), basis.last_takes().to_vec());
                    }
                    last_vwap = taken.average_before;
                    let pnl = t.total_amount - taken.cost;
                    pnl_map.insert(t.id.clone(), pnl);
                    total_realized_pnl = total_realized_pnl.saturating_add(pnl);
                    // The replay runs in date order: the sale at hand is the latest so far.
                    last_sold_date = Some(t.date);
                }
                // ROC-021 / ROC-022 — a return of capital lowers the cost by the cash credited
                // and realizes what the cost could not absorb; no unit moves, and it closes
                // nothing (ROC-023).
                TransactionType::ReturnOfCapital => {
                    let found = basis.pay_back(t.total_amount);
                    // EXP-026 — the export's lots: those it lowered, no units taken.
                    let lowered: Vec<LotTake> = basis
                        .last_takes()
                        .iter()
                        .filter(|take| take.cost > 0)
                        .cloned()
                        .collect();
                    if !lowered.is_empty() {
                        takes.insert(t.id.clone(), lowered);
                    }
                    pnl_map.insert(t.id.clone(), found.beyond_cost);
                    total_realized_pnl = total_realized_pnl.saturating_add(found.beyond_cost);
                    paid_back.insert(t.id.clone(), found);
                }
                // The cash line is replayed on its own (CSH-013); a Dividend never affects
                // the paying asset's holding (DIV-024).
                TransactionType::Deposit
                | TransactionType::Withdrawal
                | TransactionType::AccountFee
                | TransactionType::Dividend => {}
                // SHX-021 — a share exchange's cash part moves neither the quantity nor the
                // cost; its realized result, set when the exchange is placed, counts as a
                // sale's (SEL-024).
                TransactionType::ShareExchangeCash => {
                    total_realized_pnl =
                        total_realized_pnl.saturating_add(t.realized_pnl.unwrap_or(0));
                }
                // FSD-022/023, INT-024, CBM-020 — units in at no cost: the average dilutes.
                TransactionType::FreeShares | TransactionType::Interest => {
                    basis.acquire_free(t.date, t.quantity)
                }
                // FEE-023/027, CBM-023 — units out at no cost: the average concentrates; a fee
                // that finds fewer units than it removes is a downstream oversell. ACD-043A/043B —
                // one that leaves nothing held closes the position at its date.
                TransactionType::ManagementFee => {
                    if beyond(&basis, t) {
                        return Err(AccountError::CascadingOversell.into());
                    }
                    last_vwap = basis.shrink(t.quantity);
                    if basis.quantity() <= 0 {
                        last_sold_date = Some(t.date);
                    }
                }
                // SPL-020, CBM-025 — the quantity rescales by the factor, the cost kept; no
                // split on a closed position, none that floors an open one to zero.
                TransactionType::Split => {
                    if enforced && basis.quantity() == 0 {
                        return Err(AccountError::ClosedPosition.into());
                    }
                    if enforced && basis.quantity() * t.factor() as i128 / MICRO == 0 {
                        return Err(AccountError::SplitCollapsesPosition.into());
                    }
                    basis.split(t.factor());
                }
            }
            dividends_counted = before.dividends_left(dividends_counted, t, &basis);
        }
        // SEL-026 / TRX-040 / CBM-027 — at zero, the average price before the last removal.
        Ok(ReplayedPair {
            quantity: basis.quantity(),
            average_price: basis.average_price().unwrap_or(last_vwap),
            total_realized_pnl,
            last_sold_date,
            pnl_map,
            basis,
            takes,
            carried,
            paid_back,
            dividends_counted,
        })
    }
}

#[cfg(test)]
#[path = "replay_tests.rs"]
mod tests;
