// Allow unreachable lint as tauri::command and specta::specta macros generate false positives
#![allow(clippy::unreachable)]

use super::error::{DividendError, InterestError};
use super::orchestrator::IncomeUseCase;
use crate::context::account::{AccountError, AmountPaid, TransactionView};
use crate::shared::domain::quantity::stored_quantity;
use crate::use_cases::shared::entered_today::entered_today;
use tauri::State;

/// Parameters for recording a cash dividend attributed to a held asset (DIV-011, DIV-023).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, specta::Type)]
pub struct DividendDTO {
    /// Account receiving the dividend.
    pub account_id: String,
    /// The paying asset — held on the dividend's date (quantity > 0) and not a Cash Asset (DIV-011).
    pub asset_id: String,
    /// Business date the dividend was received (YYYY-MM-DD, DIV-021).
    pub date: String,
    /// Net dividend (micro-units, strictly positive, DIV-021).
    pub amount_micros: i64,
    /// The currency it is in, the asset's or the account's; said when they differ (DIV-029).
    pub currency: Option<String>,
    /// Asset→account conversion rate (micro-units, strictly positive), for an amount in the
    /// asset's currency when it is not the account's (DIV-029); none in the account's.
    pub exchange_rate: Option<i64>,
    /// Optional user note.
    pub note: Option<String>,
}

/// Records a cash dividend attributed to a held asset (DIV-023).
#[tauri::command]
#[specta::specta]
pub async fn record_dividend(
    uc: State<'_, IncomeUseCase>,
    dto: DividendDTO,
) -> Result<TransactionView, DividendError> {
    uc.record_dividend(
        &dto.account_id,
        dto.asset_id,
        entered_today(&dto.date)?,
        AmountPaid::new(dto.amount_micros, dto.currency, dto.exchange_rate),
        dto.note,
    )
    .await
    .map(|transaction| TransactionView::from(&transaction))
}

/// Parameters for recording an interest credit on a held asset or the account's
/// cash line (INT-020). The amount is either a rate or a direct quantity —
/// exactly one of the two must be provided (INT-021). No money changes hands.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, specta::Type)]
pub struct RecordInterestDTO {
    /// Account whose holding (or cash line) receives the interest.
    pub account_id: String,
    /// The credited asset — a currently held non-cash asset or the account's Cash Asset (INT-011/023).
    pub asset_id: String,
    /// Business date the interest was credited (YYYY-MM-DD, INT-021).
    pub date: String,
    /// Interest rate in micro-percent (1% = 1_000_000), strictly positive and at
    /// most 100_000_000; mutually exclusive with `quantity` (INT-021/022).
    pub percent_micros: Option<i64>,
    /// Credited quantity (decimal text, strictly positive); mutually exclusive
    /// with `percent_micros` (INT-021).
    pub quantity: Option<String>,
    /// Optional user note.
    pub note: Option<String>,
}

/// Records a zero-cost interest credit on a held asset or the cash line (INT-023/024).
#[tauri::command]
#[specta::specta]
pub async fn record_interest(
    uc: State<'_, IncomeUseCase>,
    dto: RecordInterestDTO,
) -> Result<TransactionView, InterestError> {
    // INT-023 — on the account's cash line the credit is money, on its own scale.
    let credited = dto
        .quantity
        .as_deref()
        .map(|text| stored_quantity(&dto.asset_id, text))
        .transpose()
        .map_err(AccountError::from)?;
    uc.record_interest(
        &dto.account_id,
        dto.asset_id,
        entered_today(&dto.date)?,
        dto.percent_micros,
        credited,
        dto.note,
    )
    .await
    .map(|transaction| TransactionView::from(&transaction))
}
