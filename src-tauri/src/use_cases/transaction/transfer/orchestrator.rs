use super::error::{TransferError, TransferTask};
use crate::context::account::EntryDate;
use crate::context::account::{
    AccountError, AccountService, AgentRecording, CashTransferFigures, Transaction,
    TransferPreview, TransferView,
};
use crate::context::asset::{AssetClass, AssetServiceContract};
use crate::context::currency::CurrencyService;
use crate::core::logger::BACKEND;
use crate::shared::domain::iso_date::iso_text;
use std::sync::Arc;

/// What a transfer is recorded or corrected with (TRF-011, TRF-022).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransferFigures {
    /// Business date (YYYY-MM-DD).
    pub date: EntryDate,
    /// Quantity leaving the sending account (hundred-millionths).
    pub quantity_sent: i64,
    /// Quantity reaching the receiving account (hundred-millionths), not above the quantity sent.
    pub quantity_received: i64,
    /// Rate from the sending account's currency to the receiving one's (micros); `None`
    /// takes the stored rate of the date (TRF-022).
    pub exchange_rate: Option<i64>,
    /// Note carried by every part.
    pub note: Option<String>,
}

/// What a cash transfer is recorded or corrected with (TRF-071).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CashTransferEntry {
    /// Business date (YYYY-MM-DD).
    pub date: EntryDate,
    /// The amount sent, in the sending account's currency (micro-units).
    pub amount: i64,
    /// Rate from the sending account's currency to the receiving one's (micros); `None`
    /// takes the stored rate of the date (TRF-072).
    pub exchange_rate: Option<i64>,
    /// Note carried by both sides.
    pub note: Option<String>,
}

/// TRF-072B — what a cash transfer, or its correction, would give the receiving account.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, specta::Type)]
pub struct CashTransferPreview {
    /// The cash the receiving account would get, in its currency (micro-units).
    pub amount_received_micros: i64,
    /// The rate used (micros): the one given, else the stored rate of the date — one between
    /// accounts of one currency.
    pub exchange_rate: i64,
}

/// Why an agent's transfer was not recorded and marked (AGT-049).
#[derive(Debug)]
pub enum AgentTransferError {
    /// The transfer was refused as the window's is.
    Refused(TransferError),
    /// The transfer and its marks could not be written: nothing was recorded.
    NotRecorded,
}

/// Cross-BC orchestrator of the transfer (TRF).
pub struct TransferUseCase {
    account_service: Arc<AccountService>,
    asset_service: Arc<dyn AssetServiceContract>,
    currency_service: Arc<CurrencyService>,
}

impl TransferUseCase {
    /// Creates a new TransferUseCase.
    pub fn new(
        account_service: Arc<AccountService>,
        asset_service: Arc<dyn AssetServiceContract>,
        currency_service: Arc<CurrencyService>,
    ) -> Self {
        Self {
            account_service,
            asset_service,
            currency_service,
        }
    }

    /// The account context the transfer is placed in.
    pub(super) fn account_service(&self) -> &AccountService {
        &self.account_service
    }

    /// Records a transfer of `asset_id` from one account to another (TRF-010 to TRF-022):
    /// every part, the fee in kind first when there is one.
    pub async fn record_transfer(
        &self,
        from_account_id: &str,
        to_account_id: &str,
        asset_id: String,
        figures: TransferFigures,
    ) -> Result<Vec<Transaction>, TransferError> {
        self.account_service
            .ensure_transfer_ends_not_archived(from_account_id, to_account_id)
            .await?;
        self.ensure_transferable(&asset_id).await?;
        let rate = self.rate(from_account_id, to_account_id, &figures).await?;
        Ok(self
            .account_service
            .record_transfer(
                from_account_id,
                to_account_id,
                asset_id,
                figures.date,
                figures.quantity_sent,
                figures.quantity_received,
                rate,
                figures.note,
            )
            .await?)
    }

    /// AGT-045 / AGT-049 — records a transfer as `record_transfer` does, every part marked
    /// with the agent's session in the same write: when they cannot be written, nothing is.
    pub async fn record_transfer_by_agent(
        &self,
        from_account_id: &str,
        to_account_id: &str,
        asset_id: String,
        figures: TransferFigures,
        mark: &AgentRecording,
    ) -> Result<Vec<Transaction>, AgentTransferError> {
        self.account_service
            .ensure_transfer_ends_not_archived(from_account_id, to_account_id)
            .await
            .map_err(|error| AgentTransferError::Refused(error.into()))?;
        self.ensure_transferable(&asset_id)
            .await
            .map_err(AgentTransferError::Refused)?;
        let rate = self
            .rate(from_account_id, to_account_id, &figures)
            .await
            .map_err(AgentTransferError::Refused)?;
        self.account_service
            .record_transfer_by_agent(
                from_account_id,
                to_account_id,
                asset_id,
                figures.date,
                figures.quantity_sent,
                figures.quantity_received,
                rate,
                figures.note,
                mark,
            )
            .await
            // A database failure before the write is reported as one during it: either way,
            // nothing was recorded.
            .map_err(|error| match error {
                AccountError::DatabaseError => AgentTransferError::NotRecorded,
                error => AgentTransferError::Refused(error.into()),
            })
    }

