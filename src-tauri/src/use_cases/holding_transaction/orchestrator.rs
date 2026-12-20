use super::error::{
    DividendError, DividendTask, FreeSharesError, FreeSharesTask, InterestError, InterestTask,
    ManagementFeeError, ManagementFeeTask, NameLookupError, OpenHoldingError, OpenHoldingTask,
    SplitError, SplitTask, TransactionDraftError, TransactionDraftTask, WriteOffError,
    WriteOffTask,
};
use super::shared::ensure_cash_asset;
use crate::context::account::{
    Account, AccountError, AccountServiceContract, AgentRecording, EnteredAmount, FractionEntry,
    FractionOperation, FractionPart, FractionView, ManagementFeeRemoval, RecordingOp,
    RecordingPreview, StockSplitPosition, TradeOp, Transaction, TransactionType, WriteOffReason,
};
use crate::context::asset::{Asset, AssetClass, AssetServiceContract};
use crate::core::logger::BACKEND;
use crate::shared::domain::quantity::stored_non_cash_quantity;
use std::sync::Arc;

/// What a transaction draft is (TRX-062): a purchase, a sale, or a dividend being corrected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, specta::Type)]
pub enum DraftKind {
    /// A purchase.
    Purchase,
    /// A sale of a held position.
    Sell,
    /// A recorded dividend being corrected (DIV-040): the quantity carries its amount, and
    /// what was entered is a unit price with its rate — a dividend has no typed total.
    Dividend,
}

/// A transaction draft: a purchase or sale as the user is still entering it (TRX-062).
/// Empty strings are fields not filled yet; amounts are in micros.
#[derive(Debug, Clone)]
pub struct TransactionDraft {
    /// Purchase or sale.
    pub kind: DraftKind,
    /// The account, empty until chosen.
    pub account_id: String,
    /// The asset, empty until chosen.
    pub asset_id: String,
    /// ISO date, empty until entered.
    pub date: String,
    /// Quantity.
    pub quantity: i64,
    /// What the user entered: a unit price or a typed total, with rate and fees.
    pub entered: EnteredAmount,
    /// The transaction being corrected, if any — a correction is not checked for
    /// oversell here: recording it replays the ledger (SEL-030).
    pub correcting: Option<String>,
}

/// An opening balance as the user is still entering it (TRX-066). Empty strings are fields
/// not filled yet, and so is a total cost of `None`: a typed 0 is a figure (TRX-045).
#[derive(Debug, Clone)]
pub struct OpeningBalanceDraft {
    /// The account, empty until chosen.
    pub account_id: String,
    /// The asset, empty until chosen.
    pub asset_id: String,
    /// ISO date, empty until entered.
    pub date: String,
    /// Quantity, in micros.
    pub quantity: i64,
    /// Total cost in account currency, in micros; `None` until entered.
    pub total_cost: Option<i64>,
}

/// What the user should know about an opening balance that can be recorded (TRX-066).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, specta::Type)]
pub struct OpeningBalancePreview {
    /// TRX-065 — the total cost is 0: the form and the command line warn, never block.
    pub zero_cost: bool,
}

/// How the size of a split is entered (SPL-061).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, specta::Type)]
#[serde(tag = "mode", deny_unknown_fields)]
pub enum SplitSize {
    /// "new for old" shares, as a split is announced (2 for 1); `None` until typed.
    Ratio {
        /// Shares after, for `old` shares before.
        new: Option<i64>,
        /// Shares before.
        old: Option<i64>,
    },
    /// The factor itself, in micros, as a correction carries it (SPL-030).
    Factor {
        /// Micro-scaled factor (2 for 1 → 2_000_000).
        factor: i64,
    },
}

impl SplitSize {
    /// SPL-062 — the micro-scaled factor recording stores: a ratio's is
    /// `round(new × MICRO / old)`. A part not typed, or not strictly positive, and a ratio
    /// whose factor rounds to 0 or cannot be held are no factor.
    pub fn factor(self) -> Result<i64, AccountError> {
        match self {
            SplitSize::Ratio {
                new: Some(new),
                old: Some(old),
            } if new > 0 && old > 0 => rounded(i128::from(new) * MICRO_WIDE, i128::from(old))
                .filter(|factor| *factor > 0)
                .ok_or(AccountError::SplitFactorNotPositive),
            SplitSize::Ratio { .. } => Err(AccountError::SplitFactorNotPositive),
            SplitSize::Factor { factor } => Ok(factor),
        }
    }
}

/// One unit in micro-units, wide enough for a ratio or a price multiplied by it.
const MICRO_WIDE: i128 = 1_000_000;

/// `round(numerator / denominator)` on positive integers, halves up; `None` when the
/// result is no amount the application can hold.
fn rounded(numerator: i128, denominator: i128) -> Option<i64> {
    i64::try_from((2 * numerator + denominator) / (2 * denominator)).ok()
}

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

/// What recording a draft would store (TRX-062): the form shows the total.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, specta::Type)]
pub struct TransactionPreview {
    /// Unit price in the asset's currency.
    pub unit_price: i64,
    /// Total in account currency.
    pub total_amount: i64,
    /// The gain a new sale would realize (TDI-030), in account currency: its proceeds minus
    /// the cost, as of its date, of the quantity sold under the account's cost basis method
    /// (CBM-022). `None` for anything but a
    /// new sale (TDI-031); a sale that cannot be recorded is the draft's refusal instead.
    pub realized_pnl: Option<i64>,
}

/// The account and asset a user named by what they typed (CLI-011).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedTarget {
    /// The account's id.
    pub account_id: String,
    /// The account's name as stored.
    pub account_name: String,
    /// The account's currency.
    pub currency: String,
    /// The asset's id.
    pub asset_id: String,
    /// The asset's reference.
    pub asset_reference: String,
}

