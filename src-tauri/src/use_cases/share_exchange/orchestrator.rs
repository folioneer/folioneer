use super::error::{ShareExchangeError, ShareExchangeTask};
use crate::context::account::{
    AccountError, AccountServiceContract, AgentRecording, FractionPart, ShareExchangeEntry,
    ShareExchangePreview, ShareExchangeView, Transaction, RATE_OF_ONE,
};
use crate::context::asset::{Asset, AssetClass, AssetServiceContract};
use crate::context::currency::CurrencyService;
use crate::core::logger::BACKEND;
use std::sync::Arc;

/// What a share exchange is recorded with (SHX-010, SHX-011): figures in micro-units,
/// quantities in hundred-millionths.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShareExchangeRequest {
    /// The asset given up.
    pub asset_given_id: String,
    /// The asset received.
    pub asset_received_id: String,
    /// Business date (YYYY-MM-DD).
    pub date: String,
    /// The quantity given up.
    pub quantity_given: i64,
    /// The quantity received.
    pub quantity_received: i64,
    /// The cash paid with the exchange, in the given asset's currency; none without.
    pub cash_paid: Option<i64>,
    /// The rate of the cash paid to the account's currency; one between the same currencies.
    pub cash_rate: Option<i64>,
    /// The value of one share received on the date, in the received asset's currency; `None`
    /// takes the price recorded that day (SHX-011A).
    pub value_received: Option<i64>,
    /// The rate of that value to the account's currency; `None` takes one between the same
    /// currencies, else the stored rate of the date (SHX-011, FXR-035).
    pub value_rate: Option<i64>,
    /// Note carried by every part.
    pub note: Option<String>,
    /// SHX-010B — a spin-off: the original kept, `quantity_given` none or 0, else refused.
    pub spin_off: bool,
    /// SHX-010B — a spin-off's percentage of the original's cost moved (millionths of a
    /// percent); none moves nothing.
    pub spin_off_percentage: Option<i64>,
    /// FRA-024 — the fraction of the shares received sold for cash, recorded with it.
    pub fraction: Option<FractionPart>,
}

/// What a share exchange is corrected with (SHX-030): everything but its assets, as
/// `ShareExchangeRequest` takes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShareExchangeCorrection {
    /// Business date (YYYY-MM-DD).
    pub date: String,
    /// The quantity given up.
    pub quantity_given: i64,
    /// The quantity received.
    pub quantity_received: i64,
    /// The cash paid, in the given asset's currency; none takes the cash part away.
    pub cash_paid: Option<i64>,
    /// The rate of the cash paid to the account's currency.
    pub cash_rate: Option<i64>,
    /// The value of one share received; `None` takes the price recorded on the date.
    pub value_received: Option<i64>,
    /// The rate of that value to the account's currency.
    pub value_rate: Option<i64>,
    /// Note carried by every part.
    pub note: Option<String>,
    /// SHX-010B — a spin-off: the original kept, `quantity_given` none or 0, else refused.
    pub spin_off: bool,
    /// SHX-010B — a spin-off's percentage of the original's cost moved (millionths of a
    /// percent); none moves nothing.
    pub spin_off_percentage: Option<i64>,
}

/// Why an agent's share exchange was not recorded and marked (AGT-049).
#[derive(Debug)]
pub enum AgentShareExchangeError {
    /// The exchange was refused as the window's is.
    Refused(ShareExchangeError),
    /// The exchange and its marks could not be written: nothing was recorded.
    NotRecorded,
}

/// Cross-BC orchestrator of the share exchange (SHX).
pub struct ShareExchangeUseCase {
    account_service: Arc<dyn AccountServiceContract>,
    asset_service: Arc<dyn AssetServiceContract>,
    currency_service: Arc<CurrencyService>,
}

impl ShareExchangeUseCase {
    /// Creates a new ShareExchangeUseCase.
    pub fn new(
        account_service: Arc<dyn AccountServiceContract>,
        asset_service: Arc<dyn AssetServiceContract>,
        currency_service: Arc<CurrencyService>,
    ) -> Self {
        Self {
            account_service,
            asset_service,
            currency_service,
        }
    }

    /// SHX-010 to SHX-029 — records a share exchange in `account_id`: both assets checked,
    /// the value of the shares received and the rates resolved, the parts placed as one.
    pub async fn record_share_exchange(
        &self,
        account_id: &str,
        request: ShareExchangeRequest,
    ) -> Result<Vec<Transaction>, ShareExchangeError> {
        let entry = self.entry(account_id, request).await?;
        Ok(self
            .account_service
            .record_share_exchange(account_id, entry)
            .await?)
    }

