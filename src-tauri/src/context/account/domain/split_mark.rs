//! MKT-235 to MKT-238 — a split mark: the owner's mark on a reported split, saying it is
//! handled in one account. It records no split.

use anyhow::Result;
use async_trait::async_trait;
use jiff::civil::Date;

use crate::shared::infrastructure::uow::UnitOfWork;

/// MKT-235 / MKT-238 — the mark of a reported split handled in one account: the account, the
/// asset and the split's date, whatever factor a reading reports for that date.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SplitMark {
    account_id: String,
    asset_id: String,
    date: Date,
}

impl SplitMark {
    /// The mark of the reported split of `asset_id` on `date`, in `account_id`.
    pub fn new(account_id: impl Into<String>, asset_id: impl Into<String>, date: Date) -> Self {
        Self {
            account_id: account_id.into(),
            asset_id: asset_id.into(),
            date,
        }
    }

    /// The account the mark applies in; the other accounts holding the asset keep theirs.
    pub fn account_id(&self) -> &str {
        &self.account_id
    }

    /// The asset whose reported split it marks.
    pub fn asset_id(&self) -> &str {
        &self.asset_id
    }

    /// The reported split's date.
    pub fn date(&self) -> Date {
        self.date
    }
}

/// Interface for the split marks' persistence.
#[cfg_attr(test, mockall::automock)]
#[async_trait]
pub trait SplitMarkRepository: Send + Sync {
    /// The account's split marks (MKT-235).
    async fn get_for_account(&self, account_id: &str) -> Result<Vec<SplitMark>>;
    /// Keeps the mark; one already kept stays as it is (MKT-235).
    async fn keep(&self, mark: &SplitMark) -> Result<()>;
    /// Removes the mark; whether one was kept (MKT-236).
    async fn remove(&self, mark: &SplitMark) -> Result<bool>;
    /// Deletes every one of the account's split marks inside `unit` (ACC-006A, ADR-006).
    async fn delete_all_of_account_in(&self, unit: &mut UnitOfWork, account_id: &str)
        -> Result<()>;
}
