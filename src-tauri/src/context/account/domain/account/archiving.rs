//! An emptied account put aside: its history kept, nothing written in it (ACC-060 to ACC-065).

use super::*;

/// ACC-061A — the end of a transfer an archived account is at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
pub enum TransferEnd {
    /// The sending account.
    Sending,
    /// The receiving account.
    Receiving,
}

impl Account {
    /// The account with the mark storage holds (ACC-060).
    pub fn with_archived(mut self, archived: bool) -> Self {
        self.archived = archived;
        self
    }

    /// ACC-060 — only an account holding no asset and no cash is archived.
    pub fn ensure_empty(&self) -> StdResult<(), AccountError> {
        if self.holdings.iter().any(Holding::is_active) {
            return Err(AccountError::AccountNotEmpty);
        }
        Ok(())
    }

    /// FEE-078 / ACC-062 — whether its fee schedules record deductions: never while it is
    /// archived or has its management fees disabled.
    pub fn generates_fees(&self) -> bool {
        self.management_fees_enabled && !self.archived
    }

    /// ACC-061 — nothing is written in an archived account.
    pub fn ensure_not_archived(&self) -> StdResult<(), AccountError> {
        self.refuse_archived(None)
    }

    /// ACC-061A — nor at either end of a transfer: the refusal says which one it is at.
    pub fn ensure_not_archived_at(&self, end: TransferEnd) -> StdResult<(), AccountError> {
        self.refuse_archived(Some(end))
    }

    fn refuse_archived(&self, transfer_end: Option<TransferEnd>) -> StdResult<(), AccountError> {
        if self.archived {
            return Err(AccountError::ArchivedAccount {
                account_id: self.id.clone(),
                account_name: self.name.clone(),
                transfer_end,
            });
        }
        Ok(())
    }

    /// ACC-064 — the refusal of a name this account has, saying when it is archived.
    pub fn name_taken(&self) -> AccountError {
        if self.archived {
            AccountError::NameOfArchivedAccount
        } else {
            AccountError::NameAlreadyExists
        }
    }
}

#[cfg(test)]
#[path = "archiving_tests.rs"]
mod tests;