    /// AGT-065A — what `record_transfer` would make of the two accounts, with the same
    /// checks and the same rate, nothing written.
    pub async fn preview_transfer(
        &self,
        from_account_id: &str,
        to_account_id: &str,
        asset_id: String,
        figures: TransferFigures,
    ) -> Result<TransferPreview, TransferError> {
        self.account_service
            .ensure_transfer_ends_not_archived(from_account_id, to_account_id)
            .await?;
        self.ensure_transferable(&asset_id).await?;
        let rate = self.rate(from_account_id, to_account_id, &figures).await?;
        Ok(self
            .account_service
            .preview_transfer(
                from_account_id,
                to_account_id,
                asset_id,
                figures.date,
                figures.quantity_sent,
                figures.quantity_received,
                rate,
                figures.note,
            )
            .await?)
    }

    /// Corrects the transfer `transfer_id` as one operation (TRF-030); a correction that
    /// names no rate takes the stored rate of its date again.
    pub async fn correct_transfer(
        &self,
        transfer_id: &str,
        figures: TransferFigures,
    ) -> Result<Vec<Transaction>, TransferError> {
        let (from, to, asset_id) = self.account_service.transfer_sides(transfer_id).await?;
        self.account_service
            .ensure_transfer_ends_not_archived(&from, &to)
            .await?;
        self.ensure_transferable(&asset_id).await?;
        let rate = self.rate(&from, &to, &figures).await?;
        Ok(self
            .account_service
            .correct_transfer(
                transfer_id,
                figures.date,
                figures.quantity_sent,
                figures.quantity_received,
                rate,
                figures.note,
            )
            .await?)
    }

    /// TRF-070 to TRF-072 — records a cash transfer from one account to another, at the rate
    /// given or the stored rate of its date; returns its two sides. Each account's Cash
    /// Asset is ensured first (CSH-010).
    pub async fn record_cash_transfer(
        &self,
        from_account_id: &str,
        to_account_id: &str,
        entry: CashTransferEntry,
    ) -> Result<Vec<Transaction>, TransferError> {
        let figures = self
            .cash_figures(from_account_id, to_account_id, entry)
            .await?;
        self.ensure_cash_asset_of(from_account_id).await?;
        self.ensure_cash_asset_of(to_account_id).await?;
        Ok(self
            .account_service
            .record_cash_transfer(from_account_id, to_account_id, figures)
            .await?)
    }

    /// TRF-074 — corrects the cash transfer `transfer_id` as one operation; a correction that
    /// names no rate takes the stored rate of its date again.
    pub async fn correct_cash_transfer(
        &self,
        transfer_id: &str,
        entry: CashTransferEntry,
    ) -> Result<Vec<Transaction>, TransferError> {
        let (from, to) = self
            .account_service
            .cash_transfer_accounts(transfer_id)
            .await?;
        let figures = self.cash_figures(&from, &to, entry).await?;
        Ok(self
            .account_service
            .correct_cash_transfer(transfer_id, figures)
            .await?)
    }

    /// TRF-072B — what recording a cash transfer would give the receiving account, at the
    /// rate recording would use and with its checks; nothing written, no Cash Asset seeded.
    pub async fn preview_cash_transfer(
        &self,
        from_account_id: &str,
        to_account_id: &str,
        entry: CashTransferEntry,
    ) -> Result<CashTransferPreview, TransferError> {
        let figures = self
            .cash_figures(from_account_id, to_account_id, entry)
            .await?;
        let (exchange_rate, amount_received_micros) = (figures.exchange_rate, figures.received());
        self.account_service
            .preview_cash_transfer(from_account_id, to_account_id, figures)
            .await?;
        Ok(CashTransferPreview {
            amount_received_micros,
            exchange_rate,
        })
    }

    /// TRF-072B — what correcting the cash transfer `transfer_id` would give the receiving
    /// account, at the rate the correction would use and with its checks; nothing written.
    pub async fn preview_cash_transfer_correction(
        &self,
        transfer_id: &str,
        entry: CashTransferEntry,
    ) -> Result<CashTransferPreview, TransferError> {
        let (from, to) = self
            .account_service
            .cash_transfer_accounts(transfer_id)
            .await?;
        let figures = self.cash_figures(&from, &to, entry).await?;
        let (exchange_rate, amount_received_micros) = (figures.exchange_rate, figures.received());
        self.account_service
            .preview_cash_transfer_correction(transfer_id, figures)
            .await?;
        Ok(CashTransferPreview {
            amount_received_micros,
            exchange_rate,
        })
    }

