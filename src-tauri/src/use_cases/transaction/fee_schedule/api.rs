// Allow unreachable lint as tauri::command and specta::specta macros generate false positives
#![allow(clippy::unreachable)]

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::State;

use super::error::FeeScheduleCommandError;
use super::orchestrator::FeeScheduleUseCase;
use crate::context::account::date_entered;
use crate::context::fee_schedule::{FeeFrequency, FeeSchedule};
use crate::demo::PortfolioSwitch;

/// Parameters for creating a recurring fee schedule (FEE-030).
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct CreateFeeScheduleDTO {
    /// Account the schedule applies to.
    pub account_id: String,
    /// The charged asset.
    pub asset_id: String,
    /// Annual fee rate in micro-percent (1% = 1_000_000), strictly positive and < 100% (FEE-032).
    pub annual_rate_percent_micros: i64,
    /// Deduction cadence (FEE-034).
    pub frequency: FeeFrequency,
    /// First business date deductions are generated from (YYYY-MM-DD, FEE-032).
    pub start_date: String,
    /// Optional date after which no further deductions are generated (FEE-045).
    pub end_date: Option<String>,
}

/// Parameters for editing a fee schedule (FEE-060/061). `frequency` and
/// `start_date` are intentionally absent — they are immutable after creation.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct UpdateFeeScheduleDTO {
    /// Account the schedule applies to.
    pub account_id: String,
    /// The charged asset (identifies the schedule together with `account_id`).
    pub asset_id: String,
    /// New annual fee rate in micro-percent (FEE-032).
    pub annual_rate_percent_micros: i64,
    /// New optional end date (FEE-045).
    pub end_date: Option<String>,
    /// Whether the schedule is active; `false` pauses generation (FEE-061).
    pub active: bool,
}

/// Creates a recurring management fee schedule for an (account, asset) pair (FEE-030).
#[tauri::command]
#[specta::specta]
pub async fn create_fee_schedule(
    uc: State<'_, FeeScheduleUseCase>,
    dto: CreateFeeScheduleDTO,
) -> Result<FeeSchedule, FeeScheduleCommandError> {
    uc.create_fee_schedule(
        &dto.account_id,
        dto.asset_id,
        dto.annual_rate_percent_micros,
        dto.frequency,
        date_entered(&dto.start_date)?,
        dto.end_date.as_deref().map(date_entered).transpose()?,
    )
    .await
}

/// Edits an existing fee schedule's rate, end date, and active flag (FEE-060/061).
#[tauri::command]
#[specta::specta]
pub async fn update_fee_schedule(
    uc: State<'_, FeeScheduleUseCase>,
    dto: UpdateFeeScheduleDTO,
) -> Result<FeeSchedule, FeeScheduleCommandError> {
    uc.update_fee_schedule(
        &dto.account_id,
        &dto.asset_id,
        dto.annual_rate_percent_micros,
        dto.end_date.as_deref().map(date_entered).transpose()?,
        dto.active,
        crate::shared::domain::iso_date::today(),
    )
    .await
}

/// Deletes the fee schedule for an (account, asset) pair (FEE-062, silent if absent).
#[tauri::command]
#[specta::specta]
pub async fn delete_fee_schedule(
    uc: State<'_, FeeScheduleUseCase>,
    account_id: String,
    asset_id: String,
) -> Result<(), FeeScheduleCommandError> {
    uc.delete_fee_schedule(&account_id, &asset_id).await
}

/// Returns the fee schedule for an (account, asset) pair, or `None` (FEE-030).
#[tauri::command]
#[specta::specta]
pub async fn get_fee_schedule(
    uc: State<'_, FeeScheduleUseCase>,
    switch: State<'_, Arc<PortfolioSwitch>>,
    account_id: String,
    asset_id: String,
) -> Result<Option<FeeSchedule>, FeeScheduleCommandError> {
    crate::in_portfolio!(switch, uc, fee_schedule, |uc| {
        uc.get_fee_schedule(&account_id, &asset_id).await
    })
}
