use super::error::{FreeSharesError, FreeSharesTask, SplitError, SplitTask};
use crate::context::account::EntryDate;
use crate::context::account::{
    AccountError, AccountService, AgentRecording, FractionOperation, FractionPart, FractionView,
    RecordingOp, RecordingPreview, StockSplitPosition, Transaction,
};
use crate::context::asset::{AssetClass, AssetServiceContract};
use crate::core::logger::BACKEND;
use crate::use_cases::shared::entered_today::entered_today;
use crate::use_cases::transaction::shared::{
    ensure_cash_for, ensure_held_asset, ensure_sellable, holds, rounded, told, HeldAsset,
    Previewed, SplitSize, TransactionDraftError, TransactionDraftTask, MICRO_WIDE,
};
use std::sync::Arc;

/// A split as the user is still entering it (SPL-062/063). Empty strings are fields not filled
/// yet.
#[derive(Debug, Clone, serde::Deserialize, specta::Type)]
#[serde(deny_unknown_fields)]
pub struct StockSplitDraft {
    /// The account.
    pub account_id: String,
    /// The asset that splits.
    pub asset_id: String,
    /// ISO date, empty until entered.
    pub date: String,
    /// The size of the split.
    pub size: SplitSize,
    /// The split being corrected, if any: its position is not previewed (SPL-063).
    pub correcting: Option<String>,
}

/// What recording a split draft would do (SPL-062): the form shows it and computes none.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, specta::Type)]
pub struct StockSplitPreview {
    /// The micro-scaled factor recording would store (SPL-061).
    pub factor: i64,
    /// The position on the split's date, before and after; `None` for a correction.
    pub position: Option<StockSplitPosition>,
    /// The asset's latest price before the split's date, carried across the split:
    /// `round(price × MICRO / factor)` (SPL-040); `None` when it has none.
    pub price_after_split: Option<i64>,
}

/// Records and previews a stock split (SPL) and free shares (FSD), each alone or with the
/// Fraction it left (FRA-024).
///
/// `asset_service` answers what each operation checks of its asset and seeds the system Cash
/// Asset before a Fraction's cash (CSH-010).
pub struct SplitUseCase {
    account_service: Arc<AccountService>,
    asset_service: Arc<dyn AssetServiceContract>,
}

impl SplitUseCase {
    /// Creates a new SplitUseCase.
    pub fn new(
        account_service: Arc<AccountService>,
        asset_service: Arc<dyn AssetServiceContract>,
    ) -> Self {
        Self {
            account_service,
            asset_service,
        }
    }

    /// Whether the account holds the asset today: a quantity above zero. A closed position
    /// keeps its holding at zero, and is not held.
    async fn holds(&self, account_id: &str, asset_id: &str) -> Result<bool, AccountError> {
        holds(&self.account_service, account_id, asset_id).await
    }

    /// SPL-062 — checks a split draft without writing anything: the factor it would store,
    /// what it would make of the position, the price to carry across it — or the first
    /// problem, as recording would report it.
    pub async fn validate_stock_split_draft(
        &self,
        draft: StockSplitDraft,
    ) -> Result<StockSplitPreview, TransactionDraftError> {
        if draft.date.trim().is_empty() {
            return Err(TransactionDraftTask::DateMissing.into());
        }
        let factor = draft.size.factor()?;
        let date = entered_today(&draft.date)?;
        let position = if draft.correcting.is_some() {
            // SPL-063 — a correction is checked on its date and factor alone.
            Transaction::split(
                draft.account_id.clone(),
                draft.asset_id.clone(),
                date,
                factor,
                None,
            )?;
            None
        } else {
            // SPL-062 — an account that does not exist is said as such, before its
            // position is asked for.
            if self
                .account_service
                .get_by_id(&draft.account_id)
                .await?
                .is_none()
            {
                return Err(AccountError::AccountNotFound {
                    account_id: draft.account_id.clone(),
                }
                .into());
            }
            // SPL-012 — a position closed today cannot be split, whatever it held then.
            if !self.holds(&draft.account_id, &draft.asset_id).await? {
                return Err(AccountError::ClosedPosition.into());
            }
            Some(
                self.account_service
                    .preview_split(&draft.account_id, &draft.asset_id, date, factor)
                    .await?,
            )
        };
        // SPL-040 — the latest price strictly before the split's date, carried across it.
        // It helps fill a field: without one, or when prices cannot be read, there is none.
        let prices = self
            .asset_service
            .get_asset_prices(&draft.asset_id)
            .await
            .unwrap_or_else(|e| {
                tracing::error!(target: BACKEND, asset_id = %draft.asset_id, err = ?e, "validate_stock_split_draft: price read failed");
                Vec::new()
            });
        let price_after_split = prices
            .into_iter()
            .filter(|price| price.date < draft.date)
            .max_by(|a, b| a.date.cmp(&b.date))
            .and_then(|latest| rounded(i128::from(latest.price) * MICRO_WIDE, i128::from(factor)));
        Ok(StockSplitPreview {
            factor,
            position,
            price_after_split,
        })
    }

