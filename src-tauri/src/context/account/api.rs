// Allow unreachable lint as tauri::command and specta::specta macros generate false positives
#![allow(clippy::unreachable)]

use super::domain::date_entered;
use super::domain::{
    all_wrappers, countries_by_code, country_offers, generic_wrapper_ids, Account, CostBasisMethod,
    FeeFrequency, FeeSchedule, HoldingNote, PeriodFeeRate, ThresholdDirection, Wrapper,
};
use super::domain::{Profile, ProfileList};
use super::ProfileService;
use crate::context::account::{
    AccountError, AccountJournal, HoldingLots, HoldingSnapshotView, ImpliedCostBasis,
    JournalFilter, TransactionView,
};
use crate::demo::PortfolioSwitch;
use crate::AppState;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::sync::Arc;
use tauri::{Manager, State};

// --- DTOs ---

/// Parameters for updating an existing account.
#[derive(Debug, Serialize, Deserialize, Type)]
pub struct UpdateAccountDTO {
    /// Target account ID.
    pub id: String,
    /// New display name.
    pub name: String,
    /// Bank brand name (free text, ACC-026); empty string means unset.
    pub bank_name: String,
    /// ISO 4217 currency code.
    pub currency: String,
    /// Whether the % management-fee mechanism is enabled (FEE-075).
    pub management_fees_enabled: bool,
    /// ACC-041 — the account's own country, when it differs from the portfolio's.
    pub country: Option<String>,
    /// ACC-043 — the identifier of its tax wrapper (ACC-040); none when unset.
    pub wrapper: Option<String>,
}

/// ACC-040 — the wrapper lists, with the portfolio's country an account without its own takes.
#[derive(Debug, Serialize, Type)]
pub struct WrapperLists {
    /// The portfolio's country (ISO 3166-1 alpha-2), France until one is set (ACC-041A).
    pub portfolio_country: String,
    /// Every wrapper, the generic list and each country's, in the lists' order (ACC-045).
    pub wrappers: Vec<Wrapper>,
    /// ACC-040 — every country, by its two-letter code (ADR-027); the form orders them (ACC-045).
    pub countries: Vec<String>,
    /// ACC-040 / ACC-045 — for each country with a list of its own (and the portfolio's), by
    /// country code, its wrappers in the order the form offers them; any other country takes
    /// `generic`.
    pub offered: Vec<CountryWrappers>,
    /// ACC-045 — what a country with no list of its own is offered: the generic list.
    pub generic: Vec<String>,
}

/// ACC-045 — the wrappers one country is offered, in order.
#[derive(Debug, Serialize, Type)]
pub struct CountryWrappers {
    /// The country (ISO 3166-1 alpha-2).
    pub country: String,
    /// Its wrappers' identifiers: its own list, then the generic one.
    pub wrapper_ids: Vec<String>,
}

// --- Commands ---

/// PFL-051 — the accounts of the profile in use.
#[tauri::command]
#[specta::specta]
pub async fn get_accounts(
    state: State<'_, AppState>,
    switch: State<'_, Arc<PortfolioSwitch>>,
) -> Result<Vec<Account>, AccountError> {
    crate::in_portfolio!(switch, state, app_state, |state| {
        state.account_service.accounts_in_use().await
    })
}

/// Updates an existing account.
#[tauri::command]
#[specta::specta]
pub async fn update_account(
    state: State<'_, AppState>,
    dto: UpdateAccountDTO,
) -> Result<Account, AccountError> {
    state
        .account_service
        .update_classified(
            dto.id,
            dto.name,
            dto.bank_name,
            dto.currency,
            dto.management_fees_enabled,
            dto.country,
            dto.wrapper,
        )
        .await
}

/// ACC-040 / ACC-041E — the wrapper lists, and every country an account or the portfolio may
/// take, by code.
#[tauri::command]
#[specta::specta]
pub async fn get_wrapper_lists(
    state: State<'_, AppState>,
    switch: State<'_, Arc<PortfolioSwitch>>,
) -> Result<WrapperLists, AccountError> {
    let portfolio_country = crate::in_portfolio!(switch, state, app_state, |state| {
        state.account_service.portfolio_country().await
    })?;
    let owned = |ids: Vec<&str>| ids.into_iter().map(str::to_string).collect::<Vec<_>>();
    Ok(WrapperLists {
        wrappers: all_wrappers().to_vec(),
        countries: owned(countries_by_code(&portfolio_country)),
        offered: country_offers(&portfolio_country)
            .into_iter()
            .map(|(country, wrapper_ids)| CountryWrappers {
                country: country.to_string(),
                wrapper_ids: owned(wrapper_ids),
            })
            .collect(),
        generic: owned(generic_wrapper_ids()),
        portfolio_country,
    })
}

