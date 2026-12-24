//! The account service: what it is built from, how it saves and what it announces. Each part of
//! what it does has its own file in `service/`.

use super::domain::{
    Account, AccountRepository, AgentRecording, HoldingRepository, PortfolioCountrySource,
    ProfileSource, TransactionRepository,
};
use super::error::AccountError;
use crate::core::{logger::BACKEND, Event, SideEffectEventBus};
use crate::shared::infrastructure::uow::UnitOfWork;
use std::sync::Arc;

pub use cash_transfer::CashTransferFigures;
pub use fraction::FractionOperation;
pub use management_fee::PreparedDeduction;
pub use queries::HoldingLots;
pub use recording_batch::{PreparedRecordings, RecordingPreview};
pub use share_exchange::ShareExchangePreview;
use transfer::follow_transfers;
pub use transfer::TransferPreview;

/// ACC-060 to ACC-065 — an emptied account archived, and refused every write.
mod account_archiving;
/// AFE-010 to AFE-020 — a charge taken from an account's cash.
mod account_fee;
/// ACC, CBM-030, PFL-031 — an account created, changed, moved and deleted.
mod account_life;
/// AGT-045 to AGT-069 — what an AI agent recorded, and its marks.
mod agent_marks;
/// CSH-022, CSH-032 — a deposit and a withdrawal.
mod cash_recording;
/// TRF-070 to TRF-075 — a cash transfer between two accounts.
mod cash_transfer;
/// TRX-031, TRX-034 — a recorded transaction corrected or removed.
mod correction;
/// FRA — a Fraction, alone or with the operation it comes from.
mod fraction;
/// DIV, FSD, INT — a dividend, free shares and an interest.
mod income;
/// FEE — a management fee deducted from a holding.
mod management_fee;
/// PFL — the profile in use, and the one a new account goes into.
mod profile_access;
/// What is read of the accounts, their holdings and their transactions.
mod queries;
/// AGT-072, IMP-050 — one recording previewed, and several recorded at once.
mod recording_batch;
/// SHX — a share exchange, its parts handled as one.
mod share_exchange;
/// SPL — a stock split.
mod split;
/// TRX, SEL — a purchase, a sale and an opening balance.
mod trade;
/// TRF-010 to TRF-062 — a transfer of an asset between two accounts.
mod transfer;
/// AGT-090 to AGT-093 — transactions replaced with the transfer they were.
mod transfer_replacement;
/// WOF — a write-off.
mod write_off;

/// Orchestrates business logic for the Account bounded context.
pub struct AccountService {
    account_repo: Box<dyn AccountRepository>,
    holding_repo: Box<dyn HoldingRepository>,
    transaction_repo: Box<dyn TransactionRepository>,
    event_bus: Option<Arc<SideEffectEventBus>>,
    portfolio_country: Option<Arc<dyn PortfolioCountrySource>>,
    profiles: Option<Arc<dyn ProfileSource>>,
}

/// ACC-041A — the portfolio's country of a service with no source attached (a test's): France,
/// the country of a portfolio that never set one.
const UNSET_PORTFOLIO_COUNTRY: &str = "FR";

impl AccountService {
    /// Creates a new AccountService.
    pub fn new(
        account_repo: Box<dyn AccountRepository>,
        holding_repo: Box<dyn HoldingRepository>,
        transaction_repo: Box<dyn TransactionRepository>,
    ) -> Self {
        Self {
            account_repo,
            holding_repo,
            transaction_repo,
            event_bus: None,
            portfolio_country: None,
            profiles: None,
        }
    }

    /// ACC-041A — attaches where the portfolio's country is read; the application always does.
    pub fn with_portfolio_country(mut self, source: Arc<dyn PortfolioCountrySource>) -> Self {
        self.portfolio_country = Some(source);
        self
    }

