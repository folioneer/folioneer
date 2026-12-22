//! MKT-235 to MKT-238 — a split mark added to a reported split of an account, and removed:
//! the checks the account context cannot make alone, the asset's reported splits being the
//! asset context's.

use std::collections::HashSet;

use jiff::civil::Date;

use super::AccountDetailsUseCase;
use crate::context::account::{AccountError, SplitMark, SplitMarkService};
use crate::core::logger::BACKEND;
use crate::use_cases::portfolio::account_details::unrecorded_split::{
    unrecorded_splits, UnrecordedSplit,
};

/// The split marks of one account, by asset and the split's date (MKT-238).
pub(super) type Marks = HashSet<(String, Date)>;

impl AccountDetailsUseCase {
    /// MKT-235 / MKT-237 — marks the reported split of `asset_id` on `date` as handled in
    /// `account_id`; refused unless it is unrecorded there now (MKT-231), one that carries a
    /// split mark already included.
    pub async fn add_split_mark(
        &self,
        account_id: &str,
        asset_id: &str,
        date: Date,
    ) -> Result<(), AccountError> {
        let mark = self.split_mark(account_id, asset_id, date).await?;
        let marks = self.marks_of(account_id).await?;
        let raw = self.reported_unrecorded(account_id, asset_id).await?;
        let (unrecorded, _) = sort_by_marks(asset_id, raw, &marks);
        let is_unrecorded = unrecorded
            .iter()
            .any(|split| split.date.parse::<Date>().ok() == Some(mark.date()));
        if !is_unrecorded {
            return Err(AccountError::SplitNotUnrecorded);
        }
        self.split_marks()?.keep(&mark).await
    }

    /// MKT-236 / MKT-237 — removes the split mark of the reported split of `asset_id` on
    /// `date` in `account_id`; refused when it carries none.
    pub async fn remove_split_mark(
        &self,
        account_id: &str,
        asset_id: &str,
        date: Date,
    ) -> Result<(), AccountError> {
        let mark = self.split_mark(account_id, asset_id, date).await?;
        if self.split_marks()?.remove(&mark).await? {
            Ok(())
        } else {
            Err(AccountError::SplitNotMarked)
        }
    }

    /// The account's split marks (MKT-238); none for a use case built without them.
    pub(super) async fn marks_of(&self, account_id: &str) -> Result<Marks, AccountError> {
        let Some(split_marks) = self.split_marks.as_deref() else {
            return Ok(Marks::new());
        };
        Ok(split_marks
            .of_account(account_id)
            .await?
            .into_iter()
            .map(|mark| (mark.asset_id().to_string(), mark.date()))
            .collect())
    }

    /// The split marks' service; `DatabaseError` when none is attached (a wiring bug).
    fn split_marks(&self) -> Result<&SplitMarkService, AccountError> {
        self.split_marks.as_deref().ok_or_else(|| {
            tracing::error!(target: BACKEND, "split marks not wired on AccountDetailsUseCase");
            AccountError::DatabaseError
        })
    }

    /// The split mark `account_id`, `asset_id` and `date` name, the account known
    /// and not archived (ACC-061).
    async fn split_mark(
        &self,
        account_id: &str,
        asset_id: &str,
        date: Date,
    ) -> Result<SplitMark, AccountError> {
        self.account_service
            .get_by_id(account_id)
            .await?
            .ok_or_else(|| AccountError::AccountNotFound {
                account_id: account_id.to_string(),
            })?
            .ensure_not_archived()?;
        Ok(SplitMark::new(account_id, asset_id, date))
    }

    /// MKT-231 — the reported splits of `asset_id` the account holds through without
    /// recording them, split marks aside.
    async fn reported_unrecorded(
        &self,
        account_id: &str,
        asset_id: &str,
    ) -> Result<Vec<UnrecordedSplit>, AccountError> {
        let transactions = self
            .account_service
            .get_all_transactions_for_account(account_id)
            .await?;
        let reported = self
            .asset_service
            .reported_splits(asset_id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, asset_id = %asset_id, err = ?e, "split marks: reported_splits failed");
                AccountError::DatabaseError
            })?;
        Ok(unrecorded_splits(
            &transactions,
            asset_id,
            &reported,
            crate::core::today(),
        ))
    }
}

/// MKT-235 — the splits `raw` would leave unrecorded in the account, sorted by the split marks
/// of `asset_id`: those still unrecorded, and those that carry one, each oldest first.
pub(super) fn sort_by_marks(
    asset_id: &str,
    raw: Vec<UnrecordedSplit>,
    marks: &Marks,
) -> (Vec<UnrecordedSplit>, Vec<UnrecordedSplit>) {
    raw.into_iter().partition(|split| {
        !split
            .date
            .parse::<Date>()
            .is_ok_and(|date| marks.contains(&(asset_id.to_string(), date)))
    })
}

#[cfg(test)]
#[path = "split_mark_tests.rs"]
mod tests;
