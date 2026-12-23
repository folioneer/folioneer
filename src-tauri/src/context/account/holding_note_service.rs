//! HNO — the holding notes: one text, and an alarm if any, on an asset an account holds,
//! written, read and removed. What it reads of the account is the account service's.

use std::sync::Arc;

use super::domain::{HoldingNote, HoldingNoteRepository, ThresholdDirection};
use super::error::AccountError;
use super::service::AccountService;
use crate::core::{logger::BACKEND, Event, SideEffectEventBus};
use crate::shared::infrastructure::uow::UnitOfWork;

/// The holding notes of the portfolio's accounts (HNO-010).
pub struct HoldingNoteService {
    notes: Box<dyn HoldingNoteRepository>,
    accounts: Arc<AccountService>,
    event_bus: Option<Arc<SideEffectEventBus>>,
}

fn database(what: &str, account_id: &str, e: anyhow::Error) -> AccountError {
    tracing::error!(target: BACKEND, operation = what, account_id = %account_id, err = ?e, "holding notes: repository failure");
    AccountError::DatabaseError
}

impl HoldingNoteService {
    /// The service over the notes' storage and the accounts they are on.
    pub fn new(notes: Box<dyn HoldingNoteRepository>, accounts: Arc<AccountService>) -> Self {
        Self {
            notes,
            accounts,
            event_bus: None,
        }
    }

    /// Attaches an event bus for side-effect notifications.
    pub fn with_event_bus(mut self, bus: Arc<SideEffectEventBus>) -> Self {
        self.event_bus = Some(bus);
        self
    }

    /// Creates or fully replaces the note for the (account, asset) pair (HNO-020).
    ///
    /// HNO-011 — the account must exist (`AccountNotFound`), the asset must not
    /// be the cash line (`NoteOnCashAsset`), and the pair must have at least one
    /// transaction entry (`NoteOnUnheldAsset`); `HoldingNote::new` validates the
    /// text and alarm fields.
    pub async fn upsert_holding_note(
        &self,
        account_id: &str,
        asset_id: String,
        text: String,
        threshold_price: Option<i64>,
        threshold_direction: Option<ThresholdDirection>,
    ) -> Result<HoldingNote, AccountError> {
        tracing::info!(target: BACKEND, account_id = %account_id, asset_id = %asset_id, "upsert_holding_note");
        let account = self.accounts.get_by_id(account_id).await?.ok_or_else(|| {
            AccountError::AccountNotFound {
                account_id: account_id.to_string(),
            }
        })?;
        account.ensure_not_archived()?;
        if crate::core::cash::is_cash_asset(&asset_id) {
            return Err(AccountError::NoteOnCashAsset);
        }
        let transactions = self
            .accounts
            .get_transactions(account_id, &asset_id)
            .await?;
        if transactions.is_empty() {
            return Err(AccountError::NoteOnUnheldAsset);
        }
        let note = HoldingNote::new(
            account_id.to_string(),
            asset_id,
            text,
            threshold_price,
            threshold_direction,
        )?;
        self.notes
            .upsert(&note)
            .await
            .map_err(|e| database("upsert_holding_note", account_id, e))?;
        self.announce();
        Ok(note)
    }

    /// Deletes the note for the (account, asset) pair (HNO-021).
    ///
    /// Silent no-op if no note exists.
    pub async fn delete_holding_note(
        &self,
        account_id: &str,
        asset_id: &str,
    ) -> Result<(), AccountError> {
        let Some(account) = self.accounts.get_by_id(account_id).await? else {
            return Ok(());
        };
        tracing::info!(target: BACKEND, account_id = %account_id, asset_id = %asset_id, "delete_holding_note");
        account.ensure_not_archived()?;
        self.notes
            .delete(account_id, asset_id)
            .await
            .map_err(|e| database("delete_holding_note", account_id, e))?;
        self.announce();
        Ok(())
    }

    /// Returns all holding notes of one account (HNO-040).
    pub async fn get_holding_notes(
        &self,
        account_id: &str,
    ) -> Result<Vec<HoldingNote>, AccountError> {
        if self.accounts.get_by_id(account_id).await?.is_none() {
            return Ok(Vec::new());
        }
        self.notes
            .get_for_account(account_id)
            .await
            .map_err(|e| database("get_holding_notes", account_id, e))
    }

    /// ACC-006A — deletes every note of the account inside `unit`.
    pub async fn delete_all_of_account_in(
        &self,
        unit: &mut UnitOfWork,
        account_id: &str,
    ) -> Result<(), AccountError> {
        self.notes
            .delete_all_of_account_in(unit, account_id)
            .await
            .map_err(|e| database("delete_all_of_account_in", account_id, e))
    }

    fn announce(&self) {
        if let Some(bus) = &self.event_bus {
            bus.publish(Event::HoldingNoteUpdated);
        }
    }
}