    /// AGT-045 / AGT-049 — records a share exchange as `record_share_exchange` does, every
    /// part marked with the agent's session in the same write: when they cannot be written,
    /// nothing is.
    pub async fn record_share_exchange_by_agent(
        &self,
        account_id: &str,
        request: ShareExchangeRequest,
        mark: &AgentRecording,
    ) -> Result<Vec<Transaction>, AgentShareExchangeError> {
        let entry = self
            .entry(account_id, request)
            .await
            .map_err(AgentShareExchangeError::Refused)?;
        self.account_service
            .record_share_exchange_by_agent(account_id, entry, mark)
            .await
            // A database failure before the write is reported as one during it: either way,
            // nothing was recorded.
            .map_err(|error| match error {
                AccountError::DatabaseError => AgentShareExchangeError::NotRecorded,
                error => AgentShareExchangeError::Refused(error.into()),
            })
    }

    /// AGT-072 — what `record_share_exchange` would make of the account, with the same checks,
    /// value and rates, nothing written.
    pub async fn preview_share_exchange(
        &self,
        account_id: &str,
        request: ShareExchangeRequest,
    ) -> Result<ShareExchangePreview, ShareExchangeError> {
        let entry = self.entry(account_id, request).await?;
        Ok(self
            .account_service
            .preview_share_exchange(account_id, entry)
            .await?)
    }

    /// SHX-052 — the share exchange `record_share_exchange` would make of the account, read as
    /// one, with the same checks, value and rates; nothing written or published.
    pub async fn preview_share_exchange_view(
        &self,
        account_id: &str,
        request: ShareExchangeRequest,
    ) -> Result<ShareExchangeView, ShareExchangeError> {
        let preview = self.preview_share_exchange(account_id, request).await?;
        preview
            .parts
            .first()
            .and_then(|part| part.share_exchange_id.as_deref())
            .and_then(|id| ShareExchangeView::from_parts(id, &preview.parts))
            // FRA-025 — with the Fraction recorded with it.
            .map(|view| ShareExchangeView {
                fraction: preview.fraction.clone(),
                ..view
            })
            // As `share_exchange_view` reads one without a side (SHX-050).
            .ok_or_else(|| {
                tracing::error!(target: BACKEND, account_id = %account_id, "share exchange preview: parts without a given or a received side");
                AccountError::ShareExchangeNotFound.into()
            })
    }

    /// SHX-030 — corrects the share exchange `share_exchange_id` as one, its assets kept: the
    /// value and the rates resolved again, a date moved with no value reading the price of
    /// the new date (SHX-011A).
    pub async fn correct_share_exchange(
        &self,
        share_exchange_id: &str,
        correction: ShareExchangeCorrection,
    ) -> Result<Vec<Transaction>, ShareExchangeError> {
        let stored = self
            .account_service
            .share_exchange_view(share_exchange_id)
            .await?;
        let request = ShareExchangeRequest {
            asset_given_id: stored.asset_given_id,
            asset_received_id: stored.asset_received_id,
            date: correction.date,
            quantity_given: correction.quantity_given,
            quantity_received: correction.quantity_received,
            cash_paid: correction.cash_paid,
            cash_rate: correction.cash_rate,
            value_received: correction.value_received,
            value_rate: correction.value_rate,
            note: correction.note,
            spin_off: correction.spin_off,
            spin_off_percentage: correction.spin_off_percentage,
            // FRA-031 — a correction carries no Fraction: one is corrected on its own.
            fraction: None,
        };
        let entry = self.entry(&stored.account_id, request).await?;
        Ok(self
            .account_service
            .correct_share_exchange(share_exchange_id, entry)
            .await?)
    }

    /// SHX-050 — a share exchange read as one from its parts.
    pub async fn get_share_exchange(
        &self,
        share_exchange_id: &str,
    ) -> Result<ShareExchangeView, ShareExchangeError> {
        Ok(self
            .account_service
            .share_exchange_view(share_exchange_id)
            .await?)
    }

    /// SHX-040 — removes every part of the share exchange together.
    pub async fn cancel_share_exchange(
        &self,
        share_exchange_id: &str,
    ) -> Result<(), ShareExchangeError> {
        Ok(self
            .account_service
            .cancel_share_exchange(share_exchange_id)
            .await?)
    }

