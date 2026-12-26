//! What an account already held, entered as an opening balance (TRX-042 to TRX-066): its
//! recording, its check and its unit price.

use crate::context::account::domain::EntryDate;
use anyhow::{anyhow, Result};
use std::result::Result as StdResult;

use super::{Account, AccountChange, Transaction, TransactionType};
use crate::context::account::error::AccountError;
use crate::shared::domain::quantity::QUANTITY_UNIT;

/// What the user should know about an opening balance that can be recorded (TRX-066).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpeningBalanceNotice {
    /// TRX-065 — its total cost is 0: it declares no net invested amount, so the account's
    /// lifetime performance may not be computed (PRF-087) or may be overstated.
    pub zero_cost: bool,
}

impl Account {
    /// Seeds a holding directly from a quantity and total cost, without full transaction history
    /// (TRX-042, TRX-047, TRX-048).
    ///
    /// `total_amount = total_cost` (direct). `unit_price = floor(total_cost * QUANTITY_UNIT / quantity)`.
    /// `fees = 0`. `exchange_rate` never changes the cost: it values the holding (FXR-038).
    /// TRX-026 formula does not apply.
    /// OpeningBalance rows participate in VWAP identically to Purchase (TRX-048).
    /// The cash line cannot be seeded via an opening balance (CSH-061); initial
    /// cash is recorded via a Deposit instead.
    pub fn open_holding(
        &mut self,
        asset_id: String,
        date: EntryDate,
        quantity: i64,
        total_cost: i64,
        exchange_rate: i64,
    ) -> Result<&Transaction> {
        Self::preview_opening_balance(&asset_id, date, quantity, total_cost, exchange_rate)?;
        let (unit_price, total_cost) =
            Self::derive_opening_balance_from_total(total_cost, quantity)?;
        let tx = Transaction::new(
            self.id.clone(),
            asset_id.clone(),
            TransactionType::OpeningBalance,
            date,
            quantity,
            unit_price,
            exchange_rate,
            0, // fees = 0 (TRX-047)
            total_cost,
            None, // no note
            None, // realized_pnl not applicable
        )?;
        self.transactions.push(tx);
        let tx_ref = self
            .transactions
            .last()
            .ok_or_else(|| anyhow!("BUG: tx list empty after push in account {}", self.id))?;

        let pair_txs: Vec<&Transaction> = self
            .transactions
            .iter()
            .filter(|t| t.asset_id == asset_id)
            .collect();
        let (holding, _) = self.recalculate_holding(&asset_id, &pair_txs)?;

        self.pending_changes
            .push(AccountChange::TransactionInserted(tx_ref.clone()));
        self.pending_changes
            .push(AccountChange::HoldingUpserted(holding.clone()));
        self.upsert_holding_in_memory(holding);

        self.transactions
            .last()
            .ok_or_else(|| anyhow!("BUG: tx list empty after push in account {}", self.id))
    }

    /// TRX-066 — an opening balance checked as recording it would be, nothing written.
    /// Returns what the user should know about it.
    pub fn preview_opening_balance(
        asset_id: &str,
        date: EntryDate,
        quantity: i64,
        total_cost: i64,
        exchange_rate: i64,
    ) -> StdResult<OpeningBalanceNotice, AccountError> {
        Self::ensure_opening_figures(asset_id, quantity, total_cost, exchange_rate)?;
        Transaction::validate_date(date)?;
        Ok(OpeningBalanceNotice {
            zero_cost: total_cost == 0,
        })
    }

    /// CSH-061 / TRX-044 / TRX-045 / TRX-047 — what an opening balance names, how much of it
    /// and its rate, checked before its date (TRX-066).
    pub(crate) fn ensure_opening_figures(
        asset_id: &str,
        quantity: i64,
        total_cost: i64,
        exchange_rate: i64,
    ) -> StdResult<(), AccountError> {
        // CSH-061 — the cash line is never seeded via an opening balance; a
        // cash-line OpeningBalance would count as a typed-cost flow in the
        // performance bridge while contributing nothing to end value.
        if crate::core::cash::is_cash_asset(asset_id) {
            return Err(AccountError::OpeningBalanceOnCashAsset);
        }
        Transaction::ensure_quantity(quantity)?;
        // TRX-045 — a zero-cost position is valid (e.g. a mined / gifted /
        // airdropped asset seeded as a starting position); only a negative
        // total cost is rejected.
        let (unit_price, _) = Self::derive_opening_balance_from_total(total_cost, quantity)?;
        // TRX-020 — the draft refuses what recording would: a figure past the limit.
        Transaction::ensure_amount(total_cost)?;
        Transaction::ensure_amount(unit_price)?;
        // TRX-047 — its rate is within TRX-020's bounds.
        if exchange_rate <= 0 {
            return Err(AccountError::ExchangeRateNotPositive);
        }
        Transaction::ensure_amount(exchange_rate)
    }

    /// TRX-047 — an opening balance's unit price from its total cost:
    /// `floor(total_cost × QUANTITY_UNIT / quantity)`; a negative total cost (TRX-045) and a
    /// non-positive quantity (TRX-044) are rejected.
    /// Returns `(unit_price, total_cost)`.
    pub(super) fn derive_opening_balance_from_total(
        total_cost: i64,
        quantity: i64,
    ) -> StdResult<(i64, i64), AccountError> {
        if quantity <= 0 {
            return Err(AccountError::QuantityNotPositive);
        }
        if total_cost < 0 {
            return Err(AccountError::InvalidTotalCost);
        }
        // Saturated, never wrapped: a unit price past the limit is refused (TRX-020).
        Ok((
            crate::shared::domain::amount::saturate(
                total_cost as i128 * QUANTITY_UNIT / quantity as i128,
            ),
            total_cost,
        ))
    }
}