/// Case ignored for every letter, not only ASCII ("épargne" finds "Épargne").
fn same_words(stored: &str, typed: &str) -> bool {
    stored.to_lowercase() == typed.to_lowercase()
}

/// CLI-011 — the one account with this name.
fn match_account<'a>(accounts: &'a [Account], typed: &str) -> Result<&'a Account, NameLookupError> {
    let mut matches = accounts
        .iter()
        .filter(|account| same_words(&account.name, typed));
    let account = matches
        .next()
        .ok_or_else(|| NameLookupError::AccountNotFound {
            typed: typed.to_string(),
        })?;
    if matches.next().is_some() {
        return Err(NameLookupError::AccountAmbiguous {
            typed: typed.to_string(),
        });
    }
    Ok(account)
}

/// CLI-011 — whether `typed` names this asset: its name, its reference, its ISIN, or its
/// reference with the code of its exchange (`ASML@XAMS`).
fn names_asset(asset: &Asset, typed: &str) -> bool {
    same_words(&asset.name, typed)
        || same_words(&asset.reference, typed)
        || asset
            .isin
            .as_deref()
            .is_some_and(|isin| same_words(isin, typed))
        || typed.rsplit_once('@').is_some_and(|(reference, code)| {
            same_words(&asset.reference, reference)
                && asset
                    .exchange
                    .as_ref()
                    .is_some_and(|exchange| same_words(&exchange.code, code))
        })
}

/// CLI-011 — the one asset `typed` names, among assets that are not cash.
fn match_asset<'a>(assets: &'a [Asset], typed: &str) -> Result<&'a Asset, NameLookupError> {
    let mut matches = assets
        .iter()
        .filter(|asset| !asset.is_cash() && names_asset(asset, typed));
    let asset = matches
        .next()
        .ok_or_else(|| NameLookupError::AssetNotFound {
            typed: typed.to_string(),
        })?;
    if matches.next().is_some() {
        return Err(NameLookupError::AssetAmbiguous {
            typed: typed.to_string(),
        });
    }
    Ok(asset)
}

/// Single orchestrator for every operation that mutates a `Holding` through a `Transaction`:
/// opening balance, buy, sell, correct, cancel.
///
/// Injects `Arc<AccountService>` + `Arc<AssetService>` and shares them across all five methods.
/// `asset_service` gives `open_holding` and `sell_holding` their archived-asset guards (TRX-050,
/// SEL-037) and seeds the system Cash Asset before a cash-affecting operation (CSH-010).
pub struct HoldingTransactionUseCase {
    pub(super) account_service: Arc<dyn AccountServiceContract>,
    pub(super) asset_service: Arc<dyn AssetServiceContract>,
}

/// Why an asset a dividend or free shares name is refused (DIV-011, FSD-011).
enum HeldAsset {
    /// The account is not found, or the portfolio cannot be read.
    Refused(AccountError),
    /// No asset has this id.
    NotFound,
    /// The asset is the cash line.
    Cash,
    /// The account does not hold it today.
    NotHeld,
}

impl HoldingTransactionUseCase {
    /// Creates a new HoldingTransactionUseCase.
    pub fn new(
        account_service: Arc<dyn AccountServiceContract>,
        asset_service: Arc<dyn AssetServiceContract>,
    ) -> Self {
        Self {
            account_service,
            asset_service,
        }
    }

    /// Checks a transaction draft without writing anything (TRX-062): the first problem, or
    /// the unit price and total recording it would store.
    pub async fn validate_draft(
        &self,
        draft: TransactionDraft,
    ) -> Result<TransactionPreview, TransactionDraftError> {
        let missing = |value: &str| value.trim().is_empty();
        if missing(&draft.account_id) {
            return Err(TransactionDraftTask::AccountMissing.into());
        }
        if missing(&draft.asset_id) {
            return Err(TransactionDraftTask::AssetMissing.into());
        }
        if missing(&draft.date) {
            return Err(TransactionDraftTask::DateMissing.into());
        }
        let transaction_type = match draft.kind {
            DraftKind::Purchase => TransactionType::Purchase,
            DraftKind::Sell => TransactionType::Sell,
            // DIV-040 — a corrected dividend totals its amount at the exchange rate.
            DraftKind::Dividend => {
                let (unit_price, exchange_rate, fees) = match draft.entered {
                    EnteredAmount::UnitPrice {
                        unit_price,
                        exchange_rate,
                        fees,
                    } => (unit_price, exchange_rate, fees),
                    EnteredAmount::Total {
                        exchange_rate,
                        fees,
                        ..
                    } => (0, exchange_rate, fees),
                };
                // DIV-022A — what the correction would refuse, the draft reports.
                self.ensure_rate_for(&draft.account_id, &draft.asset_id, exchange_rate)
                    .await?;
                let total_amount = Account::preview_dividend_correction(
                    &draft.date,
                    draft.quantity,
                    unit_price,
                    exchange_rate,
                    fees,
                )?;
                return Ok(TransactionPreview {
                    unit_price,
                    total_amount,
                    realized_pnl: None,
                });
            }
        };
        // CSH-062 — recording would refuse the cash line; so does the draft.
        Account::ensure_tradable(&draft.asset_id)?;
        let (unit_price, total_amount) =
            Account::preview_trade(transaction_type, &draft.date, draft.quantity, draft.entered)?;
        let mut realized_pnl = None;
        if draft.kind == DraftKind::Sell && draft.correcting.is_none() {
            // SEL-012 / SEL-021 / SEL-032 — the account's own recording, in memory: refused
            // as recording refuses, and the gain it would realize (TDI-030).
            let (exchange_rate, fees, typed_total) = match draft.entered {
                EnteredAmount::UnitPrice {
                    exchange_rate,
                    fees,
                    ..
                } => (exchange_rate, fees, None),
                EnteredAmount::Total {
                    total,
                    exchange_rate,
                    fees,
                } => (exchange_rate, fees, Some(total)),
            };
            let recorded = self
                .account_service
                .preview_recording(
                    &draft.account_id,
                    RecordingOp::Sell(TradeOp {
                        asset_id: draft.asset_id.clone(),
                        date: draft.date.clone(),
                        quantity: draft.quantity,
                        unit_price,
                        exchange_rate,
                        fees,
                        total_amount: typed_total,
                        note: None,
                    }),
                )
                .await?;
            realized_pnl = recorded.transaction.realized_pnl;
        }
        Ok(TransactionPreview {
            unit_price,
            total_amount,
            realized_pnl,
        })
    }

