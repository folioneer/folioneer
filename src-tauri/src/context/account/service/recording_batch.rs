//! One recording previewed, and several recorded at once (AGT-072, IMP-050).

use super::{follow_and_check, AccountService};
use crate::context::account::domain::{
    Account, RecordingJudgment, RecordingOp, RecordingStep, Transaction,
};
use crate::context::account::error::AccountError;
use crate::core::logger::BACKEND;
use crate::shared::infrastructure::uow::UnitOfWork;
use tracing::info;

/// What a recording would make of the account, nothing written (AGT-072).
#[derive(Debug, Clone)]
pub struct RecordingPreview {
    /// The transaction as it would be recorded.
    pub transaction: Transaction,
    /// The account's transactions without it.
    pub before: Vec<Transaction>,
    /// The account's transactions with it.
    pub after: Vec<Transaction>,
}

/// IMP-050 — the accounts a confirmed import changes, judged and not written yet: the
/// account recorded on and the accounts of the transfers it re-costs (TRF-025).
pub struct PreparedRecordings {
    /// Each step's judgment, in the order given.
    pub judgments: Vec<RecordingJudgment>,
    accounts: Vec<Account>,
}

impl AccountService {
    /// AGT-072 — what recording `op` would make of the account: the account's own recording
    /// applied to it in memory, with the refusals of the write, and nothing written.
    pub async fn preview_recording(
        &self,
        account_id: &str,
        op: RecordingOp,
    ) -> Result<RecordingPreview, AccountError> {
        let mut account = self.loaded(account_id).await?;
        let before = account.transactions.clone();
        let transaction = op.apply_to(&mut account)?;
        follow_and_check(&*self.account_repo, &mut [&mut account]).await?;
        Ok(RecordingPreview {
            transaction,
            before,
            after: account.transactions,
        })
    }

    /// TRX-062 — `op` as a draft being typed would be recorded, nothing written: judged on its
    /// own account alone. That one a transfer reaches is archived is told on recording
    /// (ACC-061).
    pub async fn check_draft_recording(
        &self,
        account_id: &str,
        op: RecordingOp,
    ) -> Result<Transaction, AccountError> {
        op.apply_to(&mut self.loaded(account_id).await?)
    }

    /// ACC-061 / PFL-051B — the account, its holdings and its transactions, to record in it; an
    /// archived one is refused.
    pub async fn account_to_record_in(&self, account_id: &str) -> Result<Account, AccountError> {
        self.loaded_to_write(account_id).await
    }

    /// IMP-035 — what recording `steps` in order would make of each: a purchase the cash cannot
    /// fund is ready with the deposit it needs (IMP-038). Nothing written; refused as
    /// `prepare_recordings` refuses.
    pub(crate) async fn preview_recordings(
        &self,
        account: Account,
        steps: &[RecordingStep],
    ) -> Result<Vec<RecordingJudgment>, AccountError> {
        Ok(self
            .prepare_recordings(account, steps, true)
            .await?
            .judgments)
    }

    /// IMP-050 — `steps` judged on `account` in their order, every one taken applied to it,
    /// nothing written: `record_recordings_in` writes them. Without `add_deposits`, a purchase
    /// the cash cannot fund is refused as manual entry refuses it (CSH-041). An archived
    /// account is refused (ACC-061).
    pub async fn prepare_recordings(
        &self,
        mut account: Account,
        steps: &[RecordingStep],
        add_deposits: bool,
    ) -> Result<PreparedRecordings, AccountError> {
        info!(target: BACKEND, account_id = %account.id, to_record = steps.len(), "prepare_recordings");
        account.ensure_not_archived()?;
        let judgments = account.record_in_turn(steps, add_deposits);
        let followers = follow_and_check(&*self.account_repo, &mut [&mut account]).await?;
        Ok(PreparedRecordings {
            judgments,
            accounts: std::iter::once(account).chain(followers).collect(),
        })
    }

    /// IMP-050 — writes `prepared` inside `unit`, committed with it (ADR-006). Nothing is
    /// published — the caller commits, then calls `notify_transaction_updated`.
    pub async fn record_recordings_in(
        &self,
        unit: &mut UnitOfWork,
        prepared: &mut PreparedRecordings,
    ) -> Result<(), AccountError> {
        self.write_in(unit, &mut prepared.accounts, "record_recordings_in")
            .await
    }
}