    /// The figures a cash transfer is placed from, its rate resolved (TRF-072).
    pub(super) async fn cash_figures(
        &self,
        from_account_id: &str,
        to_account_id: &str,
        entry: CashTransferEntry,
    ) -> Result<CashTransferFigures, TransferError> {
        self.account_service
            .ensure_transfer_ends_not_archived(from_account_id, to_account_id)
            .await?;
        let exchange_rate = self
            .rate_on(
                from_account_id,
                to_account_id,
                entry.date,
                entry.exchange_rate,
            )
            .await?;
        Ok(CashTransferFigures {
            date: entry.date,
            amount: entry.amount,
            exchange_rate,
            note: entry.note,
        })
    }

    /// CSH-010 — the Cash Asset of the account's currency exists in the catalog.
    pub(super) async fn ensure_cash_asset_of(&self, account_id: &str) -> Result<(), TransferError> {
        let currency = self.currency_of(account_id).await?;
        self.asset_service
            .seed_cash_asset(&currency)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, account_id = %account_id, err = ?e, "ensure_cash_asset_of: seed_cash_asset failed");
                AccountError::DatabaseError
            })?;
        Ok(())
    }

    /// TRF-060 — a transfer read as one from its parts.
    pub async fn get_transfer(&self, transfer_id: &str) -> Result<TransferView, TransferError> {
        Ok(self.account_service.transfer_view(transfer_id).await?)
    }

    /// TRF-061 — the rate a transfer between the two accounts on `date` takes when none is
    /// given: one within a currency, else the stored rate on or before the date, or none.
    pub async fn transfer_rate(
        &self,
        from_account_id: &str,
        to_account_id: &str,
        date: EntryDate,
    ) -> Result<Option<i64>, TransferError> {
        let from = self.currency_of(from_account_id).await?;
        let to = self.currency_of(to_account_id).await?;
        Transaction::validate_date(date)?;
        Ok(self
            .currency_service
            .resolve_rate_micros(&from, &to, &iso_text(date.date()))
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, from = %from, to = %to, err = ?e, "transfer_rate: resolve_rate failed");
                AccountError::DatabaseError
            })?)
    }

    /// TRF-010 — the asset exists, is not archived and is not a Cash Asset.
    pub(super) async fn ensure_transferable(&self, asset_id: &str) -> Result<(), TransferError> {
        let asset = self
            .asset_service
            .get_asset_by_id(asset_id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, asset_id = %asset_id, err = ?e, "ensure_transferable: get_asset_by_id failed");
                AccountError::DatabaseError
            })?;
        match asset {
            None => Err(TransferTask::AssetNotFound.into()),
            Some(asset) if asset.class == AssetClass::Cash => {
                Err(TransferTask::TransferOfCash.into())
            }
            Some(asset) if asset.is_archived => Err(TransferTask::ArchivedAsset.into()),
            Some(_) => Ok(()),
        }
    }

    /// TRF-022 — the rate given or, with none, the most recent stored rate on or before the
    /// date from the sending account's currency to the receiving one's.
    pub(super) async fn rate(
        &self,
        from_account_id: &str,
        to_account_id: &str,
        figures: &TransferFigures,
    ) -> Result<i64, TransferError> {
        self.rate_on(
            from_account_id,
            to_account_id,
            figures.date,
            figures.exchange_rate,
        )
        .await
    }

    /// `rate`, from the date and the rate given.
    async fn rate_on(
        &self,
        from_account_id: &str,
        to_account_id: &str,
        date: EntryDate,
        given: Option<i64>,
    ) -> Result<i64, TransferError> {
        let from = self.currency_of(from_account_id).await?;
        let to = self.currency_of(to_account_id).await?;
        // TRF-011 — a malformed or out-of-bounds date is named as such, not as a missing rate.
        Transaction::validate_date(date)?;
        if let Some(rate) = given {
            return Ok(rate);
        }
        let resolved = self
            .currency_service
            .resolve_rate_micros(&from, &to, &iso_text(date.date()))
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, from = %from, to = %to, err = ?e, "transfer rate: resolve_rate failed");
                AccountError::DatabaseError
            })?;
        resolved.ok_or_else(|| {
            AccountError::TransferRateMissing {
                from_currency: from,
                to_currency: to,
            }
            .into()
        })
    }

    pub(super) async fn currency_of(&self, account_id: &str) -> Result<String, TransferError> {
        Ok(self
            .account_service
            .get_by_id(account_id)
            .await?
            .ok_or_else(|| AccountError::AccountNotFound {
                account_id: account_id.to_string(),
            })?
            .currency)
    }
}
