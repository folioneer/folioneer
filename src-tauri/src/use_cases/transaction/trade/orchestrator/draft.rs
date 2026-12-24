//! A purchase, a sale or a corrected dividend checked as it is entered, nothing written
//! (TRX-062).

use super::TradeUseCase;
use crate::context::account::{
    date_entered, Account, EnteredAmount, RecordingOp, TradeOp, TransactionType,
};
use crate::use_cases::transaction::shared::{
    exchange_rate_for, TransactionDraftError, TransactionDraftTask,
};

/// What a transaction draft is (TRX-062): a purchase, a sale, or a dividend being corrected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, specta::Type)]
pub enum DraftKind {
    /// A purchase.
    Purchase,
    /// A sale of a held position.
    Sell,
    /// A recorded dividend being corrected (DIV-040): the quantity carries its amount, and
    /// what was entered is a unit price with its rate — a dividend has no typed total.
    Dividend,
}

/// A transaction draft: a purchase or sale as the user is still entering it (TRX-062).
/// Empty strings are fields not filled yet; amounts are in micros.
#[derive(Debug, Clone)]
pub struct TransactionDraft {
    /// Purchase or sale.
    pub kind: DraftKind,
    /// The account, empty until chosen.
    pub account_id: String,
    /// The asset, empty until chosen.
    pub asset_id: String,
    /// ISO date, empty until entered.
    pub date: String,
    /// Quantity.
    pub quantity: i64,
    /// What the user entered: a unit price or a typed total, with rate and fees.
    pub entered: EnteredAmount,
    /// The transaction being corrected, if any — a correction is not checked for
    /// oversell here: recording it replays the ledger (SEL-030).
    pub correcting: Option<String>,
}

/// What recording a draft would store (TRX-062): the form shows the total.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, specta::Type)]
pub struct TransactionPreview {
    /// Unit price in the asset's currency.
    pub unit_price: i64,
    /// Total in account currency.
    pub total_amount: i64,
    /// The gain a new sale would realize (TDI-030), in account currency: its proceeds minus
    /// the cost, as of its date, of the quantity sold under the account's cost basis method
    /// (CBM-022). `None` for anything but a new sale (TDI-031); a sale that cannot be recorded
    /// is the draft's refusal instead.
    pub realized_pnl: Option<i64>,
}

impl TradeUseCase {
    /// Checks a transaction draft without writing anything (TRX-062): the first problem, or
    /// the unit price and total recording it would store.
    pub async fn validate_draft(
        &self,
        draft: TransactionDraft,
    ) -> Result<TransactionPreview, TransactionDraftError> {
        let missing = |value: &str| value.trim().is_empty();
        if missing(&draft.account_id) {
            return Err(TransactionDraftTask::AccountMissing.into());
        }
        if missing(&draft.asset_id) {
            return Err(TransactionDraftTask::AssetMissing.into());
        }
        if missing(&draft.date) {
            return Err(TransactionDraftTask::DateMissing.into());
        }
        let transaction_type = match draft.kind {
            DraftKind::Purchase => TransactionType::Purchase,
            DraftKind::Sell => TransactionType::Sell,
            // DIV-040 — a corrected dividend totals its amount at the exchange rate.
            DraftKind::Dividend => {
                let (unit_price, exchange_rate, fees) = match draft.entered {
                    EnteredAmount::UnitPrice {
                        unit_price,
                        exchange_rate,
                        fees,
                    } => (unit_price, exchange_rate, fees),
                    EnteredAmount::Total {
                        exchange_rate,
                        fees,
                        ..
                    } => (0, exchange_rate, fees),
                };
                // DIV-022A — what the correction would refuse, the draft reports.
                exchange_rate_for(
                    &self.account_service,
                    &*self.asset_service,
                    &draft.account_id,
                    &draft.asset_id,
                    Some(exchange_rate),
                )
                .await?;
                let total_amount = Account::preview_dividend_correction(
                    date_entered(&draft.date)?,
                    draft.quantity,
                    unit_price,
                    exchange_rate,
                    fees,
                )?;
                return Ok(TransactionPreview {
                    unit_price,
                    total_amount,
                    realized_pnl: None,
                });
            }
        };
        // CSH-062 — recording would refuse the cash line; so does the draft.
        Account::ensure_tradable(&draft.asset_id)?;
        let date = date_entered(&draft.date)?;
        let (unit_price, total_amount) =
            Account::preview_trade(transaction_type, date, draft.quantity, draft.entered)?;
        let mut realized_pnl = None;
        if draft.kind == DraftKind::Sell && draft.correcting.is_none() {
            // SEL-012 / SEL-021 / SEL-032 — the account's own recording, in memory: refused
            // as recording refuses, and the gain it would realize (TDI-030).
            let (exchange_rate, fees, typed_total) = match draft.entered {
                EnteredAmount::UnitPrice {
                    exchange_rate,
                    fees,
                    ..
                } => (exchange_rate, fees, None),
                EnteredAmount::Total {
                    total,
                    exchange_rate,
                    fees,
                } => (exchange_rate, fees, Some(total)),
            };
            let recorded = self
                .account_service
                .check_draft_recording(
                    &draft.account_id,
                    RecordingOp::Sell(TradeOp {
                        asset_id: draft.asset_id.clone(),
                        date,
                        quantity: draft.quantity,
                        unit_price,
                        exchange_rate,
                        fees,
                        total_amount: typed_total,
                        note: None,
                    }),
                )
                .await?;
            realized_pnl = recorded.realized_pnl;
        }
        Ok(TransactionPreview {
            unit_price,
            total_amount,
            realized_pnl,
        })
    }
}
