use crate::context::account::error::AccountError;
use crate::shared::domain::quantity::quantity_text;
use anyhow::Result;
use async_trait::async_trait;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::result::Result as StdResult;
use uuid::Uuid;

/// Current state of a financial position: an asset held within an account (ADR-002).
/// All figures are stored as i64 fixed-point (ADR-001, TRX-024).
#[derive(Debug, Serialize, Deserialize, Clone, Type)]
pub struct Holding {
    /// Unique identifier.
    pub id: String,
    /// The account holding the asset.
    pub account_id: String,
    /// The financial asset held.
    pub asset_id: String,
    /// Current number of units held: hundred-millionths, the Cash Holding's balance in
    /// micro-units (TRX-024).
    pub quantity: i64,
    /// Volume-weighted average purchase price in account currency (micro-units).
    pub average_price: i64,
    /// Cumulative realized P&L from all sell transactions (micro-units, ACD-045).
    pub total_realized_pnl: i64,
    /// The date of the most recent sale, or of the transfer, exchange or management fee that
    /// left nothing held, if any (ACD-043, ACD-043A).
    #[specta(type = Option<String>)]
    pub last_sold_date: Option<Date>,
}

/// `HoldingSnapshot` as the window reads it: its quantity as decimal text (TRX-024B).
#[derive(Debug, Serialize, Clone, Type)]
#[specta(rename = "HoldingSnapshot")]
pub struct HoldingSnapshotView {
    /// Units held as of the queried date, 0 when nothing is held.
    pub quantity: String,
    /// VWAP cost basis per unit, account currency (micro-units), 0 when never held.
    pub average_price: i64,
}

/// Point-in-time reconstruction of a single holding's quantity and VWAP cost
/// basis as of a date — the read-only "as of" valuation behind the trade-dialog
/// insights (TDI-010). Fields are i64 fixed-point (ADR-001, TRX-024).
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct HoldingSnapshot {
    /// Units held as of the queried date (TRX-024), 0 when nothing is held.
    pub quantity: i64,
    /// VWAP cost basis per unit, account currency (micro-units), 0 when never held.
    pub average_price: i64,
}

/// What a split would make of a position (SPL-020): the holding on the split's date,
/// before and after the rescale: quantities read as decimal text (TRX-024B), prices in
/// micro-units.
#[derive(Debug, Serialize, Clone, PartialEq, Eq, Type)]
pub struct StockSplitPosition {
    /// Units held on the split's date, before it.
    #[serde(serialize_with = "crate::shared::domain::quantity::as_text")]
    #[specta(type = String)]
    pub old_quantity: i64,
    /// Average cost per unit before the split, account currency.
    pub old_average_price: i64,
    /// Units held once the split is applied.
    #[serde(serialize_with = "crate::shared::domain::quantity::as_text")]
    #[specta(type = String)]
    pub new_quantity: i64,
    /// Average cost per unit once the split is applied, account currency.
    pub new_average_price: i64,
}

/// Full point-in-time reconstruction of a holding as of a date: quantity, VWAP
/// cost basis, cumulative realized P&L, and the closing date. Backs the
/// account-details "as of a past date" view, which needs the realized-P&L and
/// last-sold figures the lighter [`HoldingSnapshot`] omits. Fields are i64 fixed-point
/// (ADR-001, TRX-024). Crate-internal: never crosses the wire.
#[derive(Default)]
pub(crate) struct HoldingAsOfReconstruction {
    /// Units held as of the queried date (TRX-024), 0 when nothing is held.
    pub quantity: i64,
    /// VWAP cost basis per unit, account currency (micro-units), 0 when never held.
    pub average_price: i64,
    /// Cumulative realized P&L from sells dated on or before the queried date.
    pub total_realized_pnl: i64,
    /// The same date as a holding's, over the transactions up to the queried date.
    pub last_sold_date: Option<Date>,
}

impl HoldingSnapshot {
    /// The snapshot of `asset_id` as the window reads it (TRX-024B).
    pub fn as_view(&self, asset_id: &str) -> HoldingSnapshotView {
        HoldingSnapshotView {
            quantity: quantity_text(asset_id, self.quantity),
            average_price: self.average_price,
        }
    }
}

impl Holding {
    /// Whether this is an active holding: a quantity above zero. A closed holding stays,
    /// at zero.
    pub fn is_active(&self) -> bool {
        self.quantity > 0
    }