/// CBM-014 — the cost basis method an account of `country` in `wrapper` would start with,
/// and the country it comes from.
#[tauri::command]
#[specta::specta]
pub async fn get_implied_cost_basis(
    app: tauri::AppHandle,
    country: Option<String>,
    wrapper: Option<String>,
) -> ImpliedCostBasis {
    // Taken from the handle, so the read can await and stay infallible (CBM-014).
    let state = app.state::<AppState>();
    let switch = app.state::<Arc<PortfolioSwitch>>();
    crate::in_portfolio!(switch, state, app_state, |state| {
        state
            .account_service
            .implied_cost_basis(country.as_deref(), wrapper.as_deref())
            .await
    })
}

/// CBM-034 — a holding's lots, every one, oldest first.
#[tauri::command]
#[specta::specta]
pub async fn get_holding_lots(
    state: State<'_, AppState>,
    switch: State<'_, Arc<PortfolioSwitch>>,
    account_id: String,
    asset_id: String,
) -> Result<HoldingLots, AccountError> {
    crate::in_portfolio!(switch, state, app_state, |state| {
        state
            .account_service
            .holding_lots(&account_id, &asset_id)
            .await
    })
}

/// CBM-030 — puts an account on a cost basis method, its history recomputed.
#[tauri::command]
#[specta::specta]
pub async fn set_account_cost_basis_method(
    state: State<'_, AppState>,
    account_id: String,
    method: CostBasisMethod,
) -> Result<Account, AccountError> {
    state
        .account_service
        .change_cost_basis_method(&account_id, method)
        .await
}

/// Returns the distinct asset IDs that have transactions for the given account (TXL-013).
#[tauri::command]
#[specta::specta]
pub async fn get_asset_ids_for_account(
    state: State<'_, AppState>,
    switch: State<'_, Arc<PortfolioSwitch>>,
    account_id: String,
) -> Result<Vec<String>, AccountError> {
    crate::in_portfolio!(switch, state, app_state, |state| {
        state
            .account_service
            .get_asset_ids_for_account(&account_id)
            .await
    })
}

/// Retrieves all transactions for an account/asset pair (TRX-036).
#[tauri::command]
#[specta::specta]
pub async fn get_transactions(
    state: State<'_, AppState>,
    switch: State<'_, Arc<PortfolioSwitch>>,
    account_id: String,
    asset_id: String,
) -> Result<Vec<TransactionView>, AccountError> {
    crate::in_portfolio!(switch, state, app_state, |state| {
        state
            .account_service
            .get_transactions(&account_id, &asset_id)
            .await
            .map(|transactions| transactions.iter().map(TransactionView::from).collect())
    })
}

/// TDI-010 — Returns the (account, asset) holding's quantity and VWAP average
/// cost as of `date`, for the trade-dialog insights.
#[tauri::command]
#[specta::specta]
pub async fn get_holding_snapshot_as_of(
    state: State<'_, AppState>,
    switch: State<'_, Arc<PortfolioSwitch>>,
    account_id: String,
    asset_id: String,
    date: String,
) -> Result<HoldingSnapshotView, AccountError> {
    crate::in_portfolio!(switch, state, app_state, |state| {
        state
            .account_service
            .holding_snapshot_as_of(&account_id, &asset_id, date_entered(&date)?)
            .await
            .map(|snapshot| snapshot.as_view(&asset_id))
    })
}

/// The account journal of an account: its transactions in date order, each with the cash
/// it moved and the cash balance after it, the rows `filter` keeps (TXL-060).
#[tauri::command]
#[specta::specta]
pub async fn get_account_journal(
    state: State<'_, AppState>,
    switch: State<'_, Arc<PortfolioSwitch>>,
    account_id: String,
    filter: JournalFilter,
) -> Result<AccountJournal, AccountError> {
    crate::in_portfolio!(switch, state, app_state, |state| {
        state
            .account_service
            .get_account_journal(&account_id, &filter)
            .await
    })
}

// =============================================================================
// Management Fee Schedule — DTOs + commands (FEE-030/060/062)
// =============================================================================

