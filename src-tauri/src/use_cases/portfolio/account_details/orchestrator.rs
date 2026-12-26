use super::unrecorded_split::UnrecordedSplit;
use crate::context::account::{
    AccountError, AccountService, AgentRecording, HoldingNoteService, SplitMarkService,
    Transaction, TransactionType, WriteOffReason,
};
use crate::context::asset::AssetServiceContract;
use crate::context::currency::CurrencyService;
use crate::context::fee_schedule::FeeScheduleService;
use crate::use_cases::shared::usable_rate::UsableRates;
use jiff::civil::Date;
use std::result::Result as StdResult;
use std::sync::Arc;

/// The account as it stood on a past date.
mod as_of;
/// FEE-074 — the annual rate of each holding's active fee schedule.
mod fee_rate;
/// HNO-040 — the holdings' notes.
mod holding_note;
/// The account as it stands today.
mod live;
/// FEE-051 to FEE-054 — what the management fees took from each holding.
mod management_fees;
/// ACD-054 to ACD-057 — the returns of a holding over the standard windows.
mod period_performance;
/// What the read answers.
mod response;
/// MKT-235 to MKT-238 — the split marks of an account's reported splits.
mod split_mark;

pub use period_performance::HoldingPeriodPerformance;
pub use response::{AccountDetailsResponse, ClosedHoldingDetail, HoldingDetail};

/// Orchestrates a cross-context read of account + asset data (B18, B24).
pub struct AccountDetailsUseCase {
    account_service: Arc<AccountService>,
    asset_service: Arc<dyn AssetServiceContract>,
    currency_service: Arc<CurrencyService>,
    /// The accounts' split marks (MKT-235). Optional as the account service's own children
    /// are: a use case built without them (the demo, a test of another rule) reads no split
    /// as marked and refuses to mark one.
    split_marks: Option<Arc<SplitMarkService>>,
    /// The holding notes (HNO-040); without them, no holding shows one.
    holding_notes: Option<Arc<HoldingNoteService>>,
    /// The fee schedules (FEE-074); without them, no holding shows a rate.
    fee_schedules: Option<Arc<FeeScheduleService>>,
}

impl AccountDetailsUseCase {
    /// Creates a new use case instance. The currency service is the valuation
    /// read port for foreign-currency holdings (FXR-030/035).
    pub fn new(
        account_service: Arc<AccountService>,
        asset_service: Arc<dyn AssetServiceContract>,
        currency_service: Arc<CurrencyService>,
    ) -> Self {
        Self {
            account_service,
            asset_service,
            currency_service,
            split_marks: None,
            holding_notes: None,
            fee_schedules: None,
        }
    }

    /// The use case reading and writing the accounts' split marks (MKT-235); without them,
    /// no split carries one.
    pub fn with_split_marks(mut self, split_marks: Arc<SplitMarkService>) -> Self {
        self.split_marks = Some(split_marks);
        self
    }

    fn usable_rates(&self) -> UsableRates<'_> {
        UsableRates::new(
            &self.account_service,
            self.asset_service.as_ref(),
            &self.currency_service,
        )
    }

    /// Builds an AccountDetailsResponse for the given account (ACD-012 to ACD-050).
    ///
    /// `as_of_date` selects the valuation date: `None` is the live view (holdings
    /// as they stand today), a date reconstructs the account as it
    /// stood on a past date (read-only). The as-of date must not be in
    /// the future (`DateInFuture`).
    pub async fn get_account_details(
        &self,
        account_id: &str,
        as_of_date: Option<Date>,
    ) -> StdResult<AccountDetailsResponse, AccountError> {
        match as_of_date {
            None => self.get_account_details_live(account_id).await,
            Some(date) => self.get_account_details_as_of(account_id, date).await,
        }
    }

    /// AGT-069 — the mark of the account, when an agent created it.
    async fn creator_of(
        &self,
        account_id: &str,
    ) -> StdResult<Option<AgentRecording>, AccountError> {
        let mut creations = self.account_service.agent_creations().await?;
        Ok(creations.remove(account_id))
    }
}

/// WOF-022 — the realized P&L of the write-offs of `asset_id` whose reason is Lost, dated on
/// or before `as_of` when given.
fn realized_lost_of(transactions: &[Transaction], asset_id: &str, as_of: Option<Date>) -> i64 {
    transactions
        .iter()
        .filter(|transaction| {
            transaction.asset_id == asset_id
                && as_of.is_none_or(|date| transaction.date <= date)
                && transaction.transaction_type == TransactionType::WriteOff
                && transaction.write_off_reason == Some(WriteOffReason::Lost)
        })
        .filter_map(|transaction| transaction.realized_pnl)
        .sum()
}

#[cfg(test)]
#[path = "orchestrator_tests.rs"]
mod tests;