    /// AGT-072 — what recording a split would do, nothing written, with the split's checks.
    pub async fn preview_split_recording(
        &self,
        account_id: &str,
        asset_id: String,
        date: EntryDate,
        factor: i64,
        note: Option<String>,
    ) -> Result<RecordingPreview, SplitError> {
        self.ensure_splittable(account_id, &asset_id).await?;
        self.account_service
            .preview_recording(
                account_id,
                RecordingOp::Split {
                    asset_id,
                    date,
                    factor,
                    note,
                },
            )
            .await
            .map_err(SplitError::Account)
    }

    /// Records a FreeShares distribution attributed to a held distributing asset
    /// (FSD-011/022).
    ///
    /// The distribution has no cash leg (FSD-022d — no `ensure_cash_asset`, no
    /// `InsufficientCash`) and never touches an `AssetPrice` row (FSD-024).
    /// Returns `FreeSharesError`.
    pub async fn record_free_shares(
        &self,
        account_id: &str,
        asset_id: String,
        date: EntryDate,
        quantity: i64,
        note: Option<String>,
    ) -> Result<Transaction, FreeSharesError> {
        self.ensure_distributing(account_id, &asset_id).await?;

        // Delegate to the account BC; its `AccountError` surfaces on the
        // free-shares wire as `FreeSharesError::Account`.
        self.account_service
            .record_free_shares(account_id, asset_id, date, quantity, note)
            .await
            .map_err(FreeSharesError::Account)
    }

    /// FRA-024 — records free shares, `delivered` as the broker delivered them, with their
    /// Fraction in one write; checked as free shares are (FSD-011).
    pub async fn record_free_shares_with_fraction(
        &self,
        account_id: &str,
        asset_id: String,
        date: EntryDate,
        delivered: i64,
        note: Option<String>,
        fraction: FractionPart,
    ) -> Result<Vec<Transaction>, FreeSharesError> {
        self.ensure_distributing(account_id, &asset_id).await?;
        // FRA-024 — its Fraction checked as one recorded alone (FRA-010, SEL-037).
        self.ensure_sellable(account_id, &asset_id).await?;
        self.ensure_cash_for(account_id, "record_free_shares_with_fraction")
            .await?;
        self.account_service
            .record_with_fraction(
                account_id,
                FractionOperation::FreeShares {
                    asset_id,
                    date,
                    delivered,
                    note,
                },
                fraction,
            )
            .await
            .map_err(FreeSharesError::Account)
    }