/// Parameters for creating a recurring fee schedule (FEE-030).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, specta::Type)]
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
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, specta::Type)]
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
    state: State<'_, AppState>,
    dto: CreateFeeScheduleDTO,
) -> Result<FeeSchedule, AccountError> {
    state
        .account_service
        .create_fee_schedule(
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
    state: State<'_, AppState>,
    dto: UpdateFeeScheduleDTO,
) -> Result<FeeSchedule, AccountError> {
    state
        .account_service
        .update_fee_schedule(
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
    state: State<'_, AppState>,
    account_id: String,
    asset_id: String,
) -> Result<(), AccountError> {
    state
        .account_service
        .delete_fee_schedule(&account_id, &asset_id)
        .await
}

/// Returns the fee schedule for an (account, asset) pair, or `None` (FEE-030).
#[tauri::command]
#[specta::specta]
pub async fn get_fee_schedule(
    state: State<'_, AppState>,
    switch: State<'_, Arc<PortfolioSwitch>>,
    account_id: String,
    asset_id: String,
) -> Result<Option<FeeSchedule>, AccountError> {
    crate::in_portfolio!(switch, state, app_state, |state| {
        state
            .account_service
            .get_fee_schedule(&account_id, &asset_id)
            .await
    })
}

/// Reads what an annual rate takes each period at a frequency, and whether it is unusually
/// low for an annual rate (FEE-035, FEE-036). Writes nothing and reads no portfolio.
#[tauri::command]
#[specta::specta]
pub fn get_period_fee_rate(
    annual_rate_percent_micros: i64,
    frequency: FeeFrequency,
) -> Result<PeriodFeeRate, AccountError> {
    PeriodFeeRate::of(annual_rate_percent_micros, frequency)
}

// =============================================================================
// Holding Note — DTOs + commands (HNO-020/021)
// =============================================================================

/// Parameters for creating or replacing a holding note (HNO-020).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, specta::Type)]
pub struct UpsertHoldingNoteDTO {
    /// Account the note belongs to.
    pub account_id: String,
    /// The noted asset (identifies the note together with `account_id`).
    pub asset_id: String,
    /// Note text, 1-500 chars after trimming (HNO-011).
    pub text: String,
    /// Optional alarm threshold as a nominal asset-currency share price in micros (HNO-031).
    pub threshold_price: Option<i64>,
    /// Optional alarm direction; both alarm fields or neither (HNO-011).
    pub threshold_direction: Option<ThresholdDirection>,
}

/// Parameters for deleting a holding note (HNO-021).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, specta::Type)]
pub struct DeleteHoldingNoteDTO {
    /// Account the note belongs to.
    pub account_id: String,
    /// The noted asset (identifies the note together with `account_id`).
    pub asset_id: String,
}

/// Creates or fully replaces the note for an (account, asset) pair (HNO-020).
#[tauri::command]
#[specta::specta]
pub async fn upsert_holding_note(
    state: State<'_, AppState>,
    dto: UpsertHoldingNoteDTO,
) -> Result<HoldingNote, AccountError> {
    state
        .account_service
        .upsert_holding_note(
            &dto.account_id,
            dto.asset_id,
            dto.text,
            dto.threshold_price,
            dto.threshold_direction,
        )
        .await
}

/// Deletes the note for an (account, asset) pair (HNO-021, silent if absent).
#[tauri::command]
#[specta::specta]
pub async fn delete_holding_note(
    state: State<'_, AppState>,
    dto: DeleteHoldingNoteDTO,
) -> Result<(), AccountError> {
    state
        .account_service
        .delete_holding_note(&dto.account_id, &dto.asset_id)
        .await
}

/// PFL-023 — every profile with its account count, the default one first, and the profile
/// in use (PFL-012).
#[tauri::command]
#[specta::specta]
pub async fn list_profiles(
    profiles: State<'_, Arc<ProfileService>>,
    switch: State<'_, Arc<PortfolioSwitch>>,
) -> Result<ProfileList, AccountError> {
    crate::in_portfolio!(switch, profiles, profiles, |profiles| {
        profiles.list().await
    })
}

/// PFL-032 — makes an existing profile the profile in use.
#[tauri::command]
#[specta::specta]
pub async fn set_profile_in_use(
    profiles: State<'_, Arc<ProfileService>>,
    profile_id: String,
) -> Result<(), AccountError> {
    profiles.choose(&profile_id).await
}

/// PFL-020 — creates a profile.
#[tauri::command]
#[specta::specta]
pub async fn create_profile(
    profiles: State<'_, Arc<ProfileService>>,
    name: String,
) -> Result<Profile, AccountError> {
    profiles.create(&name).await
}

/// PFL-030 — renames a profile, the default one included.
#[tauri::command]
#[specta::specta]
pub async fn rename_profile(
    profiles: State<'_, Arc<ProfileService>>,
    profile_id: String,
    name: String,
) -> Result<Profile, AccountError> {
    profiles.rename(&profile_id, &name).await
}

/// PFL-040 — removes a profile holding no account.
#[tauri::command]
#[specta::specta]
pub async fn remove_profile(
    profiles: State<'_, Arc<ProfileService>>,
    profile_id: String,
) -> Result<(), AccountError> {
    profiles.remove(&profile_id).await
}

/// ACC-050 — puts an account in a holder's name; none, or an empty one, clears it.
#[tauri::command]
#[specta::specta]
pub async fn set_account_holder(
    state: State<'_, AppState>,
    account_id: String,
    holder: Option<String>,
) -> Result<Account, AccountError> {
    state.account_service.set_holder(&account_id, holder).await
}

/// ACC-060 — archives an account holding no asset and no cash.
#[tauri::command]
#[specta::specta]
pub async fn archive_account(
    state: State<'_, AppState>,
    account_id: String,
) -> Result<Account, AccountError> {
    state.account_service.archive(&account_id).await
}

/// ACC-063 — unarchives an account.
#[tauri::command]
#[specta::specta]
pub async fn unarchive_account(
    state: State<'_, AppState>,
    account_id: String,
) -> Result<Account, AccountError> {
    state.account_service.unarchive(&account_id).await
}