    /// Whether the account holds the asset today: a quantity above zero. A closed position
    /// keeps its holding at zero, and is not held.
    async fn holds(&self, account_id: &str, asset_id: &str) -> Result<bool, AccountError> {
        Ok(self
            .account_service
            .get_holding_by_account_asset(account_id, asset_id)
            .await?
            .is_some_and(|holding| holding.is_active()))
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
        let position = if draft.correcting.is_some() {
            // SPL-063 — a correction is checked on its date and factor alone.
            Transaction::split(
                draft.account_id.clone(),
                draft.asset_id.clone(),
                draft.date.clone(),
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
                    .preview_split(&draft.account_id, &draft.asset_id, &draft.date, factor)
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

    /// Checks an opening balance draft without writing anything (TRX-066): the first
    /// problem, or what the user should know about a draft that can be recorded.
    pub fn validate_opening_balance_draft(
        &self,
        draft: &OpeningBalanceDraft,
    ) -> Result<OpeningBalancePreview, TransactionDraftError> {
        let missing = |value: &str| value.trim().is_empty();
        if missing(&draft.account_id) {
            return Err(TransactionDraftTask::AccountMissing.into());
        }
        if missing(&draft.asset_id) {
            return Err(TransactionDraftTask::AssetMissing.into());
        }
        if missing(&draft.date) {
            return Err(TransactionDraftTask::DateMissing.into());
        }
        let Some(total_cost) = draft.total_cost else {
            return Err(TransactionDraftTask::TotalCostMissing.into());
        };
        let notice = Account::preview_opening_balance(
            &draft.asset_id,
            &draft.date,
            draft.quantity,
            total_cost,
        )?;
        Ok(OpeningBalancePreview {
            zero_cost: notice.zero_cost,
        })
    }

    /// CLI-011 — the one account with this name and the one asset with this name or
    /// reference, case ignored for every letter; a Cash Asset is never matched (CSH-018,
    /// TRX-064). Nothing is written.
    pub async fn find_by_name(
        &self,
        account: &str,
        asset: &str,
    ) -> Result<NamedTarget, NameLookupError> {
        let accounts = self.account_service.accounts_in_use().await.map_err(|error| {
            tracing::error!(target: BACKEND, err = ?error, "find_by_name: account lookup failed");
            NameLookupError::DatabaseError
        })?;
        let assets = self
            .asset_service
            .get_non_cash_assets()
            .await
            .map_err(|error| {
                tracing::error!(target: BACKEND, err = ?error, "find_by_name: asset lookup failed");
                NameLookupError::DatabaseError
            })?;
        let account = match_account(&accounts, account)?;
        let asset = match_asset(&assets, asset)?;
        Ok(NamedTarget {
            account_id: account.id.clone(),
            account_name: account.name.clone(),
            currency: account.currency.clone(),
            asset_id: asset.id.clone(),
            asset_reference: asset.reference.clone(),
        })
    }

    /// CLI-011 — the one asset `typed` names, for a recording that names no account.
    pub async fn find_asset_by_name(&self, typed: &str) -> Result<Asset, NameLookupError> {
        let assets = self
            .asset_service
            .get_non_cash_assets()
            .await
            .map_err(|error| {
                tracing::error!(target: BACKEND, err = ?error, "find_asset_by_name: asset lookup failed");
                NameLookupError::DatabaseError
            })?;
        match_asset(&assets, typed).cloned()
    }

    /// CLI-011 — the one account with this name, for a recording that names no asset.
    pub async fn find_account_by_name(&self, typed: &str) -> Result<Account, NameLookupError> {
        let accounts = self.account_service.accounts_in_use().await.map_err(|error| {
            tracing::error!(target: BACKEND, err = ?error, "find_account_by_name: account lookup failed");
            NameLookupError::DatabaseError
        })?;
        match_account(&accounts, typed).cloned()
    }

    /// Seeds a holding from a known quantity and total cost (TRX-042).
    ///
    /// Cross-BC guard: rejects the request if the asset does not exist
    /// (TRX-056), is archived (TRX-050), or is a system Cash Asset (CSH-061).
    /// Delegates the account-side write to `AccountService::open_holding`.
    /// Returns the typed `OpenHoldingError` composite. Asset-side repo failures
    /// from `get_asset_by_id` are translated to `AccountError::DatabaseError`
    /// (matching the `ensure_cash_for` precedent) so the FE wire surface carries a
    /// single `{ code: "DatabaseError" }` shape rather than two indistinguishable arms.
    pub async fn open_holding(
        &self,
        account_id: &str,
        asset_id: String,
        date: String,
        quantity: i64,
        total_cost: i64,
    ) -> Result<Transaction, OpenHoldingError> {
        self.ensure_openable(account_id, &asset_id).await?;
        self.account_service
            .open_holding(account_id, asset_id, date, quantity, total_cost)
            .await
    }

    /// TRX-050 / TRX-056 / CSH-061 — the asset an opening balance seeds exists, is not
    /// archived and is not the cash line.
    async fn ensure_openable(
        &self,
        account_id: &str,
        asset_id: &str,
    ) -> Result<(), OpenHoldingError> {
        self.account_service.ensure_not_archived(account_id).await?;
        let asset = self
            .asset_service
            .get_asset_by_id(asset_id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, account_id = %account_id, asset_id = %asset_id, err = ?e, "open_holding: get_asset_by_id failed");
                AccountError::DatabaseError
            })?;
        match asset {
            None => Err(OpenHoldingTask::AssetNotFound.into()),
            Some(a) if a.is_archived => Err(OpenHoldingTask::ArchivedAsset.into()),
            // CSH-061 — Cash Assets cannot be seeded via OpeningBalance; user records
            // initial cash via `record_deposit` instead.
            Some(a) if a.class == AssetClass::Cash => {
                Err(OpenHoldingTask::OpeningBalanceOnCashAsset.into())
            }
            Some(_) => Ok(()),
        }
    }

    /// AGT-072 — what recording an opening balance would do, nothing written: the same
    /// checks, then the account's recording in memory.
    pub async fn preview_opening(
        &self,
        account_id: &str,
        asset_id: String,
        date: String,
        quantity: i64,
        total_cost: i64,
    ) -> Result<RecordingPreview, OpenHoldingError> {
        self.ensure_openable(account_id, &asset_id).await?;
        self.account_service
            .preview_opening(account_id, asset_id, date, quantity, total_cost)
            .await
    }

    /// AGT-072 — what recording a purchase would do, nothing written. The cash line it moves
    /// is not seeded: the account is not written.
    pub async fn preview_buy(
        &self,
        account_id: &str,
        trade: TradeOp,
    ) -> Result<RecordingPreview, AccountError> {
        self.ensure_account(account_id).await?;
        self.account_service
            .preview_recording(account_id, RecordingOp::Buy(trade))
            .await
    }

    /// AGT-072 — what recording a sale would do, nothing written, with the sale's checks.
    pub async fn preview_sell(
        &self,
        account_id: &str,
        trade: TradeOp,
    ) -> Result<RecordingPreview, AccountError> {
        self.ensure_sellable(account_id, &trade.asset_id).await?;
        self.ensure_account(account_id).await?;
        self.account_service
            .preview_recording(account_id, RecordingOp::Sell(trade))
            .await
    }

    /// AGT-072 — what recording a split would do, nothing written, with the split's checks.
    pub async fn preview_split_recording(
        &self,
        account_id: &str,
        asset_id: String,
        date: String,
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

    /// The account exists and is not archived, as `ensure_cash_for` requires it before seeding the cash line.
    async fn ensure_account(&self, account_id: &str) -> Result<(), AccountError> {
        self.account_service
            .get_by_id(account_id)
            .await?
            .ok_or_else(|| AccountError::AccountNotFound {
                account_id: account_id.to_string(),
            })?
            .ensure_not_archived()
    }

    /// Records a purchase of an asset into an account (TRX-027).
    /// Seeds the system Cash Asset for the account's currency (CSH-010) before delegating;
    /// the aggregate replays the cash holding inside `Account::buy_holding` (CSH-040 / CSH-041).
    #[allow(clippy::too_many_arguments)]
    pub async fn buy_holding(
        &self,
        account_id: &str,
        asset_id: String,
        date: String,
        quantity: i64,
        unit_price: i64,
        exchange_rate: i64,
        fees: i64,
        total_amount: Option<i64>,
        note: Option<String>,
    ) -> Result<Transaction, AccountError> {
        self.ensure_cash_for(account_id, "buy_holding").await?;
        self.account_service
            .buy_holding(
                account_id,
                asset_id,
                date,
                quantity,
                unit_price,
                exchange_rate,
                fees,
                total_amount,
                note,
            )
            .await
    }

    /// Records a sale of an asset from an account (SEL-012, SEL-021, SEL-023, SEL-024).
    /// Seeds the system Cash Asset (CSH-010); the aggregate lazy-creates the Cash Holding
    /// when this is the first cash-affecting transaction (CSH-050 / CSH-012).
    #[allow(clippy::too_many_arguments)]
    pub async fn sell_holding(
        &self,
        account_id: &str,
        asset_id: String,
        date: String,
        quantity: i64,
        unit_price: i64,
        exchange_rate: i64,
        fees: i64,
        total_amount: Option<i64>,
        note: Option<String>,
    ) -> Result<Transaction, AccountError> {
        self.ensure_sellable(account_id, &asset_id).await?;
        self.ensure_cash_for(account_id, "sell_holding").await?;
        self.account_service
            .sell_holding(
                account_id,
                asset_id,
                date,
                quantity,
                unit_price,
                exchange_rate,
                fees,
                total_amount,
                note,
            )
            .await
    }

    /// FRA-010 to FRA-023 — records a Fraction alone, in a group or naming its operation
    /// (FRA-013A); an archived asset is refused as a sale's is (SEL-037).
    pub async fn record_fraction(
        &self,
        account_id: &str,
        entry: FractionEntry,
    ) -> Result<Transaction, AccountError> {
        self.ensure_sellable(account_id, &entry.asset_id).await?;
        self.ensure_cash_for(account_id, "record_fraction").await?;
        self.account_service
            .record_fraction(account_id, entry)
            .await
    }

    /// FRA-013A — the operations a Fraction of `asset_id` recorded alone may name in the
    /// account, newest first.
    pub async fn fraction_operations(
        &self,
        account_id: &str,
        asset_id: &str,
    ) -> Result<Vec<Transaction>, AccountError> {
        self.account_service
            .fraction_operations(account_id, asset_id)
            .await
    }

    /// FRA-041 — removes every line of an account's operation group, in one write.
    pub async fn remove_operation_group(
        &self,
        account_id: &str,
        operation_group_id: &str,
    ) -> Result<(), AccountError> {
        self.account_service
            .remove_operation_group(account_id, operation_group_id)
            .await
    }

    /// TRX-024B — a quantity a surface sent as decimal text to correct `transaction_id`, as
    /// stored; a transaction that does not exist is refused by the correction, as it was.
    pub async fn stored_correction_quantity(
        &self,
        transaction_id: &str,
        text: &str,
    ) -> Result<i64, AccountError> {
        match self
            .account_service
            .get_transaction_by_id(transaction_id)
            .await?
        {
            Some(stored) => Ok(stored.stored_correction_quantity(text)?),
            None => Ok(stored_non_cash_quantity(text)?),
        }
    }

    /// Corrects an existing transaction and recalculates the affected holding (TRX-031).
    /// Seeds the system Cash Asset; the aggregate replay re-evaluates the cash holding for
    /// any cash-affecting tx (CSH-042 / CSH-051) and may raise InsufficientCash.
    #[allow(clippy::too_many_arguments)]
    pub async fn correct_transaction(
        &self,
        account_id: &str,
        transaction_id: &str,
        date: String,
        quantity: i64,
        unit_price: i64,
        exchange_rate: i64,
        fees: i64,
        total_amount: Option<i64>,
        note: Option<String>,
    ) -> Result<Transaction, AccountError> {
        self.account_service.ensure_not_archived(account_id).await?;
        self.ensure_corrected_dividend_rate(transaction_id, exchange_rate)
            .await?;
        self.ensure_cash_for(account_id, "correct_transaction")
            .await?;
        self.account_service
            .correct_transaction(
                account_id,
                transaction_id,
                date,
                quantity,
                unit_price,
                exchange_rate,
                fees,
                total_amount,
                note,
            )
            .await
    }

    /// Cancels a transaction and recalculates (or removes) the associated holding (TRX-034).
    /// The aggregate replay catches any chronologically-later violation (CSH-024 / CSH-051).
    pub async fn cancel_transaction(
        &self,
        account_id: &str,
        transaction_id: &str,
    ) -> Result<(), AccountError> {
        // ACC-061A — the account service refuses an archived account, which may be at either
        // end of the transfer removed.
        self.seed_cash_for(account_id, "cancel_transaction").await?;
        self.account_service
            .cancel_transaction(account_id, transaction_id)
            .await
    }

    /// Records a Deposit into an account (CSH-022).
    /// Seeds the system Cash Asset (CSH-010) before delegating; the aggregate
    /// lazy-creates the Cash Holding (CSH-012) and persists the Transaction.
    /// Returns a typed `AccountError`: in-account and cross-BC asset-seed
    /// failures both surface as `AccountError` (see `ensure_cash_for`).
    pub async fn record_deposit(
        &self,
        account_id: &str,
        date: String,
        amount: i64,
        note: Option<String>,
    ) -> Result<Transaction, AccountError> {
        self.ensure_cash_for(account_id, "record_deposit").await?;
        self.account_service
            .record_deposit(account_id, date, amount, note)
            .await
    }

    /// Records a Withdrawal from an account (CSH-032).
    /// Raises InsufficientCash (CSH-080) when the cash does not cover it on its date or
    /// leaves a later day short (CSH-031).
    pub async fn record_withdrawal(
        &self,
        account_id: &str,
        date: String,
        amount: i64,
        note: Option<String>,
    ) -> Result<Transaction, AccountError> {
        self.ensure_cash_for(account_id, "record_withdrawal")
            .await?;
        self.account_service
            .record_withdrawal(account_id, date, amount, note)
            .await
    }

    /// Records a cash Dividend attributed to the paying asset (DIV-023).
    ///
    /// Cross-BC guards (DIV-011): rejects if account is unknown, asset is unknown, asset
    /// was not held on the dividend's date or before it, or asset is a Cash Asset; and a rate
    /// other than one between the same currency (DIV-022A).
    /// Seeds the system Cash Asset (CSH-010) before delegating; the aggregate
    /// credits the Cash Holding by `total_amount = amount_micros × exchange_rate`
    /// (account currency), lazy-creating it if absent (CSH-012/CSH-050).
    /// The paying asset's holding quantity, average cost, and cost basis are
    /// unchanged (DIV-024). Does not create or modify any AssetPrice row (DIV-027).
    /// Returns `DividendError` — no `InsufficientCash` variant (credit-only).
    pub async fn record_dividend(
        &self,
        account_id: &str,
        asset_id: String,
        date: String,
        amount_micros: i64,
        exchange_rate: i64,
        note: Option<String>,
    ) -> Result<Transaction, DividendError> {
        let account = self
            .ensure_payable(account_id, &asset_id, &date, exchange_rate)
            .await?;

        // CSH-010 — ensure the system Cash Asset for the account's currency exists.
        ensure_cash_asset(&self.asset_service, &account.currency)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, account_id = %account_id, err = ?e, "record_dividend: ensure_cash_asset failed");
                AccountError::DatabaseError
            })?;

