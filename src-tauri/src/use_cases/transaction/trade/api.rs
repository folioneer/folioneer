// Allow unreachable lint as tauri::command and specta::specta macros generate false positives
#![allow(clippy::unreachable)]

use super::error::OpenHoldingError;
use super::{
    DraftKind, OpeningBalanceDraft, OpeningBalancePreview, TradeFigures, TradeUseCase,
    TransactionDraft, TransactionPreview,
};
use crate::context::account::{AccountError, EnteredAmount, TransactionView};
use crate::shared::domain::quantity::{
    read_scaled, stored_non_cash_quantity, stored_quantity, MONEY_DECIMALS,
};
use crate::use_cases::shared::entered_today::entered_today;
use crate::use_cases::transaction::shared::TransactionDraftError;
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::State;

/// Parameters for recording an opening balance for an asset in an account (TRX-042).
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct OpenHoldingDTO {
    /// Account where the opening balance is recorded.
    pub account_id: String,
    /// Financial asset being seeded.
    pub asset_id: String,
    /// Date of the opening balance (YYYY-MM-DD).
    pub date: String,
    /// Quantity as decimal text; strictly positive (TRX-044).
    pub quantity: String,
    /// Total cost paid in account currency (micro-units); zero or more (TRX-045).
    pub total_cost: i64,
    /// Exchange rate asset→account currency (micro-units); needed between two currencies
    /// (TRX-014).
    pub exchange_rate: Option<i64>,
}

/// Parameters for recording a purchase of an asset into an account.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct BuyHoldingDTO {
    /// Account where the purchase is recorded.
    pub account_id: String,
    /// Financial asset being purchased.
    pub asset_id: String,
    /// Transaction date (YYYY-MM-DD).
    pub date: String,
    /// Quantity as decimal text.
    pub quantity: String,
    /// Unit price in asset currency (micro-units).
    pub unit_price: i64,
    /// Exchange rate asset→account currency (micro-units).
    pub exchange_rate: i64,
    /// Fees in account currency (micro-units).
    pub fees: i64,
    /// All-in total debited by the broker in account currency (micro-units),
    /// fees included (TRX-060). When provided it is stored verbatim and
    /// `unit_price` is derived from it.
    pub total_amount: Option<i64>,
    /// Optional user note.
    pub note: Option<String>,
}

/// Parameters for recording a sale of an asset from an account.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct SellHoldingDTO {
    /// Account where the sale is recorded.
    pub account_id: String,
    /// Financial asset being sold.
    pub asset_id: String,
    /// Transaction date (YYYY-MM-DD).
    pub date: String,
    /// Quantity as decimal text.
    pub quantity: String,
    /// Unit price in asset currency (micro-units).
    pub unit_price: i64,
    /// Exchange rate asset→account currency (micro-units).
    pub exchange_rate: i64,
    /// Fees in account currency (micro-units).
    pub fees: i64,
    /// All-in net proceeds credited by the broker in account currency
    /// (micro-units), after fees (SEL-050). When provided it is stored verbatim
    /// and `unit_price` is derived from it.
    pub total_amount: Option<i64>,
    /// Optional user note.
    pub note: Option<String>,
}

/// TRX-024B — a quantity the window sent as decimal text, as stored.
fn read_quantity(asset_id: &str, text: &str) -> Result<i64, AccountError> {
    Ok(stored_quantity(asset_id, text)?)
}

/// Seeds a holding directly from a known quantity and total cost (TRX-042, TRX-047).
#[tauri::command]
#[specta::specta]
pub async fn open_holding(
    uc: State<'_, TradeUseCase>,
    dto: OpenHoldingDTO,
) -> Result<TransactionView, OpenHoldingError> {
    let quantity = read_quantity(&dto.asset_id, &dto.quantity)?;
    uc.open_holding(
        &dto.account_id,
        dto.asset_id,
        entered_today(&dto.date)?,
        quantity,
        dto.total_cost,
        dto.exchange_rate,
    )
    .await
    .map(|transaction| TransactionView::from(&transaction))
}

/// Records a purchase of an asset into an account (TRX-027).
#[tauri::command]
#[specta::specta]
pub async fn buy_holding(
    uc: State<'_, TradeUseCase>,
    dto: BuyHoldingDTO,
) -> Result<TransactionView, AccountError> {
    let quantity = read_quantity(&dto.asset_id, &dto.quantity)?;
    uc.buy_holding(
        &dto.account_id,
        TradeFigures {
            asset_id: dto.asset_id,
            date: entered_today(&dto.date)?,
            quantity,
            unit_price: dto.unit_price,
            exchange_rate: Some(dto.exchange_rate),
            fees: dto.fees,
            total_amount: dto.total_amount,
            note: dto.note,
        },
    )
    .await
    .map(|transaction| TransactionView::from(&transaction))
}