    /// AGT-063A — `record_free_shares_with_fraction` as an AI agent's, every line marked in the
    /// same write (AGT-045, AGT-049).
    #[allow(
        clippy::too_many_arguments,
        reason = "the operation's figures, its fraction and the agent's mark, as the window's path takes them"
    )]
    pub async fn record_free_shares_with_fraction_by_agent(
        &self,
        account_id: &str,
        asset_id: String,
        date: EntryDate,
        delivered: i64,
        note: Option<String>,
        fraction: FractionPart,
        mark: &AgentRecording,
    ) -> Result<Vec<Transaction>, FreeSharesError> {
        self.ensure_distributing(account_id, &asset_id).await?;
        self.ensure_sellable(account_id, &asset_id).await?;
        self.ensure_cash_for(account_id, "record_free_shares_with_fraction_by_agent")
            .await?;
        self.account_service
            .record_with_fraction_by_agent(
                account_id,
                FractionOperation::FreeShares {
                    asset_id,
                    date,
                    delivered,
                    note,
                },
                fraction,
                mark,
            )
            .await
            .map_err(FreeSharesError::Account)
    }

    /// FRA-025 — the Fraction `record_free_shares_with_fraction` would make, nothing written.
    pub async fn preview_free_shares_with_fraction(
        &self,
        account_id: &str,
        asset_id: String,
        date: EntryDate,
        delivered: i64,
        fraction: FractionPart,
    ) -> Result<FractionView, FreeSharesError> {
        self.ensure_distributing(account_id, &asset_id).await?;
        // FRA-024 — its Fraction checked as one recorded alone (FRA-010, SEL-037).
        self.ensure_sellable(account_id, &asset_id).await?;
        self.account_service
            .preview_with_fraction(
                account_id,
                FractionOperation::FreeShares {
                    asset_id,
                    date,
                    delivered,
                    note: None,
                },
                fraction,
            )
            .await
            .map_err(FreeSharesError::Account)
    }

    /// Records a stock split rescaling a held position (SPL-010/012).
    ///
    /// Cross-BC guards (SPL-012): rejects if the account is unknown, the asset
    /// is unknown, not currently held, or a Cash Asset. No cash leg. The factor
    /// and replay guards (SPL-011/021) live in the account BC.
    pub async fn record_split(
        &self,
        account_id: &str,
        asset_id: String,
        date: EntryDate,
        factor: i64,
        note: Option<String>,
    ) -> Result<Transaction, SplitError> {
        self.ensure_splittable(account_id, &asset_id).await?;

        // Delegate to the account BC; its `AccountError` surfaces on the
        // split wire as `SplitError::Account`.
        self.account_service
            .record_split(account_id, asset_id, date, factor, note)
            .await
            .map_err(SplitError::Account)
    }

    /// FRA-024 — records a split with its Fraction in one write; checked as a split is
    /// (SPL-012).
    pub async fn record_split_with_fraction(
        &self,
        account_id: &str,
        asset_id: String,
        date: EntryDate,
        factor: i64,
        note: Option<String>,
        fraction: FractionPart,
    ) -> Result<Vec<Transaction>, SplitError> {
        self.ensure_splittable(account_id, &asset_id).await?;
        // FRA-024 — its Fraction checked as one recorded alone (FRA-010, SEL-037).
        self.ensure_sellable(account_id, &asset_id).await?;
        self.ensure_cash_for(account_id, "record_split_with_fraction")
            .await?;
        self.account_service
            .record_with_fraction(
                account_id,
                FractionOperation::Split {
                    asset_id,
                    date,
                    factor,
                    note,
                },
                fraction,
            )
            .await
            .map_err(SplitError::Account)
    }

    /// AGT-063A — `record_split_with_fraction` as an AI agent's, every line marked in the same
    /// write (AGT-045, AGT-049).
    #[allow(
        clippy::too_many_arguments,
        reason = "the operation's figures, its fraction and the agent's mark, as the window's path takes them"
    )]
    pub async fn record_split_with_fraction_by_agent(
        &self,
        account_id: &str,
        asset_id: String,
        date: EntryDate,
        factor: i64,
        note: Option<String>,
        fraction: FractionPart,
        mark: &AgentRecording,
    ) -> Result<Vec<Transaction>, SplitError> {
        self.ensure_splittable(account_id, &asset_id).await?;
        self.ensure_sellable(account_id, &asset_id).await?;
        self.ensure_cash_for(account_id, "record_split_with_fraction_by_agent")
            .await?;
        self.account_service
            .record_with_fraction_by_agent(
                account_id,
                FractionOperation::Split {
                    asset_id,
                    date,
                    factor,
                    note,
                },
                fraction,
                mark,
            )
            .await
            .map_err(SplitError::Account)
    }

    /// FRA-025 — the Fraction `record_split_with_fraction` would make, nothing written.
    pub async fn preview_split_with_fraction(
        &self,
        account_id: &str,
        asset_id: String,
        date: EntryDate,
        factor: i64,
        fraction: FractionPart,
    ) -> Result<FractionView, SplitError> {
        self.ensure_splittable(account_id, &asset_id).await?;
        // FRA-024 — its Fraction checked as one recorded alone (FRA-010, SEL-037).
        self.ensure_sellable(account_id, &asset_id).await?;
        self.account_service
            .preview_with_fraction(
                account_id,
                FractionOperation::Split {
                    asset_id,
                    date,
                    factor,
                    note: None,
                },
                fraction,
            )
            .await
            .map_err(SplitError::Account)
    }

    /// FSD-011 — the account exists, the distributing asset exists, is not the cash line and
    /// is held today.
    async fn ensure_distributing(
        &self,
        account_id: &str,
        asset_id: &str,
    ) -> Result<(), FreeSharesError> {
        self.account_service.ensure_not_archived(account_id).await?;
        // FSD-011 — free shares need the asset held today (`None`); only a dividend is
        // judged on its own date (DIV-011).
        ensure_held_asset(
            &self.account_service,
            &*self.asset_service,
            account_id,
            asset_id,
            None,
        )
        .await
        .map(|_| ())
        .map_err(|refused| match refused {
            HeldAsset::Refused(error) => error.into(),
            HeldAsset::NotFound => FreeSharesTask::AssetNotFound.into(),
            HeldAsset::Cash => FreeSharesTask::FreeSharesOnCashAsset.into(),
            HeldAsset::NotHeld => FreeSharesTask::AssetNotHeld.into(),
        })
    }

    /// AGT-072 — what recording free shares would do, nothing written, with their checks.
    pub async fn preview_free_shares(
        &self,
        account_id: &str,
        asset_id: String,
        date: EntryDate,
        quantity: i64,
        note: Option<String>,
    ) -> Result<RecordingPreview, FreeSharesError> {
        self.ensure_distributing(account_id, &asset_id).await?;
        let op = RecordingOp::FreeShares {
            asset_id,
            date,
            quantity,
            note,
        };
        self.account_service
            .preview_recording(account_id, op)
            .await
            .map_err(FreeSharesError::Account)
    }

    /// SPL-012 — the account exists, the asset exists and is not the cash line, and the
    /// account holds it today.
    async fn ensure_splittable(&self, account_id: &str, asset_id: &str) -> Result<(), SplitError> {
        self.account_service.ensure_not_archived(account_id).await?;
        self.account_service
            .get_by_id(account_id)
            .await?
            .ok_or_else(|| AccountError::AccountNotFound {
                account_id: account_id.to_string(),
            })?;
        let asset = self
            .asset_service
            .get_asset_by_id(asset_id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, account_id = %account_id, asset_id = %asset_id, err = ?e, "record_split: get_asset_by_id failed");
                AccountError::DatabaseError
            })?;
        match asset {
            None => return Err(SplitTask::AssetNotFound.into()),
            Some(a) if a.class == AssetClass::Cash => {
                return Err(AccountError::SplitOnCashAsset.into())
            }
            Some(_) => {}
        }
        if !self.holds(account_id, asset_id).await? {
            return Err(SplitTask::AssetNotHeld.into());
        }
        Ok(())
    }

    /// Neither the account nor the asset is archived (`shared::ensure_sellable`).
    async fn ensure_sellable(&self, account_id: &str, asset_id: &str) -> Result<(), AccountError> {
        ensure_sellable(
            &self.account_service,
            &*self.asset_service,
            account_id,
            asset_id,
        )
        .await
    }

    /// The account is there and its cash line seeded (`shared::ensure_cash_for`).
    async fn ensure_cash_for(&self, account_id: &str, op: &str) -> Result<(), AccountError> {
        ensure_cash_for(&self.account_service, &*self.asset_service, account_id, op).await
    }

    /// AGT-072 — `previewed` as it is told: the account on the evening of `date`, without the
    /// recording and with it.
    pub(super) async fn told(
        &self,
        previewed: RecordingPreview,
        account_name: String,
        currency: String,
        date: EntryDate,
    ) -> Result<Previewed, AccountError> {
        told(
            &self.account_service,
            &*self.asset_service,
            previewed,
            account_name,
            currency,
            date.date(),
        )
        .await
    }
}

#[cfg(test)]
#[path = "orchestrator_tests.rs"]
mod tests;