    /// ACC-041A — the portfolio's country, which an account without its own takes.
    pub async fn portfolio_country(&self) -> Result<String, AccountError> {
        let Some(source) = &self.portfolio_country else {
            return Ok(UNSET_PORTFOLIO_COUNTRY.to_string());
        };
        source.portfolio_country().await.map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "portfolio_country: the setting could not be read");
            AccountError::DatabaseError
        })
    }

    /// Attaches an event bus for side-effect notifications.
    pub fn with_event_bus(mut self, bus: Arc<SideEffectEventBus>) -> Self {
        self.event_bus = Some(bus);
        self
    }

    /// Writes `accounts` inside `unit`, their figures within the limit.
    async fn write_in(
        &self,
        unit: &mut UnitOfWork,
        accounts: &mut [Account],
        operation: &'static str,
    ) -> Result<(), AccountError> {
        let mut written: Vec<&mut Account> = accounts.iter_mut().collect();
        for account in &written {
            account.written_figures_within_limit()?;
        }
        self.account_repo
            .save_all_in(unit, &mut written)
            .await
            .map_err(|e| save_error(operation, e))
    }

    /// Publishes `TransactionUpdated` for writes a unit of work committed (ADR-006).
    pub fn notify_transaction_updated(&self) {
        self.emit_transaction_updated();
    }

    fn emit_account_updated(&self) {
        if let Some(bus) = &self.event_bus {
            bus.publish(Event::AccountUpdated);
        }
    }

    fn emit_transaction_updated(&self) {
        if let Some(bus) = &self.event_bus {
            bus.publish(Event::TransactionUpdated);
        }
    }
}

/// Loads an Account aggregate (with holdings + transactions) for the
/// holding-transaction family. Translates repository failures into typed
/// `AccountError` — `AccountNotFound` for `Ok(None)`, `DatabaseError` for any
/// anyhow error (logged at the same site).
async fn load_account(
    repo: &dyn AccountRepository,
    account_id: &str,
) -> Result<Account, AccountError> {
    match repo.get_with_holdings_and_transactions(account_id).await {
        Ok(Some(acc)) => Ok(acc),
        Ok(None) => Err(AccountError::AccountNotFound {
            account_id: account_id.to_string(),
        }),
        Err(e) => {
            tracing::error!(target: BACKEND, account_id = %account_id, err = ?e, "load_account: repository failure");
            Err(AccountError::DatabaseError)
        }
    }
}

/// What every write checks before it writes, and a preview before it answers (AGT-072): the
/// accounts the re-costed transfers of `accounts` reach follow (TRF-025), refused when one is
/// archived (ACC-061B), and every figure stays within the limit (TRX-020). Answers those
/// followers; writes nothing.
async fn follow_and_check(
    repo: &dyn AccountRepository,
    accounts: &mut [&mut Account],
) -> Result<Vec<Account>, AccountError> {
    let followers = follow_transfers(repo, accounts).await?;
    for account in accounts.iter().map(|account| &**account).chain(&followers) {
        account.written_figures_within_limit()?;
    }
    Ok(followers)
}

/// Persists the pending changes of `accounts` and of the accounts their re-costed
/// transfers reach (TRF-025), in one database transaction.
async fn save_accounts(
    repo: &dyn AccountRepository,
    accounts: &mut [&mut Account],
) -> Result<(), AccountError> {
    save_accounts_marked(repo, accounts, None).await
}

/// `save_accounts`, the transactions of `marked` marked with its agent's session in the
/// same write (AGT-045, AGT-049).
async fn save_accounts_marked(
    repo: &dyn AccountRepository,
    accounts: &mut [&mut Account],
    marked: Option<(&[String], &AgentRecording)>,
) -> Result<(), AccountError> {
    let mut followers = follow_and_check(repo, accounts).await?;
    let mut written: Vec<&mut Account> = accounts
        .iter_mut()
        .map(|account| &mut **account)
        .chain(followers.iter_mut())
        .collect();
    let saved = match marked {
        Some((ids, mark)) => repo.save_all_marked(&mut written, ids, mark).await,
        None => repo.save_all(&mut written).await,
    };
    saved.map_err(|e| save_error("save_accounts", e))
}

/// Persists an Account aggregate's pending changes for the holding-transaction
/// family, with the transfers in its re-costed transfers out reach (TRF-025).
/// Translates repository failures into `AccountError::DatabaseError` after
/// logging the underlying error.
async fn save_account(
    repo: &dyn AccountRepository,
    account: &mut Account,
) -> Result<(), AccountError> {
    let mut followers = follow_and_check(repo, &mut [&mut *account]).await?;
    if !followers.is_empty() {
        let mut written: Vec<&mut Account> = std::iter::once(&mut *account)
            .chain(followers.iter_mut())
            .collect();
        return repo
            .save_all(&mut written)
            .await
            .map_err(|e| save_error("save_account", e));
    }
    repo.save(account)
        .await
        .map_err(|e| save_error("save_account", e))
}

/// A failed save, logged and translated to `DatabaseError`.
fn save_error(op: &'static str, e: anyhow::Error) -> AccountError {
    tracing::error!(target: BACKEND, op = %op, err = ?e, "repository failure");
    AccountError::DatabaseError
}

#[cfg(test)]
#[path = "service_tests.rs"]
mod tests;