        // Delegate the credit + persistence to the account BC; its `AccountError`
        // surfaces on the dividend wire as `DividendError::Account`.
        self.account_service
            .record_dividend(
                account_id,
                asset_id,
                date,
                amount_micros,
                exchange_rate,
                note,
            )
            .await
            .map_err(DividendError::Account)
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
        date: String,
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
        date: String,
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
        date: String,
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
        date: String,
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

    /// Records a write-off of a held asset (WOF-010/020): the asset exists and is not
    /// archived here; the account, the Cash Asset, what is held on the date and the replay
    /// are the account BC's. Returns `WriteOffError`.
    pub async fn record_write_off(
        &self,
        account_id: &str,
        asset_id: String,
        date: String,
        quantity: i64,
        reason: WriteOffReason,
        note: Option<String>,
    ) -> Result<Transaction, WriteOffError> {
        self.ensure_writable_off(account_id, &asset_id, "record_write_off")
            .await?;
        self.account_service
            .record_write_off(account_id, asset_id, date, quantity, reason, note)
            .await
            .map_err(WriteOffError::Account)
    }

    /// Corrects a write-off's date, quantity, reason and note (WOF-030); seeds the system
    /// Cash Asset, as `correct_transaction` does, since the replay re-evaluates the cash
    /// holding; the account BC checks the corrected history again.
    pub async fn correct_write_off(
        &self,
        account_id: &str,
        transaction_id: &str,
        date: String,
        quantity: i64,
        reason: WriteOffReason,
        note: Option<String>,
    ) -> Result<Transaction, AccountError> {
        self.ensure_cash_for(account_id, "correct_write_off")
            .await?;
        self.account_service
            .correct_write_off(account_id, transaction_id, date, quantity, reason, note)
            .await
    }

