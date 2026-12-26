//! A management fee deducted from a holding, one-off or generated (FEE).

use super::transfer::follow_transfers;
use super::{save_account, AccountService};
use crate::context::account::domain::EntryDate;
use crate::context::account::domain::{Account, ManagementFeeRemoval, Percentage, Transaction};
use crate::context::account::error::{to_holding_tx_error, AccountError};
use crate::core::logger::BACKEND;
use crate::shared::infrastructure::uow::UnitOfWork;
use tracing::info;

/// FEE-040 — the accounts a generated deduction changes, judged and not written yet: the
/// account charged and the accounts of the transfers it re-costs (TRF-025).
pub struct PreparedDeduction {
    accounts: Vec<Account>,
}

impl AccountService {
    /// Records a one-off management fee deduction on a held asset (FEE-012).
    ///
    /// `percent_micros` is the fee in micro-percent (1% = 1_000_000). The number
    /// of shares removed is `floor(holding_qty_as_of(date) × percent_micros /
    /// 100_000_000)`. Cost basis is unchanged (VWAP concentrates — FEE-023).
    /// No cash leg. Raises `CascadingOversell` if a chronological replay of
    /// subsequent transactions would drive the holding negative (FEE-027).
    pub async fn record_management_fee(
        &self,
        account_id: &str,
        asset_id: String,
        date: EntryDate,
        percent_micros: i64,
        note: Option<String>,
    ) -> Result<Transaction, AccountError> {
        info!(target: BACKEND, account_id = %account_id, asset_id = %asset_id, percent_micros = percent_micros, "record_management_fee");
        let (mut account, removed) = self
            .loaded_with_share_removed(account_id, &asset_id, date, percent_micros, 1)
            .await?;
        let tx = Transaction::management_fee(account.id.clone(), asset_id, date, removed, note)?;
        let tx = account
            .apply_management_fee(tx)
            .map_err(to_holding_tx_error)?;
        save_account(&*self.account_repo, &mut account).await?;
        self.emit_transaction_updated();
        Ok(tx)
    }

    /// Records a one-off management fee entered either as a percentage of the holding or
    /// as the quantity the holding should hold after it — exactly one of the two (FEE-021).
    pub async fn record_management_fee_entry(
        &self,
        account_id: &str,
        asset_id: String,
        date: EntryDate,
        percent_micros: Option<i64>,
        resulting_quantity: Option<i64>,
        note: Option<String>,
    ) -> Result<Transaction, AccountError> {
        match (percent_micros, resulting_quantity) {
            (Some(percent_micros), None) => {
                self.record_management_fee(account_id, asset_id, date, percent_micros, note)
                    .await
            }
            (None, Some(resulting_quantity)) => {
                self.record_management_fee_by_resulting_quantity(
                    account_id,
                    asset_id,
                    date,
                    resulting_quantity,
                    note,
                )
                .await
            }
            _ => Err(AccountError::ManagementFeeAmountInvalid),
        }
    }

    /// Records a one-off management fee entered as the quantity the holding should hold
    /// after it (FEE-028): the removal is the held quantity as of `date` minus
    /// `resulting_quantity`, exactly. Otherwise identical to `record_management_fee`.
    pub async fn record_management_fee_by_resulting_quantity(
        &self,
        account_id: &str,
        asset_id: String,
        date: EntryDate,
        resulting_quantity: i64,
        note: Option<String>,
    ) -> Result<Transaction, AccountError> {
        info!(target: BACKEND, account_id = %account_id, asset_id = %asset_id, resulting_quantity = resulting_quantity, "record_management_fee_by_resulting_quantity");
        let mut account = self.loaded_to_write(account_id).await?;
        // FEE-077 — the % fee mechanism must be enabled on the account.
        account.ensure_management_fees_enabled()?;
        let removal = account.management_fee_removal(&asset_id, date, resulting_quantity)?;
        let tx = Transaction::management_fee(
            account.id.clone(),
            asset_id,
            date,
            removal.removed_quantity,
            note,
        )?;
        let tx = account
            .apply_management_fee(tx)
            .map_err(to_holding_tx_error)?;
        save_account(&*self.account_repo, &mut account).await?;
        self.emit_transaction_updated();
        Ok(tx)
    }

    /// What `record_management_fee_by_resulting_quantity` would remove (FEE-029); writes
    /// nothing.
    pub async fn preview_management_fee(
        &self,
        account_id: &str,
        asset_id: &str,
        date: EntryDate,
        resulting_quantity: i64,
    ) -> Result<ManagementFeeRemoval, AccountError> {
        let account = self.loaded(account_id).await?;
        account.ensure_management_fees_enabled()?;
        account.management_fee_removal(asset_id, date, resulting_quantity)
    }

    /// A generated management fee deduction (FEE-040) judged under the deterministic identity
    /// FEE-048 gives it (`deduction_id`), nothing written: `record_deduction_in` writes it. It
    /// removes one period's share of the annual rate, `floor(held × annual_rate ÷
    /// periods_per_year)`, floored once (FEE-041); otherwise identical to a one-off deduction
    /// without a note.
    pub async fn prepare_generated_management_fee(
        &self,
        account_id: &str,
        asset_id: String,
        date: EntryDate,
        annual_rate_percent_micros: i64,
        periods_per_year: i64,
        deduction_id: String,
    ) -> Result<PreparedDeduction, AccountError> {
        info!(target: BACKEND, account_id = %account_id, asset_id = %asset_id, annual_rate_percent_micros = annual_rate_percent_micros, periods_per_year = periods_per_year, deduction_id = %deduction_id, "prepare_generated_management_fee");
        let (mut account, removed) = self
            .loaded_with_share_removed(
                account_id,
                &asset_id,
                date,
                annual_rate_percent_micros,
                periods_per_year,
            )
            .await?;
        let tx = Transaction::generated_management_fee(
            deduction_id,
            account.id.clone(),
            asset_id,
            date,
            removed,
        )?;
        account
            .apply_generated_management_fee(tx)
            .map_err(to_holding_tx_error)?;
        let followers = follow_transfers(&*self.account_repo, &mut [&mut account]).await?;
        Ok(PreparedDeduction {
            accounts: std::iter::once(account).chain(followers).collect(),
        })
    }

    /// FEE-043 — writes `prepared` inside `unit`, committed with the cursor that passes its
    /// period. Nothing is published — the caller commits, then calls
    /// `notify_transaction_updated`.
    pub async fn record_deduction_in(
        &self,
        unit: &mut UnitOfWork,
        prepared: &mut PreparedDeduction,
    ) -> Result<(), AccountError> {
        self.write_in(unit, &mut prepared.accounts, "record_deduction_in")
            .await
    }

    /// The account loaded to write in it, and the units a fee of `percent_micros` over
    /// `periods` removes from its holding on `date` (FEE-021, FEE-022, FEE-041, FEE-077).
    async fn loaded_with_share_removed(
        &self,
        account_id: &str,
        asset_id: &str,
        date: EntryDate,
        percent_micros: i64,
        periods: i64,
    ) -> Result<(Account, i64), AccountError> {
        let percentage = Percentage::new(percent_micros)?;
        let account = self.loaded_to_write(account_id).await?;
        // FEE-077 — the % fee mechanism must be enabled on the account.
        account.ensure_management_fees_enabled()?;
        let removed = account.management_fee_share(asset_id, date.date(), percentage, periods);
        Ok((account, removed))
    }
}

#[cfg(test)]
#[path = "management_fee_tests.rs"]
mod tests;