    /// Creates a new Holding with a generated ID.
    pub fn new(
        account_id: String,
        asset_id: String,
        quantity: i64,
        average_price: i64,
        total_realized_pnl: i64,
        last_sold_date: Option<Date>,
    ) -> StdResult<Self, AccountError> {
        Self::validate(quantity, average_price)?;
        Ok(Self {
            id: Uuid::new_v4().to_string(),
            account_id,
            asset_id,
            quantity,
            average_price,
            total_realized_pnl,
            last_sold_date,
        })
    }

    /// Creates a Holding with a provided ID (used by use case for upsert).
    pub fn with_id(
        id: String,
        account_id: String,
        asset_id: String,
        quantity: i64,
        average_price: i64,
        total_realized_pnl: i64,
        last_sold_date: Option<Date>,
    ) -> StdResult<Self, AccountError> {
        Self::validate(quantity, average_price)?;
        Ok(Self {
            id,
            account_id,
            asset_id,
            quantity,
            average_price,
            total_realized_pnl,
            last_sold_date,
        })
    }

    /// Reconstructs a Holding from storage without validation.
    pub fn restore(
        id: String,
        account_id: String,
        asset_id: String,
        quantity: i64,
        average_price: i64,
        total_realized_pnl: i64,
        last_sold_date: Option<Date>,
    ) -> Self {
        Self {
            id,
            account_id,
            asset_id,
            quantity,
            average_price,
            total_realized_pnl,
            last_sold_date,
        }
    }

    fn validate(quantity: i64, average_price: i64) -> StdResult<(), AccountError> {
        if quantity < 0 {
            return Err(AccountError::NegativeQuantity);
        }
        if average_price < 0 {
            return Err(AccountError::NegativeAveragePrice);
        }
        Ok(())
    }
}

/// Interface for holding persistence.
#[cfg_attr(test, mockall::automock)]
#[async_trait]
pub trait HoldingRepository: Send + Sync {
    /// Fetches all holdings for a given account.
    async fn get_by_account(&self, account_id: &str) -> Result<Vec<Holding>>;
    /// Fetches a holding by account and asset.
    async fn get_by_account_asset(
        &self,
        account_id: &str,
        asset_id: &str,
    ) -> Result<Option<Holding>>;
    /// Creates or updates a holding atomically (INSERT OR REPLACE).
    async fn upsert(&self, holding: Holding) -> Result<Holding>;
    /// Deletes a holding by ID.
    async fn delete(&self, id: &str) -> Result<()>;
    /// Deletes a holding by account and asset (used when no transactions remain, TRX-034).
    async fn delete_by_account_asset(&self, account_id: &str, asset_id: &str) -> Result<()>;
    /// Returns true if any holding for the given asset has quantity > 0 (OQ-6).
    async fn has_active_holdings_for_asset(&self, asset_id: &str) -> Result<bool>;
    /// Counts holdings with quantity > 0 for a given account (ACC-020).
    async fn count_active_for_account(&self, account_id: &str) -> Result<u32>;
}

#[cfg(test)]
mod tests {
    use super::*;

    // TRX-024B — a snapshot and a split's position reach a surface as decimal text, every
    // decimal kept; the cash line on its own scale.
    #[test]
    fn trx_024b_a_position_reads_as_decimal_text() {
        let snapshot = HoldingSnapshot {
            quantity: 123_456_789,
            average_price: 50_000_000,
        };
        assert_eq!(snapshot.as_view("asset").quantity, "1.23456789");
        let cash = HoldingSnapshot {
            quantity: 1_500_000,
            average_price: 1_000_000,
        };
        assert_eq!(cash.as_view("system-cash-eur").quantity, "1.5");
        let position = StockSplitPosition {
            old_quantity: 100_000_000,
            old_average_price: 50_000_000,
            new_quantity: 200_000_001,
            new_average_price: 25_000_000,
        };
        let read = serde_json::to_value(position).unwrap();
        assert_eq!(read["old_quantity"], "1");
        assert_eq!(read["new_quantity"], "2.00000001");
        assert_eq!(read["old_average_price"], 50_000_000);
    }

    #[test]
    fn a_holding_is_active_above_a_quantity_of_zero() {
        let holding = |quantity: i64| {
            Holding::new(
                "acc".into(),
                "asset".into(),
                crate::shared::domain::quantity::from_surface(quantity),
                1_000_000,
                0,
                None,
            )
            .expect("holding")
        };
        assert!(holding(1).is_active());
        assert!(!holding(0).is_active());
    }
}