    /// AGT-072 — what recording a write-off would do, nothing written, with its checks.
    pub async fn preview_write_off(
        &self,
        account_id: &str,
        asset_id: String,
        date: String,
        quantity: i64,
        reason: WriteOffReason,
        note: Option<String>,
    ) -> Result<RecordingPreview, WriteOffError> {
        self.ensure_writable_off(account_id, &asset_id, "preview_write_off")
            .await?;
        let op = RecordingOp::WriteOff {
            asset_id,
            date,
            quantity,
            reason,
            note,
        };
        self.account_service
            .preview_recording(account_id, op)
            .await
            .map_err(WriteOffError::Account)
    }

    /// WOF-010 — the account exists, the asset exists and is not archived.
    async fn ensure_writable_off(
        &self,
        account_id: &str,
        asset_id: &str,
        op: &str,
    ) -> Result<(), WriteOffError> {
        self.ensure_account(account_id).await?;
        let asset = self
            .asset_service
            .get_asset_by_id(asset_id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, account_id = %account_id, asset_id = %asset_id, op = %op, err = ?e, "ensure_writable_off: get_asset_by_id failed");
                AccountError::DatabaseError
            })?;
        match asset {
            None => Err(WriteOffTask::AssetNotFound.into()),
            Some(asset) if asset.is_archived => Err(WriteOffTask::ArchivedAsset.into()),
            Some(_) => Ok(()),
        }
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
        date: String,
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
        date: String,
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
        date: String,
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

    /// AGT-065D — a Fraction on its own as an AI agent's, checked as `record_fraction` is
    /// (SEL-037), its mark written with it (AGT-045, AGT-049).
    pub async fn record_fraction_by_agent(
        &self,
        account_id: &str,
        entry: FractionEntry,
        mark: &AgentRecording,
    ) -> Result<Transaction, AccountError> {
        self.ensure_sellable(account_id, &entry.asset_id).await?;
        self.ensure_cash_for(account_id, "record_fraction_by_agent")
            .await?;
        self.account_service
            .record_fraction_by_agent(account_id, entry, mark)
            .await
    }

    /// FRA-025A / AGT-072 — the Fraction recording `entry` alone would make, nothing written.
    pub async fn preview_fraction(
        &self,
        account_id: &str,
        entry: FractionEntry,
    ) -> Result<FractionView, AccountError> {
        self.ensure_sellable(account_id, &entry.asset_id).await?;
        self.ensure_cash_for(account_id, "preview_fraction").await?;
        self.account_service
            .preview_fraction(account_id, entry)
            .await
    }

    /// FRA-025 — the Fraction `record_split_with_fraction` would make, nothing written.
    pub async fn preview_split_with_fraction(
        &self,
        account_id: &str,
        asset_id: String,
        date: String,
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

    /// Records a one-off management fee entered either as a percentage of the holding or
    /// as the quantity the holding should hold after it — exactly one of the two
    /// (FEE-021/028). Refused on an unknown account or asset, one not held and a Cash Asset
    /// (FEE-011).
    pub async fn record_management_fee_entry(
        &self,
        account_id: &str,
        asset_id: String,
        date: String,
        percent_micros: Option<i64>,
        resulting_quantity_micros: Option<i64>,
        note: Option<String>,
    ) -> Result<Transaction, ManagementFeeError> {
        self.ensure_management_fee_target(account_id, &asset_id)
            .await?;
        self.account_service
            .record_management_fee_entry(
                account_id,
                asset_id,
                date,
                percent_micros,
                resulting_quantity_micros,
                note,
            )
            .await
            .map_err(ManagementFeeError::Account)
    }

    /// What a one-off management fee entered by its resulting quantity would remove
    /// (FEE-029); same guards and rejections as the recording, writes nothing.
    pub async fn preview_management_fee(
        &self,
        account_id: &str,
        asset_id: String,
        date: String,
        resulting_quantity_micros: i64,
    ) -> Result<ManagementFeeRemoval, ManagementFeeError> {
        self.ensure_management_fee_target(account_id, &asset_id)
            .await?;
        self.account_service
            .preview_management_fee(account_id, &asset_id, &date, resulting_quantity_micros)
            .await
            .map_err(ManagementFeeError::Account)
    }

    /// FEE-012 — the account exists, the asset exists and is not a Cash Asset, and the
    /// asset is currently held (quantity > 0).
    async fn ensure_management_fee_target(
        &self,
        account_id: &str,
        asset_id: &str,
    ) -> Result<(), ManagementFeeError> {
        self.account_service
            .get_by_id(account_id)
            .await?
            .ok_or_else(|| AccountError::AccountNotFound {
                account_id: account_id.to_string(),
            })?
            .ensure_not_archived()?;

        let asset = self
            .asset_service
            .get_asset_by_id(asset_id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, account_id = %account_id, asset_id = %asset_id, err = ?e, "management fee: get_asset_by_id failed");
                AccountError::DatabaseError
            })?;
        match asset {
            None => return Err(ManagementFeeTask::AssetNotFound.into()),
            Some(a) if a.class == AssetClass::Cash => {
                return Err(ManagementFeeTask::ManagementFeeOnCashAsset.into())
            }
            Some(_) => {}
        }

        if self.holds(account_id, asset_id).await? {
            Ok(())
        } else {
            Err(ManagementFeeTask::AssetNotHeld.into())
        }
    }

    /// Records an Interest credit on a held asset or the account's cash line
    /// (INT-011/023).
    ///
    /// Cross-BC guards (INT-011/012): rejects if the account is unknown or the
    /// asset is unknown. A Cash-class asset is always a valid target — the
    /// eligibility and held checks are skipped for it (INT-023, the cash line
    /// is interest-bearing); a non-cash asset must be `interest_bearing`
    /// (INT-012) and currently held (quantity > 0).
    /// The credit has no external cash leg (no `ensure_cash_asset` — the cash
    /// line only exists once a deposit created it) and never touches an
    /// `AssetPrice` row. Returns `InterestError`.
    pub async fn record_interest(
        &self,
        account_id: &str,
        asset_id: String,
        date: String,
        percent_micros: Option<i64>,
        quantity_micros: Option<i64>,
        note: Option<String>,
    ) -> Result<Transaction, InterestError> {
        self.account_service.ensure_not_archived(account_id).await?;
        // INT-011 — account must exist (checked before any asset work).
        self.account_service
            .get_by_id(account_id)
            .await?
            .ok_or_else(|| AccountError::AccountNotFound {
                account_id: account_id.to_string(),
            })?;

        // INT-011 — asset must exist.
        let asset = self
            .asset_service
            .get_asset_by_id(&asset_id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, account_id = %account_id, asset_id = %asset_id, err = ?e, "record_interest: get_asset_by_id failed");
                AccountError::DatabaseError
            })?;
        let asset = match asset {
            None => return Err(InterestTask::AssetNotFound.into()),
            Some(a) => a,
        };

        // INT-012 — a non-cash asset must be interest-bearing;
        // INT-011 — a non-cash asset must be currently held (quantity > 0);
        // INT-023 — the account's Cash Asset is always a valid target, so both
        // checks are skipped for a Cash-class asset.
        if asset.class != AssetClass::Cash {
            if !asset.interest_bearing {
                return Err(InterestTask::InterestNotEligible.into());
            }
            if !self.holds(account_id, &asset_id).await? {
                return Err(InterestTask::AssetNotHeld.into());
            }
        }

        // Delegate to the account BC; its `AccountError` surfaces on the
        // interest wire as `InterestError::Account`.
        self.account_service
            .record_interest(
                account_id,
                asset_id,
                date,
                percent_micros,
                quantity_micros,
                note,
            )
            .await
            .map_err(InterestError::Account)
    }

    /// DIV-011 — the account exists, the paying asset exists, is not the cash line and was
    /// held on the dividend's date or before it. DIV-022A — within one currency, the rate is
    /// one. The account is returned.
    async fn ensure_payable(
        &self,
        account_id: &str,
        asset_id: &str,
        date: &str,
        exchange_rate: i64,
    ) -> Result<crate::context::account::Account, DividendError> {
        self.account_service.ensure_not_archived(account_id).await?;
        let (account, asset_currency) = self
            .ensure_held_asset(account_id, asset_id, Some(date))
            .await
            .map_err(|refused| -> DividendError {
                match refused {
                    HeldAsset::Refused(error) => error.into(),
                    HeldAsset::NotFound => DividendTask::AssetNotFound.into(),
                    HeldAsset::Cash => DividendTask::DividendOnCashAsset.into(),
                    HeldAsset::NotHeld => DividendTask::AssetNotHeld.into(),
                }
            })?;
        account.ensure_dividend_rate(&asset_currency, exchange_rate)?;
        Ok(account)
    }

    /// DIV-022A — a corrected dividend's rate, checked against its asset's and its account's
    /// currencies. A transaction that is not a dividend is not this check's.
    pub(super) async fn ensure_corrected_dividend_rate(
        &self,
        transaction_id: &str,
        exchange_rate: i64,
    ) -> Result<(), AccountError> {
        let Some(stored) = self
            .account_service
            .get_transaction_by_id(transaction_id)
            .await?
        else {
            return Ok(());
        };
        if stored.transaction_type != TransactionType::Dividend {
            return Ok(());
        }
        self.ensure_rate_for(&stored.account_id, &stored.asset_id, exchange_rate)
            .await
    }

    /// DIV-022A — `exchange_rate` checked for a dividend of `asset_id` in `account_id`. An
    /// account or an asset that is not there is not this check's to refuse.
    async fn ensure_rate_for(
        &self,
        account_id: &str,
        asset_id: &str,
        exchange_rate: i64,
    ) -> Result<(), AccountError> {
        let account = self.account_service.get_by_id(account_id).await?;
        let asset = self
            .asset_service
            .get_asset_by_id(asset_id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, account_id = %account_id, asset_id = %asset_id, err = ?e, "dividend rate: get_asset_by_id failed");
                AccountError::DatabaseError
            })?;
        match (account, asset) {
            (Some(account), Some(asset)) => {
                account.ensure_dividend_rate(&asset.currency, exchange_rate)
            }
            _ => Ok(()),
        }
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
        self.ensure_held_asset(account_id, asset_id, None)
            .await
            .map(|_| ())
            .map_err(|refused| match refused {
                HeldAsset::Refused(error) => error.into(),
                HeldAsset::NotFound => FreeSharesTask::AssetNotFound.into(),
                HeldAsset::Cash => FreeSharesTask::FreeSharesOnCashAsset.into(),
                HeldAsset::NotHeld => FreeSharesTask::AssetNotHeld.into(),
            })
    }

    /// DIV-011 / FSD-011 — what a dividend and free shares both check: the account exists,
    /// the asset exists, is not the cash line and is held — on `held_on` or before it when
    /// given (a dividend's date), today otherwise. The account and the asset's currency are
    /// returned.
    async fn ensure_held_asset(
        &self,
        account_id: &str,
        asset_id: &str,
        held_on: Option<&str>,
    ) -> Result<(crate::context::account::Account, String), HeldAsset> {
        let account = self
            .account_service
            .get_by_id(account_id)
            .await
            .map_err(HeldAsset::Refused)?
            .ok_or_else(|| {
                HeldAsset::Refused(AccountError::AccountNotFound {
                    account_id: account_id.to_string(),
                })
            })?;
        let asset = self
            .asset_service
            .get_asset_by_id(asset_id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, account_id = %account_id, asset_id = %asset_id, err = ?e, "held asset: get_asset_by_id failed");
                HeldAsset::Refused(AccountError::DatabaseError)
            })?;
        let asset_currency = match asset {
            None => return Err(HeldAsset::NotFound),
            Some(a) if a.class == AssetClass::Cash => return Err(HeldAsset::Cash),
            Some(a) => a.currency,
        };
        let held = match held_on {
            Some(date) => self.held_on(account_id, asset_id, date).await,
            None => self.holds(account_id, asset_id).await,
        };
        if !held.map_err(HeldAsset::Refused)? {
            return Err(HeldAsset::NotHeld);
        }
        Ok((account, asset_currency))
    }

    /// DIV-011 — whether the account held the asset on `date` or before it: a dividend is
    /// paid after the date that gave the right to it, so a position sold since still
    /// receives it. A date that does not read is left to the recorder, which refuses it as
    /// such (TRX-020).
    async fn held_on(
        &self,
        account_id: &str,
        asset_id: &str,
        date: &str,
    ) -> Result<bool, AccountError> {
        match self
            .account_service
            .held_on_or_before(account_id, asset_id, date)
            .await
        {
            Err(AccountError::InvalidDate) => Ok(true),
            held => held,
        }
    }

    /// AGT-072 — what recording a deposit or a withdrawal would do, nothing written: the
    /// account must exist, as `ensure_cash_for` requires before seeding the cash line.
    pub async fn preview_cash(
        &self,
        account_id: &str,
        op: RecordingOp,
    ) -> Result<RecordingPreview, AccountError> {
        self.ensure_account(account_id).await?;
        self.account_service.preview_recording(account_id, op).await
    }

    /// AGT-072 — what recording a dividend would do, nothing written, with its checks.
    pub async fn preview_dividend(
        &self,
        account_id: &str,
        asset_id: String,
        date: String,
        amount: i64,
        exchange_rate: i64,
        note: Option<String>,
    ) -> Result<RecordingPreview, DividendError> {
        self.ensure_payable(account_id, &asset_id, &date, exchange_rate)
            .await?;
        let op = RecordingOp::Dividend {
            asset_id,
            date,
            amount,
            exchange_rate,
            note,
        };
        self.account_service
            .preview_recording(account_id, op)
            .await
            .map_err(DividendError::Account)
    }

    /// AGT-072 — what recording free shares would do, nothing written, with their checks.
    pub async fn preview_free_shares(
        &self,
        account_id: &str,
        asset_id: String,
        date: String,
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

    /// SEL-037 — an archived asset is not sold: it is unarchived first (AST-018). An asset
    /// that does not exist is left to the recording's own refusal.
    async fn ensure_sellable(&self, account_id: &str, asset_id: &str) -> Result<(), AccountError> {
        self.account_service.ensure_not_archived(account_id).await?;
        let asset = self
            .asset_service
            .get_asset_by_id(asset_id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, account_id = %account_id, asset_id = %asset_id, err = ?e, "sell_holding: get_asset_by_id failed");
                AccountError::DatabaseError
            })?;
        if asset.is_some_and(|asset| asset.is_archived) {
            return Err(AccountError::ArchivedAssetSell);
        }
        Ok(())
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

    /// Loads the account, then ensures the system Cash Asset for its currency
    /// exists (CSH-010, CSH-011, CSH-017). Idempotent: safe to call on every
    /// cash-affecting command. Returns a typed `AccountError` so
    /// callers can propagate via `?` and stay typed end-to-end.
    ///
    /// Both error sources surface as `AccountError`:
    /// - **In-account failures**: `AccountNotFound { account_id }` when the row
    ///   is missing, `DatabaseError` when the account-repo call fails.
    /// - **Cross-BC asset-side failure** (`ensure_cash_asset` failure):
    ///   surfaced as `DatabaseError` after `tracing::error!` preserves the
    ///   asset-side diagnostic chain server-side.
    pub(super) async fn ensure_cash_for(
        &self,
        account_id: &str,
        op: &str,
    ) -> Result<(), AccountError> {
        self.ensure_account(account_id).await?;
        self.seed_cash_for(account_id, op).await
    }

    /// `ensure_cash_for`, an archived account included.
    async fn seed_cash_for(&self, account_id: &str, op: &str) -> Result<(), AccountError> {
        let account = self
            .account_service
            .get_by_id(account_id)
            .await?
            .ok_or_else(|| AccountError::AccountNotFound {
                account_id: account_id.to_string(),
            })?;
        ensure_cash_asset(&self.asset_service, &account.currency)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, account_id = %account_id, op = %op, err = ?e, "ensure_cash_for: ensure_cash_asset failed");
                AccountError::DatabaseError
            })
    }
}

#[cfg(test)]
#[path = "orchestrator_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "orchestrator_draft_tests.rs"]
mod draft_tests;

#[cfg(test)]
#[path = "orchestrator_name_lookup_tests.rs"]
mod name_lookup_tests;