/// Records a sale of an asset from an account (SEL-012, SEL-021, SEL-023, SEL-024).
#[tauri::command]
#[specta::specta]
pub async fn sell_holding(
    uc: State<'_, TradeUseCase>,
    dto: SellHoldingDTO,
) -> Result<TransactionView, AccountError> {
    let quantity = read_quantity(&dto.asset_id, &dto.quantity)?;
    uc.sell_holding(
        &dto.account_id,
        TradeFigures {
            asset_id: dto.asset_id,
            date: entered_today(&dto.date)?,
            quantity,
            unit_price: dto.unit_price,
            exchange_rate: Some(dto.exchange_rate),
            fees: dto.fees,
            total_amount: dto.total_amount,
            note: dto.note,
        },
    )
    .await
    .map(|transaction| TransactionView::from(&transaction))
}

/// A transaction draft as the window sends it: the quantity as decimal text (TRX-024B); a
/// dividend's draft carries its amount there, a return of capital's its total received, which
/// are money (TRX-062).
#[derive(Debug, Clone, Deserialize, Type)]
#[serde(deny_unknown_fields)]
#[specta(rename = "TransactionDraft")]
pub struct TransactionDraftDTO {
    /// What is drafted.
    pub kind: DraftKind,
    /// The account, empty until chosen.
    pub account_id: String,
    /// The asset, empty until chosen.
    pub asset_id: String,
    /// ISO date, empty until entered.
    pub date: String,
    /// Quantity, as decimal text; `0` until entered.
    pub quantity: String,
    /// The currency of a dividend's or a return of capital's amount, as said (DIV-029); a
    /// rate of 0 in `entered` is one not typed.
    #[serde(default)]
    pub currency: Option<String>,
    /// What the user entered: a unit price or a typed total, with rate and fees.
    pub entered: EnteredAmount,
    /// The transaction being corrected, if any.
    pub correcting: Option<String>,
}

impl TransactionDraftDTO {
    fn into_draft(self) -> Result<TransactionDraft, AccountError> {
        let quantity = if self.kind.quantity_is_money() {
            read_scaled(&self.quantity, MONEY_DECIMALS)?
        } else {
            stored_non_cash_quantity(&self.quantity)?
        };
        Ok(TransactionDraft {
            kind: self.kind,
            account_id: self.account_id,
            asset_id: self.asset_id,
            date: self.date,
            quantity,
            currency: self.currency,
            entered: self.entered,
            correcting: self.correcting,
        })
    }
}

/// An opening balance draft as the window sends it: the quantity as decimal text (TRX-024B).
#[derive(Debug, Clone, Deserialize, Type)]
#[serde(deny_unknown_fields)]
#[specta(rename = "OpeningBalanceDraft")]
pub struct OpeningBalanceDraftDTO {
    /// The account, empty until chosen.
    pub account_id: String,
    /// The asset, empty until chosen.
    pub asset_id: String,
    /// ISO date, empty until entered.
    pub date: String,
    /// Quantity, as decimal text; `0` until entered.
    pub quantity: String,
    /// Total cost in account currency, in micros; `None` until entered.
    pub total_cost: Option<i64>,
    /// Exchange rate from the asset's currency to the account's, in micros; `None` until
    /// entered between two currencies, and in the account's currency.
    pub exchange_rate: Option<i64>,
}

/// Checks a transaction draft without writing anything (TRX-062): the unit price and total
/// recording it would store, or the first problem as a code the form displays.
#[tauri::command]
#[specta::specta]
pub async fn validate_transaction_draft(
    uc: State<'_, TradeUseCase>,
    draft: TransactionDraftDTO,
) -> Result<TransactionPreview, TransactionDraftError> {
    uc.validate_draft(draft.into_draft()?).await
}

/// Checks an opening balance draft without writing anything (TRX-066): whether its total
/// cost of 0 calls for a warning (TRX-065), or the first problem as a code.
#[tauri::command]
#[specta::specta]
pub async fn validate_opening_balance_draft(
    uc: State<'_, TradeUseCase>,
    draft: OpeningBalanceDraftDTO,
) -> Result<OpeningBalancePreview, TransactionDraftError> {
    let quantity = read_quantity(&draft.asset_id, &draft.quantity)?;
    uc.validate_opening_balance_draft(&OpeningBalanceDraft {
        account_id: draft.account_id,
        asset_id: draft.asset_id,
        date: draft.date,
        quantity,
        total_cost: draft.total_cost,
        exchange_rate: draft.exchange_rate,
    })
    .await
}

#[cfg(test)]
#[path = "api_tests.rs"]
mod tests;