    /// SHX-010 / SHX-011 — the entry the account context places: both assets tradable, the
    /// cash rate one within a currency, the value given or the price recorded on the date,
    /// its rate given, one within a currency, or the stored rate of the date.
    async fn entry(
        &self,
        account_id: &str,
        request: ShareExchangeRequest,
    ) -> Result<ShareExchangeEntry, ShareExchangeError> {
        Transaction::validate_date(&request.date)?;
        let given = self.exchangeable(&request.asset_given_id).await?;
        let received = self.exchangeable(&request.asset_received_id).await?;
        let currency = self.currency_of(account_id).await?;
        // SHX-010B — a spin-off's cash part is refused before any rate is looked up for it.
        if request.spin_off && request.cash_paid.is_some() {
            return Err(AccountError::SpinOffWithCash.into());
        }
        let cash_paid = match request.cash_paid {
            // SHX-010 — a rate for a cash part the exchange does not have is refused.
            None if request.cash_rate.is_some() => {
                return Err(AccountError::ShareExchangeRateWithoutCash.into())
            }
            None => None,
            Some(paid) => Some((
                paid,
                self.rate(&given.currency, &currency, request.cash_rate, None)
                    .await?,
            )),
        };
        let defaulted = request.value_received.is_none();
        let mut value_received = match request.value_received {
            Some(value) => Some(value),
            None => self
                .asset_service
                .price_as_of(&received.id, &request.date)
                .await
                .map_err(|e| {
                    tracing::error!(target: BACKEND, asset_id = %received.id, err = ?e, "share exchange: price_as_of failed");
                    AccountError::DatabaseError
                })?
                .filter(|price| price.date == request.date)
                .map(|price| price.price),
        };
        // SHX-011 — without a value, its rate decides nothing: none is looked up, and the
        // account context refuses one other than one within a currency. SHX-011A — a price
        // taken by default, with no rate and no cash part, leaves the value none.
        let value_rate = match value_received {
            // SHX-011 — a rate for a value the exchange does not have is refused.
            None if request.value_rate.is_some() => {
                return Err(AccountError::ShareExchangeRateWithoutValue.into())
            }
            None => RATE_OF_ONE,
            Some(_) => match self
                .rate(
                    &received.currency,
                    &currency,
                    request.value_rate,
                    Some(&request.date),
                )
                .await
            {
                Ok(rate) => rate,
                Err(ShareExchangeError::Account(AccountError::ShareExchangeRateMissing {
                    ..
                })) if defaulted && cash_paid.is_none() => {
                    value_received = None;
                    RATE_OF_ONE
                }
                Err(error) => return Err(error),
            },
        };
        Ok(ShareExchangeEntry {
            asset_given_id: request.asset_given_id,
            asset_received_id: request.asset_received_id,
            given_currency: given.currency,
            received_currency: received.currency,
            date: request.date,
            quantity_given: request.quantity_given,
            quantity_received: request.quantity_received,
            cash_paid,
            value_received,
            value_rate,
            note: request.note,
            spin_off: request.spin_off,
            spin_off_percentage: request.spin_off_percentage,
            fraction: request.fraction,
        })
    }

    /// SHX-010 / SHX-011 — a rate from `from` to `to`: the one given; else one between the
    /// same currencies or, when `stored_on` names a date, the stored rate of that date
    /// (FXR-035). The account context refuses a rate other than one within a currency.
    async fn rate(
        &self,
        from: &str,
        to: &str,
        given: Option<i64>,
        stored_on: Option<&str>,
    ) -> Result<i64, ShareExchangeError> {
        if let Some(rate) = given {
            return Ok(rate);
        }
        if from == to {
            return Ok(RATE_OF_ONE);
        }
        let stored = match stored_on {
            Some(date) => self
                .currency_service
                .resolve_rate_micros(from, to, date)
                .await
                .map_err(|e| {
                    tracing::error!(target: BACKEND, from = %from, to = %to, err = ?e, "share exchange rate: resolve_rate failed");
                    AccountError::DatabaseError
                })?,
            None => None,
        };
        stored.ok_or_else(|| {
            AccountError::ShareExchangeRateMissing {
                from_currency: from.to_string(),
                to_currency: to.to_string(),
            }
            .into()
        })
    }

    /// SHX-010 — the asset exists, is not archived and is not a Cash Asset.
    async fn exchangeable(&self, asset_id: &str) -> Result<Asset, ShareExchangeError> {
        let asset = self
            .asset_service
            .get_asset_by_id(asset_id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, asset_id = %asset_id, err = ?e, "share exchange: get_asset_by_id failed");
                AccountError::DatabaseError
            })?;
        match asset {
            None => Err(ShareExchangeTask::AssetNotFound.into()),
            Some(asset) if asset.class == AssetClass::Cash => {
                Err(ShareExchangeTask::ShareExchangeOfCash.into())
            }
            Some(asset) if asset.is_archived => Err(ShareExchangeTask::ArchivedAsset.into()),
            Some(asset) => Ok(asset),
        }
    }

    async fn currency_of(&self, account_id: &str) -> Result<String, ShareExchangeError> {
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
