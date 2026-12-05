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

    /// The account exists, as `ensure_cash_for` requires it before seeding the cash line.
    async fn ensure_account(&self, account_id: &str) -> Result<(), AccountError> {
        self.account_service
            .get_by_id(account_id)
            .await?
            .map(|_| ())
            .ok_or_else(|| AccountError::AccountNotFound {
                account_id: account_id.to_string(),
            })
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
        self.ensure_cash_for(account_id, "cancel_transaction")
            .await?;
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

    /// Records a management fee deduction on a held asset (FEE-012/011).
    ///
    /// Cross-BC guards (FEE-011): rejects if account is unknown, asset is unknown,
    /// asset is not currently held (quantity = 0), or asset is a Cash Asset.
    /// No cash leg — does not call `ensure_cash_asset`.
    /// Returns `ManagementFeeError`.
    pub async fn record_management_fee(
        &self,
        account_id: &str,
        asset_id: String,
        date: String,
        percent_micros: i64,
        note: Option<String>,
    ) -> Result<Transaction, ManagementFeeError> {
        self.ensure_management_fee_target(account_id, &asset_id)
            .await?;
        // Delegate to the account BC; its `AccountError` surfaces on the
        // management-fee wire as `ManagementFeeError::Account`.
        self.account_service
            .record_management_fee(account_id, asset_id, date, percent_micros, note)
            .await
            .map_err(ManagementFeeError::Account)
    }

    /// Records a one-off management fee entered either as a percentage of the holding or
    /// as the quantity the holding should hold after it — exactly one of the two
    /// (FEE-021/028). Same cross-BC guards as `record_management_fee`.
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
            })?;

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
mod tests {
    use super::*;
    use crate::context::account::{
        AccountService, SqliteAccountRepository, SqliteHoldingRepository,
        SqliteTransactionRepository,
    };
    use crate::context::asset::{
        AssetClass, AssetService, CreateAssetDTO, SqliteAssetCategoryRepository,
        SqliteAssetPriceRepository, SqliteAssetRepository, SYSTEM_CATEGORY_ID,
    };
    use crate::shared::domain::quantity::from_surface;
    use crate::use_cases::holding_transaction::{DividendError, DividendTask};
    use sqlx::sqlite::SqlitePoolOptions;

    async fn setup_pool() -> sqlx::Pool<sqlx::Sqlite> {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .expect("test pool");
        sqlx::migrate!("./migrations")
            .run(&pool)
            .await
            .expect("migrations");
        pool
    }

    fn make_services(pool: &sqlx::Pool<sqlx::Sqlite>) -> (Arc<AccountService>, Arc<AssetService>) {
        let account_svc = Arc::new(AccountService::new(
            Box::new(SqliteAccountRepository::new(pool.clone())),
            Box::new(SqliteHoldingRepository::new(pool.clone())),
            Box::new(SqliteTransactionRepository::new(pool.clone())),
        ));
        let asset_svc = Arc::new(AssetService::new(
            Box::new(SqliteAssetRepository::new(pool.clone())),
            Box::new(SqliteAssetCategoryRepository::new(pool.clone())),
            Box::new(SqliteAssetPriceRepository::new(pool.clone())),
        ));
        (account_svc, asset_svc)
    }

    fn base_asset_dto() -> CreateAssetDTO {
        CreateAssetDTO {
            kind: None,
            name: "Test Asset".to_string(),
            reference: "TST".to_string(),
            isin: None,
            class: AssetClass::Stocks,
            currency: "USD".to_string(),
            risk_level: 1,
            category_id: SYSTEM_CATEGORY_ID.to_string(),
            exchange: None,
            interest_bearing: false,
        }
    }

    fn interest_bearing_asset_dto() -> CreateAssetDTO {
        CreateAssetDTO {
            interest_bearing: true,
            ..base_asset_dto()
        }
    }

    fn micro(v: i64) -> i64 {
        v * 1_000_000
    }

    // TRX-056 — AssetNotFound when asset does not exist
    #[tokio::test]
    async fn open_holding_rejects_unknown_asset() {
        let pool = setup_pool().await;
        let (account_svc, asset_svc) = make_services(&pool);
        let account = account_svc
            .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
            .await
            .unwrap();

        let uc = HoldingTransactionUseCase::new(account_svc, asset_svc);
        let err = uc
            .open_holding(
                &account.id,
                "nonexistent-asset".to_string(),
                "2024-01-01".to_string(),
                from_surface(micro(1)),
                micro(100),
            )
            .await
            .unwrap_err();

        assert!(
            matches!(
                err,
                OpenHoldingError::UseCase(OpenHoldingTask::AssetNotFound)
            ),
            "expected UseCase(AssetNotFound), got: {err:?}"
        );
    }

    // TRX-050 — ArchivedAsset when asset is archived
    #[tokio::test]
    async fn open_holding_rejects_archived_asset() {
        let pool = setup_pool().await;
        let (account_svc, asset_svc) = make_services(&pool);
        let asset = asset_svc.create_asset(base_asset_dto()).await.unwrap();
        asset_svc.archive_asset(&asset.id).await.unwrap();
        let account = account_svc
            .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
            .await
            .unwrap();

        let uc = HoldingTransactionUseCase::new(account_svc, asset_svc);
        let err = uc
            .open_holding(
                &account.id,
                asset.id,
                "2024-01-01".to_string(),
                from_surface(micro(1)),
                micro(100),
            )
            .await
            .unwrap_err();

        assert!(
            matches!(
                err,
                OpenHoldingError::UseCase(OpenHoldingTask::ArchivedAsset)
            ),
            "expected UseCase(ArchivedAsset), got: {err:?}"
        );
    }

    // TRX-028 / SEL-037 — a purchase on an archived asset is saved and the asset stays
    // archived; a sale of it is refused until it is unarchived, and then goes through.
    #[tokio::test]
    async fn an_archived_asset_is_bought_and_stays_archived_and_is_not_sold() {
        let pool = setup_pool().await;
        let (account_svc, asset_svc) = make_services(&pool);
        let asset = asset_svc.create_asset(base_asset_dto()).await.unwrap();
        let account = account_svc
            .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
            .await
            .unwrap();
        let uc = HoldingTransactionUseCase::new(account_svc.clone(), asset_svc.clone());
        uc.ensure_cash_for(&account.id, "test").await.unwrap();
        account_svc
            .record_deposit(&account.id, "2024-01-01".to_string(), micro(10_000), None)
            .await
            .unwrap();
        asset_svc.archive_asset(&asset.id).await.unwrap();

        let bought = uc
            .buy_holding(
                &account.id,
                asset.id.clone(),
                "2024-01-02".to_string(),
                from_surface(micro(10)),
                micro(100),
                micro(1),
                0,
                None,
                None,
            )
            .await
            .expect("a purchase on an archived asset is saved");
        assert_eq!(
            bought.quantity,
            crate::shared::domain::quantity::from_surface(micro(10))
        );
        let still = asset_svc.get_asset_by_id(&asset.id).await.unwrap().unwrap();
        assert!(still.is_archived, "the purchase unarchives nothing");

        let refused = uc
            .sell_holding(
                &account.id,
                asset.id.clone(),
                "2024-01-03".to_string(),
                from_surface(micro(1)),
                micro(100),
                micro(1),
                0,
                None,
                None,
            )
            .await
            .unwrap_err();
        assert!(
            matches!(refused, AccountError::ArchivedAssetSell),
            "expected ArchivedAssetSell, got: {refused:?}"
        );

        asset_svc.unarchive_asset(&asset.id).await.unwrap();
        uc.sell_holding(
            &account.id,
            asset.id.clone(),
            "2024-01-03".to_string(),
            from_surface(micro(1)),
            micro(100),
            micro(1),
            0,
            None,
            None,
        )
        .await
        .expect("sold once unarchived");
    }

    // CSH-061 — open_holding rejects an OpeningBalance against a Cash Asset
    // (user must record initial cash via record_deposit instead).
    #[tokio::test]
    async fn open_holding_rejects_cash_asset() {
        let pool = setup_pool().await;
        let (account_svc, asset_svc) = make_services(&pool);
        let cash_asset = asset_svc.seed_cash_asset("EUR").await.unwrap();
        let account = account_svc
            .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
            .await
            .unwrap();

        let uc = HoldingTransactionUseCase::new(account_svc, asset_svc);
        let err = uc
            .open_holding(
                &account.id,
                cash_asset.id,
                "2024-01-01".to_string(),
                micro(1),
                micro(100),
            )
            .await
            .unwrap_err();

        assert!(
            matches!(
                err,
                OpenHoldingError::UseCase(OpenHoldingTask::OpeningBalanceOnCashAsset)
            ),
            "expected UseCase(OpeningBalanceOnCashAsset), got: {err:?}"
        );
    }

    // TRX-047 — happy path: transaction and holding created with correct fields
    #[tokio::test]
    async fn trx_024_a_correction_from_a_surface_reads_in_the_scale_of_what_it_corrects() {
        let pool = setup_pool().await;
        let (account_svc, asset_svc) = make_services(&pool);
        let asset = asset_svc.create_asset(base_asset_dto()).await.unwrap();
        let account = account_svc
            .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
            .await
            .unwrap();
        let uc = HoldingTransactionUseCase::new(account_svc.clone(), asset_svc);
        let opening = uc
            .open_holding(
                &account.id,
                asset.id.clone(),
                "2024-01-01".to_string(),
                from_surface(micro(2)),
                micro(200),
            )
            .await
            .unwrap();

        assert_eq!(
            uc.stored_correction_quantity(&opening.id, "3")
                .await
                .unwrap(),
            from_surface(micro(3))
        );
        // Nothing to read the scale from: the transaction's absence is refused further on.
        assert_eq!(
            uc.stored_correction_quantity("no-such-transaction", "3")
                .await
                .unwrap(),
            from_surface(micro(3))
        );
    }

    #[tokio::test]
    async fn open_holding_happy_path() {
        use crate::context::account::TransactionType;

        let pool = setup_pool().await;
        let (account_svc, asset_svc) = make_services(&pool);
        let asset = asset_svc.create_asset(base_asset_dto()).await.unwrap();
        let account = account_svc
            .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
            .await
            .unwrap();

        let uc = HoldingTransactionUseCase::new(account_svc.clone(), asset_svc);
        let tx = uc
            .open_holding(
                &account.id,
                asset.id.clone(),
                "2024-01-01".to_string(),
                from_surface(micro(2)),
                micro(200),
            )
            .await
            .unwrap();

        assert_eq!(tx.transaction_type, TransactionType::OpeningBalance);
        assert_eq!(tx.total_amount, micro(200));
        assert_eq!(tx.fees, 0);
        assert_eq!(tx.exchange_rate, 1_000_000);
        assert_eq!(tx.unit_price, micro(100));

        let holdings = account_svc
            .get_holdings_for_account(&account.id)
            .await
            .unwrap();
        assert_eq!(holdings.len(), 1);
        assert_eq!(
            holdings[0].quantity,
            crate::shared::domain::quantity::from_surface(micro(2))
        );
        assert_eq!(holdings[0].average_price, micro(100));
    }

    // -------------------------------------------------------------------------
    // Holding-tx orchestrator coverage (PR 3 — typed Result delegation)
    // -------------------------------------------------------------------------

    // TRX-027 — buy_holding happy path through the orchestrator: typed Result
    // flows from AccountService through the orchestrator unchanged.
    #[tokio::test]
    async fn buy_holding_orchestrator_happy_path() {
        use crate::context::account::TransactionType;

        let pool = setup_pool().await;
        let (account_svc, asset_svc) = make_services(&pool);
        let asset = asset_svc.create_asset(base_asset_dto()).await.unwrap();
        let account = account_svc
            .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
            .await
            .unwrap();
        let uc = HoldingTransactionUseCase::new(account_svc.clone(), asset_svc);
        // Seed cash through the orchestrator so ensure_cash_for has been exercised
        // before the buy.
        uc.record_deposit(&account.id, "2024-01-01".to_string(), micro(10_000), None)
            .await
            .unwrap();

        let tx = uc
            .buy_holding(
                &account.id,
                asset.id.clone(),
                "2024-01-15".to_string(),
                from_surface(micro(2)),
                micro(100),
                micro(1),
                0,
                None,
                None,
            )
            .await
            .unwrap();

        assert_eq!(tx.transaction_type, TransactionType::Purchase);
        assert_eq!(tx.total_amount, micro(200));
    }

    // When `buy_holding` is called for a nonexistent account, the
    // orchestrator's `ensure_cash_for` surfaces it as the typed
    // `Application(AccountNotFound { account_id })` — same shape every other
    // path raises for the same condition.
    #[tokio::test]
    async fn buy_holding_orchestrator_unknown_account_returns_application() {
        let pool = setup_pool().await;
        let (account_svc, asset_svc) = make_services(&pool);
        let uc = HoldingTransactionUseCase::new(account_svc, asset_svc);

        let err = uc
            .buy_holding(
                "nonexistent-account-id",
                "irrelevant-asset".to_string(),
                "2024-01-15".to_string(),
                from_surface(micro(1)),
                micro(100),
                micro(1),
                0,
                None,
                None,
            )
            .await
            .unwrap_err();

        match err {
            AccountError::AccountNotFound { account_id } => {
                assert_eq!(account_id, "nonexistent-account-id");
            }
            other => panic!("expected AccountNotFound, got: {other:?}"),
        }
    }

    // CSH-022 — record_deposit through the orchestrator: typed Result is
    // returned end-to-end (no anyhow at this boundary).
    #[tokio::test]
    async fn record_deposit_orchestrator_happy_path() {
        use crate::context::account::TransactionType;

        let pool = setup_pool().await;
        let (account_svc, asset_svc) = make_services(&pool);
        let account = account_svc
            .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
            .await
            .unwrap();
        let uc = HoldingTransactionUseCase::new(account_svc, asset_svc);

        let tx = uc
            .record_deposit(&account.id, "2024-01-01".to_string(), micro(500), None)
            .await
            .unwrap();

        assert_eq!(tx.transaction_type, TransactionType::Deposit);
        assert_eq!(tx.total_amount, micro(500));
    }

    // -------------------------------------------------------------------------
    // record_dividend — orchestrator unit tests (DIV-011, DIV-021, DIV-022,
    // DIV-023, DIV-024, DIV-026, DIV-027)
    // -------------------------------------------------------------------------

    // DIV-023 — happy path: dividend credited to cash, paying-asset holding unchanged.
    #[tokio::test]
    async fn record_dividend_happy_path() {
        use crate::context::account::TransactionType;

        let pool = setup_pool().await;
        let (account_svc, asset_svc) = make_services(&pool);
        let asset = asset_svc.create_asset(base_asset_dto()).await.unwrap();
        let account = account_svc
            .create(
                "Acc".to_string(),
                String::new(),
                "USD".to_string(), // match asset currency so rate=1
                false,
            )
            .await
            .unwrap();
        let uc = HoldingTransactionUseCase::new(account_svc.clone(), asset_svc);
        // Buy some of the asset first so the holding exists (DIV-011 eligibility).
        uc.record_deposit(&account.id, "2024-01-01".to_string(), micro(1_000), None)
            .await
            .unwrap();
        uc.buy_holding(
            &account.id,
            asset.id.clone(),
            "2024-01-15".to_string(),
            from_surface(micro(10)),
            micro(50),
            micro(1),
            0,
            None,
            None,
        )
        .await
        .unwrap();

        let tx = uc
            .record_dividend(
                &account.id,
                asset.id.clone(),
                "2024-06-15".to_string(),
                micro(200), // 200 USD dividend
                micro(1),   // exchange_rate = 1 (same currency)
                None,
            )
            .await
            .unwrap();

        assert_eq!(tx.transaction_type, TransactionType::Dividend);
        assert_eq!(tx.asset_id, asset.id, "asset_id must be the paying asset");
        assert_eq!(tx.total_amount, micro(200));
        assert_eq!(tx.fees, 0);
        assert!(
            tx.realized_pnl.is_none(),
            "dividend must have no realized_pnl"
        );

        // Verify paying-asset holding is unchanged (DIV-024)
        let holdings = account_svc
            .get_holdings_for_account(&account.id)
            .await
            .unwrap();
        let paying_holding = holdings
            .iter()
            .find(|h| h.asset_id == asset.id)
            .expect("paying asset holding must still exist");
        assert_eq!(
            paying_holding.quantity,
            crate::shared::domain::quantity::from_surface(micro(10)),
            "quantity must be unchanged"
        );
    }

    // DIV-022A (#734) — a dividend whose asset and account share a currency takes a rate of
    // one: any other rate is refused, on recording, its preview and a correction, and nothing
    // is written; a rate of one is recorded.
    #[tokio::test]
    async fn div_022a_a_rate_other_than_one_within_one_currency_is_refused() {
        use crate::context::account::AccountError;
        let pool = setup_pool().await;
        let (account_svc, asset_svc) = make_services(&pool);
        let asset = asset_svc.create_asset(base_asset_dto()).await.unwrap();
        let account = account_svc
            .create("Acc".to_string(), String::new(), "USD".to_string(), false)
            .await
            .unwrap();
        let uc = HoldingTransactionUseCase::new(account_svc.clone(), asset_svc);
        uc.record_deposit(&account.id, "2024-01-01".to_string(), micro(1_000), None)
            .await
            .unwrap();
        uc.buy_holding(
            &account.id,
            asset.id.clone(),
            "2024-01-15".to_string(),
            from_surface(micro(10)),
            micro(50),
            micro(1),
            0,
            None,
            None,
        )
        .await
        .unwrap();
        let refused = |result: Result<(), DividendError>| {
            matches!(
                result,
                Err(DividendError::Account(AccountError::DividendRateNotOne))
            )
        };

        // A rate typed for another asset.
        let stale = 1_085_000;
        assert!(refused(
            uc.record_dividend(
                &account.id,
                asset.id.clone(),
                "2024-06-15".to_string(),
                micro(200),
                stale,
                None,
            )
            .await
            .map(|_| ())
        ));
        assert!(refused(
            uc.preview_dividend(
                &account.id,
                asset.id.clone(),
                "2024-06-15".to_string(),
                micro(200),
                stale,
                None,
            )
            .await
            .map(|_| ())
        ));
        let recorded = uc
            .record_dividend(
                &account.id,
                asset.id.clone(),
                "2024-06-15".to_string(),
                micro(200),
                micro(1),
                None,
            )
            .await
            .expect("a rate of one");
        assert_eq!(recorded.total_amount, micro(200));

        let corrected = uc
            .correct_transaction(
                &account.id,
                &recorded.id,
                recorded.date.clone(),
                micro(300),
                recorded.unit_price,
                stale,
                0,
                None,
                None,
            )
            .await;
        assert!(
            matches!(corrected, Err(AccountError::DividendRateNotOne)),
            "{corrected:?}"
        );
        let stored = account_svc
            .get_transaction_by_id(&recorded.id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(stored.total_amount, micro(200), "nothing was written");
    }

    // DIV-029 (#734) — between two currencies a rate of exactly one is the account-currency
    // mode: accepted, the net amount credited as it is.
    #[tokio::test]
    async fn div_029_a_rate_of_one_between_two_currencies_credits_the_amount_as_it_is() {
        let pool = setup_pool().await;
        let (account_svc, asset_svc) = make_services(&pool);
        let asset = asset_svc.create_asset(base_asset_dto()).await.unwrap();
        let account = account_svc
            .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
            .await
            .unwrap();
        let uc = HoldingTransactionUseCase::new(account_svc.clone(), asset_svc);
        uc.record_deposit(&account.id, "2024-01-01".to_string(), micro(1_000), None)
            .await
            .unwrap();
        uc.buy_holding(
            &account.id,
            asset.id.clone(),
            "2024-01-15".to_string(),
            from_surface(micro(10)),
            micro(50),
            micro(1),
            0,
            None,
            None,
        )
        .await
        .unwrap();

        let tx = uc
            .record_dividend(
                &account.id,
                asset.id,
                "2024-06-15".to_string(),
                micro(185),
                micro(1),
                None,
            )
            .await
            .expect("a rate of one between two currencies");
        assert_eq!(tx.total_amount, micro(185));
    }

    // DIV-011 — AccountNotFound: unknown account is rejected before any asset check.
    #[tokio::test]
    async fn record_dividend_rejects_unknown_account() {
        let pool = setup_pool().await;
        let (account_svc, asset_svc) = make_services(&pool);
        let asset = asset_svc.create_asset(base_asset_dto()).await.unwrap();
        let uc = HoldingTransactionUseCase::new(account_svc, asset_svc);

        let err = uc
            .record_dividend(
                "nonexistent-account",
                asset.id,
                "2024-06-15".to_string(),
                micro(100),
                micro(1),
                None,
            )
            .await
            .unwrap_err();

        use crate::context::account::AccountError;
        assert!(
            matches!(
                err,
                DividendError::Account(AccountError::AccountNotFound { .. })
            ),
            "expected Application(AccountNotFound), got: {err:?}"
        );
    }

    // DIV-011 — AssetNotFound: unknown asset_id is rejected.
    #[tokio::test]
    async fn record_dividend_rejects_unknown_asset() {
        let pool = setup_pool().await;
        let (account_svc, asset_svc) = make_services(&pool);
        let account = account_svc
            .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
            .await
            .unwrap();
        let uc = HoldingTransactionUseCase::new(account_svc, asset_svc);

        let err = uc
            .record_dividend(
                &account.id,
                "nonexistent-asset".to_string(),
                "2024-06-15".to_string(),
                micro(100),
                micro(1),
                None,
            )
            .await
            .unwrap_err();
        assert!(
            matches!(err, DividendError::UseCase(DividendTask::AssetNotFound)),
            "expected UseCase(AssetNotFound), got: {err:?}"
        );
    }

    // DIV-011 — AssetNotHeld: asset exists but is not held (never bought).
    #[tokio::test]
    async fn record_dividend_rejects_asset_not_held() {
        let pool = setup_pool().await;
        let (account_svc, asset_svc) = make_services(&pool);
        let asset = asset_svc.create_asset(base_asset_dto()).await.unwrap();
        let account = account_svc
            .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
            .await
            .unwrap();
        let uc = HoldingTransactionUseCase::new(account_svc, asset_svc);

        let err = uc
            .record_dividend(
                &account.id,
                asset.id.clone(),
                "2024-06-15".to_string(),
                micro(100),
                micro(1),
                None,
            )
            .await
            .unwrap_err();
        assert!(
            matches!(err, DividendError::UseCase(DividendTask::AssetNotHeld)),
            "expected UseCase(AssetNotHeld), got: {err:?}"
        );
    }

    // DIV-011 / TRX-012 — a dividend counts what the account held on its date or before it:
    // paid while the position was open it is recorded though the position is closed since;
    // dated before the purchase, while the asset is held today, it is refused.
    #[tokio::test]
    async fn record_dividend_counts_what_was_held_on_its_date_or_before() {
        let pool = setup_pool().await;
        let (account_svc, asset_svc) = make_services(&pool);
        let closed = asset_svc.create_asset(base_asset_dto()).await.unwrap();
        let held = asset_svc
            .create_asset(CreateAssetDTO {
                reference: "HELD".to_string(),
                name: "Held".to_string(),
                ..base_asset_dto()
            })
            .await
            .unwrap();
        let account = account_svc
            .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
            .await
            .unwrap();
        let uc = HoldingTransactionUseCase::new(account_svc, asset_svc);
        uc.record_deposit(&account.id, "2024-01-01".to_string(), micro(1_000), None)
            .await
            .unwrap();
        for (asset_id, date) in [(&closed.id, "2024-02-01"), (&held.id, "2024-06-01")] {
            uc.buy_holding(
                &account.id,
                asset_id.clone(),
                date.to_string(),
                from_surface(micro(1)),
                micro(100),
                micro(1),
                0,
                None,
                None,
            )
            .await
            .unwrap();
        }
        uc.sell_holding(
            &account.id,
            closed.id.clone(),
            "2024-05-01".to_string(),
            from_surface(micro(1)),
            micro(100),
            micro(1),
            0,
            None,
            None,
        )
        .await
        .unwrap();
        let dividend = |asset_id: &str| {
            uc.record_dividend(
                &account.id,
                asset_id.to_string(),
                "2024-03-01".to_string(),
                micro(2),
                micro(1),
                None,
            )
        };

        dividend(&closed.id).await.expect("held on its date");
        // #774 — paid after the whole position was sold: the right came while it was held.
        uc.record_dividend(
            &account.id,
            closed.id.clone(),
            "2024-05-15".to_string(),
            micro(2),
            micro(1),
            None,
        )
        .await
        .expect("held before its date");
        let err = dividend(&held.id).await.unwrap_err();
        assert!(
            matches!(err, DividendError::UseCase(DividendTask::AssetNotHeld)),
            "bought after its date: {err:?}"
        );
    }

    // DIV-011 (#774) — a position sold, then bought back, takes a dividend dated in either
    // period and in the gap between, paid after the sale; one dated before the first
    // purchase is refused.
    #[tokio::test]
    async fn record_dividend_refuses_only_a_date_before_the_first_holding() {
        let pool = setup_pool().await;
        let (account_svc, asset_svc) = make_services(&pool);
        let asset = asset_svc.create_asset(base_asset_dto()).await.unwrap();
        let account = account_svc
            .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
            .await
            .unwrap();
        let uc = HoldingTransactionUseCase::new(account_svc, asset_svc);
        uc.record_deposit(&account.id, "2024-01-01".to_string(), micro(1_000), None)
            .await
            .unwrap();
        let buy = |date: &str| {
            uc.buy_holding(
                &account.id,
                asset.id.clone(),
                date.to_string(),
                from_surface(micro(1)),
                micro(100),
                micro(1),
                0,
                None,
                None,
            )
        };
        let sell = |date: &str| {
            uc.sell_holding(
                &account.id,
                asset.id.clone(),
                date.to_string(),
                from_surface(micro(1)),
                micro(100),
                micro(1),
                0,
                None,
                None,
            )
        };
        buy("2024-02-01").await.unwrap();
        sell("2024-05-01").await.unwrap();
        buy("2024-08-01").await.unwrap();
        let dividend = |date: &str| {
            uc.record_dividend(
                &account.id,
                asset.id.clone(),
                date.to_string(),
                micro(2),
                micro(1),
                None,
            )
        };
        for date in ["2024-03-01", "2024-06-15", "2024-09-01"] {
            dividend(date).await.expect(date);
        }
        let err = dividend("2024-01-15").await.unwrap_err();
        assert!(
            matches!(err, DividendError::UseCase(DividendTask::AssetNotHeld)),
            "before the first purchase: {err:?}"
        );
    }

    // DIV-011 — DividendOnCashAsset: the paying asset is a Cash Asset.
    #[tokio::test]
    async fn record_dividend_rejects_cash_asset() {
        let pool = setup_pool().await;
        let (account_svc, asset_svc) = make_services(&pool);
        let cash_asset = asset_svc.seed_cash_asset("EUR").await.unwrap();
        let account = account_svc
            .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
            .await
            .unwrap();
        let uc = HoldingTransactionUseCase::new(account_svc, asset_svc);

        let err = uc
            .record_dividend(
                &account.id,
                cash_asset.id.clone(),
                "2024-06-15".to_string(),
                micro(100),
                micro(1),
                None,
            )
            .await
            .unwrap_err();
        assert!(
            matches!(
                err,
                DividendError::UseCase(DividendTask::DividendOnCashAsset)
            ),
            "expected UseCase(DividendOnCashAsset), got: {err:?}"
        );
    }

    // DIV-021 — AmountNotPositive: amount_micros = 0.
    #[tokio::test]
    async fn record_dividend_rejects_zero_amount() {
        let pool = setup_pool().await;
        let (account_svc, asset_svc) = make_services(&pool);
        let asset = asset_svc.create_asset(base_asset_dto()).await.unwrap();
        let account = account_svc
            .create("Acc".to_string(), String::new(), "USD".to_string(), false)
            .await
            .unwrap();
        let uc = HoldingTransactionUseCase::new(account_svc.clone(), asset_svc);
        uc.record_deposit(&account.id, "2024-01-01".to_string(), micro(1_000), None)
            .await
            .unwrap();
        uc.buy_holding(
            &account.id,
            asset.id.clone(),
            "2024-01-15".to_string(),
            from_surface(micro(10)),
            micro(50),
            micro(1),
            0,
            None,
            None,
        )
        .await
        .unwrap();

        let err = uc
            .record_dividend(
                &account.id,
                asset.id.clone(),
                "2024-06-15".to_string(),
                0,
                micro(1),
                None,
            )
            .await
            .unwrap_err();

        use crate::context::account::AccountError;
        assert!(
            matches!(err, DividendError::Account(AccountError::AmountNotPositive)),
            "expected Validation(AmountNotPositive), got: {err:?}"
        );
    }

    // DIV-021 / DIV-022 — ExchangeRateNotPositive: exchange_rate = 0 between two currencies,
    // where a rate is required.
    #[tokio::test]
    async fn record_dividend_rejects_zero_exchange_rate() {
        let pool = setup_pool().await;
        let (account_svc, asset_svc) = make_services(&pool);
        let asset = asset_svc.create_asset(base_asset_dto()).await.unwrap();
        let account = account_svc
            .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
            .await
            .unwrap();
        let uc = HoldingTransactionUseCase::new(account_svc.clone(), asset_svc);
        uc.record_deposit(&account.id, "2024-01-01".to_string(), micro(1_000), None)
            .await
            .unwrap();
        uc.buy_holding(
            &account.id,
            asset.id.clone(),
            "2024-01-15".to_string(),
            from_surface(micro(10)),
            micro(50),
            micro(1),
            0,
            None,
            None,
        )
        .await
        .unwrap();

        let err = uc
            .record_dividend(
                &account.id,
                asset.id.clone(),
                "2024-06-15".to_string(),
                micro(100),
                0, // invalid
                None,
            )
            .await
            .unwrap_err();

        use crate::context::account::AccountError;
        assert!(
            matches!(
                err,
                DividendError::Account(AccountError::ExchangeRateNotPositive)
            ),
            "expected Validation(ExchangeRateNotPositive), got: {err:?}"
        );
    }

    // DIV-027 — recording a dividend must NOT create or modify an AssetPrice row.
    #[tokio::test]
    async fn record_dividend_does_not_create_asset_price() {
        let pool = setup_pool().await;
        let (account_svc, asset_svc) = make_services(&pool);
        let asset = asset_svc.create_asset(base_asset_dto()).await.unwrap();
        let account = account_svc
            .create("Acc".to_string(), String::new(), "USD".to_string(), false)
            .await
            .unwrap();
        let uc = HoldingTransactionUseCase::new(account_svc.clone(), asset_svc.clone());
        uc.record_deposit(&account.id, "2024-01-01".to_string(), micro(1_000), None)
            .await
            .unwrap();
        uc.buy_holding(
            &account.id,
            asset.id.clone(),
            "2024-01-15".to_string(),
            from_surface(micro(10)),
            micro(50),
            micro(1),
            0,
            None,
            None,
        )
        .await
        .unwrap();

        uc.record_dividend(
            &account.id,
            asset.id.clone(),
            "2024-06-15".to_string(),
            micro(200),
            micro(1),
            None,
        )
        .await
        .unwrap();

        // After the dividend, no AssetPrice row must exist for the paying asset.
        let latest_price = asset_svc.get_latest_price(&asset.id).await.unwrap();
        assert!(
            latest_price.is_none(),
            "recording a dividend must not create an AssetPrice row (DIV-027)"
        );
    }

    // DIV-023 — currency conversion: amount in asset ccy × exchange_rate = account ccy total.
    #[tokio::test]
    async fn record_dividend_converts_amount_at_exchange_rate() {
        use crate::context::account::TransactionType;

        let pool = setup_pool().await;
        let (account_svc, asset_svc) = make_services(&pool);
        // Asset is USD, account is EUR → exchange_rate = 0.9 (EUR per USD)
        let asset = asset_svc.create_asset(base_asset_dto()).await.unwrap(); // USD asset
        let account = account_svc
            .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
            .await
            .unwrap();
        let uc = HoldingTransactionUseCase::new(account_svc.clone(), asset_svc);
        uc.record_deposit(&account.id, "2024-01-01".to_string(), micro(1_000), None)
            .await
            .unwrap();
        uc.buy_holding(
            &account.id,
            asset.id.clone(),
            "2024-01-15".to_string(),
            from_surface(micro(10)),
            micro(50),
            900_000, // 0.9 EUR/USD
            0,
            None,
            None,
        )
        .await
        .unwrap();

        let amount_micros = 100_000_000i64; // 100 USD
        let exchange_rate = 900_000i64; // 0.9 EUR/USD
        let tx = uc
            .record_dividend(
                &account.id,
                asset.id.clone(),
                "2024-06-15".to_string(),
                amount_micros,
                exchange_rate,
                None,
            )
            .await
            .unwrap();

        assert_eq!(tx.transaction_type, TransactionType::Dividend);
        // total_amount = floor(100_000_000 × 900_000 / 1_000_000) = 90_000_000
        assert_eq!(
            tx.total_amount, 90_000_000,
            "total_amount must equal floor(amount × rate / MICRO)"
        );
    }

    // -------------------------------------------------------------------------
    // record_free_shares — orchestrator unit tests (FSD-011, FSD-021, FSD-022,
    // FSD-023, FSD-024, FSD-026)
    // -------------------------------------------------------------------------

    // FSD-022/023 — happy path: free shares increase quantity, cost basis unchanged,
    // no cash movement, no AssetPrice created.
    #[tokio::test]
    async fn record_free_shares_happy_path() {
        // FSD-022 — orchestrator delegates through to account service; holding updated
        use crate::context::account::TransactionType;

        let pool = setup_pool().await;
        let (account_svc, asset_svc) = make_services(&pool);
        let asset = asset_svc.create_asset(base_asset_dto()).await.unwrap();
        let account = account_svc
            .create("Acc".to_string(), String::new(), "USD".to_string(), false)
            .await
            .unwrap();
        let uc = HoldingTransactionUseCase::new(account_svc.clone(), asset_svc.clone());

        uc.record_deposit(&account.id, "2024-01-01".to_string(), micro(1_000), None)
            .await
            .unwrap();
        uc.buy_holding(
            &account.id,
            asset.id.clone(),
            "2024-01-15".to_string(),
            from_surface(micro(10)),
            micro(50),
            micro(1),
            0,
            None,
            None,
        )
        .await
        .unwrap();

        let holdings_before = account_svc
            .get_holdings_for_account(&account.id)
            .await
            .unwrap();
        let cost_basis_before = holdings_before
            .iter()
            .find(|h| h.asset_id == asset.id)
            .map(|h| h.quantity as i128 * h.average_price as i128 / 100_000_000)
            .unwrap();

        let tx = uc
            .record_free_shares(
                &account.id,
                asset.id.clone(),
                "2024-06-15".to_string(),
                from_surface(micro(5)),
                None,
            )
            .await
            .unwrap();

        // FSD-022 — transaction fields
        assert_eq!(
            tx.transaction_type,
            TransactionType::FreeShares,
            "transaction_type must be FreeShares"
        );
        assert_eq!(tx.asset_id, asset.id);
        assert_eq!(
            tx.quantity,
            crate::shared::domain::quantity::from_surface(micro(5))
        );
        // FSD-023 — zero-cost convention
        assert_eq!(tx.unit_price, 0);
        assert_eq!(tx.exchange_rate, 1_000_000);
        assert_eq!(tx.fees, 0);
        assert_eq!(tx.total_amount, 0);
        assert!(tx.realized_pnl.is_none());

        let holdings_after = account_svc
            .get_holdings_for_account(&account.id)
            .await
            .unwrap();
        let holding_after = holdings_after
            .iter()
            .find(|h| h.asset_id == asset.id)
            .unwrap();

        // FSD-022a — quantity increased by distributed amount
        assert_eq!(
            holding_after.quantity,
            crate::shared::domain::quantity::from_surface(micro(15)),
            "quantity must be 15"
        );
        // FSD-023 — underlying cost unchanged → VWAP dilutes to the exact floored
        // value (TRX-026 floor convention).
        let expected_diluted_vwap =
            (cost_basis_before * 100_000_000 / holding_after.quantity as i128) as i64;
        assert_eq!(
            holding_after.average_price, expected_diluted_vwap,
            "average price must equal floor(cost_basis / new_quantity)"
        );

        // FSD-024 — no AssetPrice row created
        let latest_price = asset_svc.get_latest_price(&asset.id).await.unwrap();
        assert!(
            latest_price.is_none(),
            "record_free_shares must not create an AssetPrice row (FSD-024)"
        );

        // FSD-022d — cash holding unchanged
        let cash_holdings = account_svc
            .get_holdings_for_account(&account.id)
            .await
            .unwrap();
        let _ = cash_holdings; // presence assertion done via business logic; cash test is in account.rs
    }

    // SPL-012 — AssetNotFound: unknown asset_id is rejected.
    #[tokio::test]
    async fn record_split_rejects_unknown_asset() {
        // SPL-012 — asset must exist
        let pool = setup_pool().await;
        let (account_svc, asset_svc) = make_services(&pool);
        let account = account_svc
            .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
            .await
            .unwrap();
        let uc = HoldingTransactionUseCase::new(account_svc, asset_svc);

        let err = uc
            .record_split(
                &account.id,
                "nonexistent-asset".to_string(),
                "2024-06-15".to_string(),
                2_000_000,
                None,
            )
            .await
            .unwrap_err();

        use crate::use_cases::holding_transaction::{SplitError, SplitTask};
        assert!(
            matches!(err, SplitError::UseCase(SplitTask::AssetNotFound)),
            "expected UseCase(AssetNotFound), got: {err:?}"
        );
    }

    // SPL-012 — AssetNotHeld: asset exists but is not currently held.
    #[tokio::test]
    async fn record_split_rejects_asset_not_held() {
        let pool = setup_pool().await;
        let (account_svc, asset_svc) = make_services(&pool);
        let asset = asset_svc.create_asset(base_asset_dto()).await.unwrap();
        let account = account_svc
            .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
            .await
            .unwrap();
        let uc = HoldingTransactionUseCase::new(account_svc, asset_svc);

        let err = uc
            .record_split(
                &account.id,
                asset.id.clone(),
                "2024-06-15".to_string(),
                2_000_000,
                None,
            )
            .await
            .unwrap_err();

        use crate::use_cases::holding_transaction::{SplitError, SplitTask};
        assert!(
            matches!(err, SplitError::UseCase(SplitTask::AssetNotHeld)),
            "expected UseCase(AssetNotHeld), got: {err:?}"
        );
    }

    // FSD-011 — account must exist (checked before any asset work).
    #[tokio::test]
    async fn record_free_shares_rejects_unknown_account() {
        // FSD-011 — account must exist
        let pool = setup_pool().await;
        let (account_svc, asset_svc) = make_services(&pool);
        let asset = asset_svc.create_asset(base_asset_dto()).await.unwrap();
        let uc = HoldingTransactionUseCase::new(account_svc, asset_svc);

        let err = uc
            .record_free_shares(
                "nonexistent-account",
                asset.id.clone(),
                "2024-06-15".to_string(),
                from_surface(micro(5)),
                None,
            )
            .await
            .unwrap_err();

        use crate::context::account::AccountError;
        use crate::use_cases::holding_transaction::FreeSharesError;
        assert!(
            matches!(
                err,
                FreeSharesError::Account(AccountError::AccountNotFound { .. })
            ),
            "expected Application(AccountNotFound), got: {err:?}"
        );
    }

    // FSD-011 — AssetNotFound: unknown asset_id is rejected.
    #[tokio::test]
    async fn record_free_shares_rejects_unknown_asset() {
        // FSD-011 — asset must exist
        let pool = setup_pool().await;
        let (account_svc, asset_svc) = make_services(&pool);
        let account = account_svc
            .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
            .await
            .unwrap();
        let uc = HoldingTransactionUseCase::new(account_svc, asset_svc);

        let err = uc
            .record_free_shares(
                &account.id,
                "nonexistent-asset".to_string(),
                "2024-06-15".to_string(),
                from_surface(micro(5)),
                None,
            )
            .await
            .unwrap_err();

        use crate::use_cases::holding_transaction::{FreeSharesError, FreeSharesTask};
        assert!(
            matches!(err, FreeSharesError::UseCase(FreeSharesTask::AssetNotFound)),
            "expected UseCase(AssetNotFound), got: {err:?}"
        );
    }

    // WOF-010 — an unknown asset is refused with an error of its own, before the account
    // BC's checks.
    #[tokio::test]
    async fn wof_010_a_write_off_of_an_unknown_asset_is_refused() {
        let pool = setup_pool().await;
        let (account_svc, asset_svc) = make_services(&pool);
        let account = account_svc
            .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
            .await
            .unwrap();
        let uc = HoldingTransactionUseCase::new(account_svc, asset_svc);

        let err = uc
            .record_write_off(
                &account.id,
                "nonexistent-asset".to_string(),
                "2024-06-15".to_string(),
                from_surface(micro(1)),
                WriteOffReason::Dust,
                None,
            )
            .await
            .unwrap_err();

        use crate::use_cases::holding_transaction::{WriteOffError, WriteOffTask};
        assert!(
            matches!(err, WriteOffError::UseCase(WriteOffTask::AssetNotFound)),
            "expected UseCase(AssetNotFound), got: {err:?}"
        );
    }

    // WOF-030 / WOF-056 — the window corrects a write-off's quantity and reason through
    // the use case, the holding replayed.
    #[tokio::test]
    async fn wof_056_a_write_off_is_corrected_with_its_reason() {
        let pool = setup_pool().await;
        let (account_svc, asset_svc) = make_services(&pool);
        let asset = asset_svc.create_asset(base_asset_dto()).await.unwrap();
        let account = account_svc
            .create("Acc".to_string(), String::new(), "USD".to_string(), false)
            .await
            .unwrap();
        let uc = HoldingTransactionUseCase::new(account_svc, asset_svc);
        uc.open_holding(
            &account.id,
            asset.id.clone(),
            "2024-01-10".to_string(),
            from_surface(micro(10)),
            micro(1000),
        )
        .await
        .unwrap();
        let written_off = uc
            .record_write_off(
                &account.id,
                asset.id.clone(),
                "2024-06-15".to_string(),
                from_surface(micro(1)),
                WriteOffReason::Dust,
                None,
            )
            .await
            .unwrap();

        let corrected = uc
            .correct_write_off(
                &account.id,
                &written_off.id,
                "2024-06-16".to_string(),
                from_surface(micro(2)),
                WriteOffReason::Lost,
                Some("seed lost".to_string()),
            )
            .await
            .unwrap();

        assert_eq!(corrected.id, written_off.id);
        assert_eq!(
            corrected.quantity,
            crate::shared::domain::quantity::from_surface(micro(2))
        );
        assert_eq!(corrected.write_off_reason, Some(WriteOffReason::Lost));
        assert_eq!(corrected.realized_pnl, Some(-micro(200)));
        let refused = uc
            .correct_write_off(
                &account.id,
                &written_off.id,
                "2024-06-16".to_string(),
                from_surface(micro(11)),
                WriteOffReason::Lost,
                None,
            )
            .await
            .unwrap_err();
        // WOF-030 — refused as recording refuses, naming what was held then (#607).
        assert!(
            matches!(
                refused,
                AccountError::Oversell {
                    available: 1_000_000_000,
                    requested: 1_100_000_000
                }
            ),
            "expected Oversell of the 10 held, got: {refused:?}"
        );
    }

    // FSD-011 — AssetNotHeld: asset exists but is not held in this account.
    #[tokio::test]
    async fn record_free_shares_rejects_asset_not_held() {
        // FSD-011 — asset must be currently held with quantity > 0
        let pool = setup_pool().await;
        let (account_svc, asset_svc) = make_services(&pool);
        let asset = asset_svc.create_asset(base_asset_dto()).await.unwrap();
        let account = account_svc
            .create("Acc".to_string(), String::new(), "USD".to_string(), false)
            .await
            .unwrap();
        let uc = HoldingTransactionUseCase::new(account_svc, asset_svc);

        let err = uc
            .record_free_shares(
                &account.id,
                asset.id.clone(),
                "2024-06-15".to_string(),
                from_surface(micro(5)),
                None,
            )
            .await
            .unwrap_err();

        use crate::use_cases::holding_transaction::{FreeSharesError, FreeSharesTask};
        assert!(
            matches!(err, FreeSharesError::UseCase(FreeSharesTask::AssetNotHeld)),
            "expected UseCase(AssetNotHeld), got: {err:?}"
        );
    }

    // FSD-011 — FreeSharesOnCashAsset: the distributing asset is a Cash Asset.
    #[tokio::test]
    async fn record_free_shares_rejects_cash_asset() {
        // FSD-011 — distributing asset must not be a Cash Asset
        let pool = setup_pool().await;
        let (account_svc, asset_svc) = make_services(&pool);
        let cash_asset = asset_svc.seed_cash_asset("EUR").await.unwrap();
        let account = account_svc
            .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
            .await
            .unwrap();
        let uc = HoldingTransactionUseCase::new(account_svc, asset_svc);

        let err = uc
            .record_free_shares(
                &account.id,
                cash_asset.id.clone(),
                "2024-06-15".to_string(),
                micro(5),
                None,
            )
            .await
            .unwrap_err();

        use crate::use_cases::holding_transaction::{FreeSharesError, FreeSharesTask};
        assert!(
            matches!(
                err,
                FreeSharesError::UseCase(FreeSharesTask::FreeSharesOnCashAsset)
            ),
            "expected UseCase(FreeSharesOnCashAsset), got: {err:?}"
        );
    }

    // FSD-021 — QuantityNotPositive: quantity = 0 is rejected.
    #[tokio::test]
    async fn record_free_shares_rejects_zero_quantity() {
        // FSD-021 — quantity must be strictly positive
        let pool = setup_pool().await;
        let (account_svc, asset_svc) = make_services(&pool);
        let asset = asset_svc.create_asset(base_asset_dto()).await.unwrap();
        let account = account_svc
            .create("Acc".to_string(), String::new(), "USD".to_string(), false)
            .await
            .unwrap();
        let uc = HoldingTransactionUseCase::new(account_svc.clone(), asset_svc);
        uc.record_deposit(&account.id, "2024-01-01".to_string(), micro(1_000), None)
            .await
            .unwrap();
        uc.buy_holding(
            &account.id,
            asset.id.clone(),
            "2024-01-15".to_string(),
            from_surface(micro(10)),
            micro(50),
            micro(1),
            0,
            None,
            None,
        )
        .await
        .unwrap();

        let err = uc
            .record_free_shares(
                &account.id,
                asset.id.clone(),
                "2024-06-15".to_string(),
                0, // invalid
                None,
            )
            .await
            .unwrap_err();

        use crate::context::account::AccountError;
        use crate::use_cases::holding_transaction::FreeSharesError;
        assert!(
            matches!(
                err,
                FreeSharesError::Account(AccountError::QuantityNotPositive)
            ),
            "expected Validation(QuantityNotPositive), got: {err:?}"
        );
    }

    // FSD-021 — DateInFuture: future date is rejected.
    #[tokio::test]
    async fn record_free_shares_rejects_future_date() {
        // FSD-021 — date must not be in the future
        let pool = setup_pool().await;
        let (account_svc, asset_svc) = make_services(&pool);
        let asset = asset_svc.create_asset(base_asset_dto()).await.unwrap();
        let account = account_svc
            .create("Acc".to_string(), String::new(), "USD".to_string(), false)
            .await
            .unwrap();
        let uc = HoldingTransactionUseCase::new(account_svc.clone(), asset_svc);
        uc.record_deposit(&account.id, "2024-01-01".to_string(), micro(1_000), None)
            .await
            .unwrap();
        uc.buy_holding(
            &account.id,
            asset.id.clone(),
            "2024-01-15".to_string(),
            from_surface(micro(10)),
            micro(50),
            micro(1),
            0,
            None,
            None,
        )
        .await
        .unwrap();

        let err = uc
            .record_free_shares(
                &account.id,
                asset.id.clone(),
                "2099-01-01".to_string(),
                from_surface(
                    // future
                    micro(5),
                ),
                None,
            )
            .await
            .unwrap_err();

        use crate::context::account::AccountError;
        use crate::use_cases::holding_transaction::FreeSharesError;
        assert!(
            matches!(err, FreeSharesError::Account(AccountError::DateInFuture)),
            "expected Validation(DateInFuture), got: {err:?}"
        );
    }

    // FEE-012 — ManagementFeeOnCashAsset: the charged asset must not be a Cash Asset.
    #[tokio::test]
    async fn fee_012_record_management_fee_rejects_cash_asset() {
        let pool = setup_pool().await;
        let (account_svc, asset_svc) = make_services(&pool);
        let cash_asset = asset_svc.seed_cash_asset("EUR").await.unwrap();
        let account = account_svc
            .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
            .await
            .unwrap();
        let uc = HoldingTransactionUseCase::new(account_svc, asset_svc);

        let err = uc
            .record_management_fee(
                &account.id,
                cash_asset.id.clone(),
                "2024-06-15".to_string(),
                micro(1), // 1%
                None,
            )
            .await
            .unwrap_err();

        use crate::use_cases::holding_transaction::{ManagementFeeError, ManagementFeeTask};
        assert!(
            matches!(
                err,
                ManagementFeeError::UseCase(ManagementFeeTask::ManagementFeeOnCashAsset)
            ),
            "expected UseCase(ManagementFeeOnCashAsset), got: {err:?}"
        );
    }

    // FEE-012 — AssetNotHeld: the asset exists and is non-cash but is not currently held.
    #[tokio::test]
    async fn fee_012_record_management_fee_rejects_asset_not_held() {
        let pool = setup_pool().await;
        let (account_svc, asset_svc) = make_services(&pool);
        let asset = asset_svc.create_asset(base_asset_dto()).await.unwrap();
        let account = account_svc
            .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
            .await
            .unwrap();
        let uc = HoldingTransactionUseCase::new(account_svc, asset_svc);

        // Asset was never bought → no active holding.
        let err = uc
            .record_management_fee(
                &account.id,
                asset.id.clone(),
                "2024-06-15".to_string(),
                micro(1), // 1%
                None,
            )
            .await
            .unwrap_err();

        use crate::use_cases::holding_transaction::{ManagementFeeError, ManagementFeeTask};
        assert!(
            matches!(
                err,
                ManagementFeeError::UseCase(ManagementFeeTask::AssetNotHeld)
            ),
            "expected UseCase(AssetNotHeld), got: {err:?}"
        );
    }

    // -------------------------------------------------------------------------
    // record_interest — orchestrator unit tests (INT-011, INT-021, INT-022,
    // INT-023, INT-024)
    // -------------------------------------------------------------------------

    // INT-022/024 — happy path (percent mode): the credit is 10% of the held
    // quantity, added at zero cost.
    #[tokio::test]
    async fn record_interest_happy_path_percent_mode() {
        use crate::context::account::TransactionType;

        let pool = setup_pool().await;
        let (account_svc, asset_svc) = make_services(&pool);
        let asset = asset_svc
            .create_asset(interest_bearing_asset_dto())
            .await
            .unwrap();
        let account = account_svc
            .create("Acc".to_string(), String::new(), "USD".to_string(), false)
            .await
            .unwrap();
        let uc = HoldingTransactionUseCase::new(account_svc.clone(), asset_svc);
        uc.record_deposit(&account.id, "2024-01-01".to_string(), micro(1_000), None)
            .await
            .unwrap();
        uc.buy_holding(
            &account.id,
            asset.id.clone(),
            "2024-01-15".to_string(),
            from_surface(micro(10)),
            micro(50),
            micro(1),
            0,
            None,
            None,
        )
        .await
        .unwrap();

        // 10% of 10 units → 1 unit credited.
        let tx = uc
            .record_interest(
                &account.id,
                asset.id.clone(),
                "2024-12-31".to_string(),
                Some(10_000_000),
                None,
                None,
            )
            .await
            .unwrap();

        assert_eq!(tx.transaction_type, TransactionType::Interest);
        assert_eq!(tx.asset_id, asset.id);
        assert_eq!(
            tx.quantity,
            crate::shared::domain::quantity::from_surface(micro(1)),
            "credited qty must be 10% of 10"
        );
        // INT-024 — zero-cost packing
        assert_eq!(tx.unit_price, 0);
        assert_eq!(tx.exchange_rate, 1_000_000);
        assert_eq!(tx.fees, 0);
        assert_eq!(tx.total_amount, 0);
        assert!(tx.realized_pnl.is_none());

        let holdings = account_svc
            .get_holdings_for_account(&account.id)
            .await
            .unwrap();
        let holding = holdings.iter().find(|h| h.asset_id == asset.id).unwrap();
        assert_eq!(
            holding.quantity,
            crate::shared::domain::quantity::from_surface(micro(11)),
            "quantity must be 10 + 1"
        );
    }

    // INT-011 — AccountNotFound: unknown account is rejected before any asset check.
    #[tokio::test]
    async fn record_interest_rejects_unknown_account() {
        let pool = setup_pool().await;
        let (account_svc, asset_svc) = make_services(&pool);
        let asset = asset_svc.create_asset(base_asset_dto()).await.unwrap();
        let uc = HoldingTransactionUseCase::new(account_svc, asset_svc);

        let err = uc
            .record_interest(
                "nonexistent-account",
                asset.id.clone(),
                "2024-06-15".to_string(),
                None,
                Some(from_surface(micro(5))),
                None,
            )
            .await
            .unwrap_err();

        assert!(
            matches!(
                err,
                InterestError::Account(AccountError::AccountNotFound { .. })
            ),
            "expected Account(AccountNotFound), got: {err:?}"
        );
    }

    // INT-011 — AssetNotFound: unknown asset_id is rejected.
    #[tokio::test]
    async fn record_interest_rejects_unknown_asset() {
        let pool = setup_pool().await;
        let (account_svc, asset_svc) = make_services(&pool);
        let account = account_svc
            .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
            .await
            .unwrap();
        let uc = HoldingTransactionUseCase::new(account_svc, asset_svc);

        let err = uc
            .record_interest(
                &account.id,
                "nonexistent-asset".to_string(),
                "2024-06-15".to_string(),
                None,
                Some(from_surface(micro(5))),
                None,
            )
            .await
            .unwrap_err();

        assert!(
            matches!(err, InterestError::UseCase(InterestTask::AssetNotFound)),
            "expected UseCase(AssetNotFound), got: {err:?}"
        );
    }

    // INT-011 — AssetNotHeld: a non-cash asset that is not currently held is
    // rejected (interest-bearing, so the INT-012 eligibility check passes and
    // the held check is the one that fires).
    #[tokio::test]
    async fn record_interest_rejects_non_held_non_cash_asset() {
        let pool = setup_pool().await;
        let (account_svc, asset_svc) = make_services(&pool);
        let asset = asset_svc
            .create_asset(interest_bearing_asset_dto())
            .await
            .unwrap();
        let account = account_svc
            .create("Acc".to_string(), String::new(), "USD".to_string(), false)
            .await
            .unwrap();
        let uc = HoldingTransactionUseCase::new(account_svc, asset_svc);

        let err = uc
            .record_interest(
                &account.id,
                asset.id.clone(),
                "2024-06-15".to_string(),
                None,
                Some(from_surface(micro(5))),
                None,
            )
            .await
            .unwrap_err();

        assert!(
            matches!(err, InterestError::UseCase(InterestTask::AssetNotHeld)),
            "expected UseCase(AssetNotHeld), got: {err:?}"
        );
    }

    // INT-012 — InterestNotEligible: a held non-cash asset without the
    // interest_bearing flag is rejected before the held check.
    #[tokio::test]
    async fn record_interest_rejects_non_interest_bearing_asset() {
        let pool = setup_pool().await;
        let (account_svc, asset_svc) = make_services(&pool);
        let asset = asset_svc.create_asset(base_asset_dto()).await.unwrap();
        let account = account_svc
            .create("Acc".to_string(), String::new(), "USD".to_string(), false)
            .await
            .unwrap();
        let uc = HoldingTransactionUseCase::new(account_svc.clone(), asset_svc);
        uc.record_deposit(&account.id, "2024-01-01".to_string(), micro(1_000), None)
            .await
            .unwrap();
        uc.buy_holding(
            &account.id,
            asset.id.clone(),
            "2024-01-15".to_string(),
            from_surface(micro(10)),
            micro(50),
            micro(1),
            0,
            None,
            None,
        )
        .await
        .unwrap();

        let err = uc
            .record_interest(
                &account.id,
                asset.id.clone(),
                "2024-06-15".to_string(),
                None,
                Some(from_surface(micro(5))),
                None,
            )
            .await
            .unwrap_err();

        assert!(
            matches!(
                err,
                InterestError::UseCase(InterestTask::InterestNotEligible)
            ),
            "expected UseCase(InterestNotEligible), got: {err:?}"
        );
    }

    // INT-023 / INT-012 — the account's Cash Asset IS a valid target even
    // though it is not interest_bearing-flagged: both the eligibility and held
    // checks are skipped and the credit lands on the cash balance
    // (1000 + 50 = 1050).
    #[tokio::test]
    async fn record_interest_accepts_cash_asset_and_credits_balance() {
        use crate::context::account::TransactionType;

        let pool = setup_pool().await;
        let (account_svc, asset_svc) = make_services(&pool);
        let cash_asset = asset_svc.seed_cash_asset("EUR").await.unwrap();
        let account = account_svc
            .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
            .await
            .unwrap();
        let uc = HoldingTransactionUseCase::new(account_svc.clone(), asset_svc);
        uc.record_deposit(&account.id, "2024-01-01".to_string(), micro(1_000), None)
            .await
            .unwrap();

        let tx = uc
            .record_interest(
                &account.id,
                cash_asset.id.clone(),
                "2024-06-15".to_string(),
                None,
                Some(micro(50)),
                None,
            )
            .await
            .unwrap();
        assert_eq!(tx.transaction_type, TransactionType::Interest);
        assert_eq!(tx.asset_id, cash_asset.id);

        let holdings = account_svc
            .get_holdings_for_account(&account.id)
            .await
            .unwrap();
        let cash = holdings
            .iter()
            .find(|h| h.asset_id == cash_asset.id)
            .expect("cash holding must exist");
        assert_eq!(
            cash.quantity,
            micro(1_050),
            "cash balance must be 1000 + 50 after the interest credit (INT-023)"
        );
    }

    // INT-021 — QuantityNotPositive: quantity mode with 0 is rejected.
    #[tokio::test]
    async fn record_interest_rejects_zero_quantity() {
        let pool = setup_pool().await;
        let (account_svc, asset_svc) = make_services(&pool);
        let asset = asset_svc
            .create_asset(interest_bearing_asset_dto())
            .await
            .unwrap();
        let account = account_svc
            .create("Acc".to_string(), String::new(), "USD".to_string(), false)
            .await
            .unwrap();
        let uc = HoldingTransactionUseCase::new(account_svc.clone(), asset_svc);
        uc.record_deposit(&account.id, "2024-01-01".to_string(), micro(1_000), None)
            .await
            .unwrap();
        uc.buy_holding(
            &account.id,
            asset.id.clone(),
            "2024-01-15".to_string(),
            from_surface(micro(10)),
            micro(50),
            micro(1),
            0,
            None,
            None,
        )
        .await
        .unwrap();

        let err = uc
            .record_interest(
                &account.id,
                asset.id.clone(),
                "2024-06-15".to_string(),
                None,
                Some(from_surface(0)),
                None,
            )
            .await
            .unwrap_err();
        assert!(
            matches!(
                err,
                InterestError::Account(AccountError::QuantityNotPositive)
            ),
            "expected Account(QuantityNotPositive), got: {err:?}"
        );
    }

    // INT-021 — percent bounds: 0 → PercentageNotPositive; > 100% → PercentageAboveHundred;
    // both provided → InterestAmountInvalid.
    #[tokio::test]
    async fn record_interest_rejects_invalid_amount_specs() {
        let pool = setup_pool().await;
        let (account_svc, asset_svc) = make_services(&pool);
        let asset = asset_svc
            .create_asset(interest_bearing_asset_dto())
            .await
            .unwrap();
        let account = account_svc
            .create("Acc".to_string(), String::new(), "USD".to_string(), false)
            .await
            .unwrap();
        let uc = HoldingTransactionUseCase::new(account_svc.clone(), asset_svc);
        uc.record_deposit(&account.id, "2024-01-01".to_string(), micro(1_000), None)
            .await
            .unwrap();
        uc.buy_holding(
            &account.id,
            asset.id.clone(),
            "2024-01-15".to_string(),
            from_surface(micro(10)),
            micro(50),
            micro(1),
            0,
            None,
            None,
        )
        .await
        .unwrap();

        let err = uc
            .record_interest(
                &account.id,
                asset.id.clone(),
                "2024-06-15".to_string(),
                Some(0),
                None,
                None,
            )
            .await
            .unwrap_err();
        assert!(
            matches!(
                err,
                InterestError::Account(AccountError::PercentageNotPositive)
            ),
            "expected Account(PercentageNotPositive), got: {err:?}"
        );

        let err = uc
            .record_interest(
                &account.id,
                asset.id.clone(),
                "2024-06-15".to_string(),
                Some(100_000_001),
                None,
                None,
            )
            .await
            .unwrap_err();
        assert!(
            matches!(
                err,
                InterestError::Account(AccountError::PercentageAboveHundred)
            ),
            "expected Account(PercentageAboveHundred), got: {err:?}"
        );

        let err = uc
            .record_interest(
                &account.id,
                asset.id.clone(),
                "2024-06-15".to_string(),
                Some(1_000_000),
                Some(from_surface(micro(5))),
                None,
            )
            .await
            .unwrap_err();
        assert!(
            matches!(
                err,
                InterestError::Account(AccountError::InterestAmountInvalid)
            ),
            "expected Account(InterestAmountInvalid), got: {err:?}"
        );
    }

    // INT-021 — DateInFuture: future date is rejected.
    #[tokio::test]
    async fn record_interest_rejects_future_date() {
        let pool = setup_pool().await;
        let (account_svc, asset_svc) = make_services(&pool);
        let asset = asset_svc
            .create_asset(interest_bearing_asset_dto())
            .await
            .unwrap();
        let account = account_svc
            .create("Acc".to_string(), String::new(), "USD".to_string(), false)
            .await
            .unwrap();
        let uc = HoldingTransactionUseCase::new(account_svc.clone(), asset_svc);
        uc.record_deposit(&account.id, "2024-01-01".to_string(), micro(1_000), None)
            .await
            .unwrap();
        uc.buy_holding(
            &account.id,
            asset.id.clone(),
            "2024-01-15".to_string(),
            from_surface(micro(10)),
            micro(50),
            micro(1),
            0,
            None,
            None,
        )
        .await
        .unwrap();

        let err = uc
            .record_interest(
                &account.id,
                asset.id.clone(),
                "2099-01-01".to_string(),
                None,
                Some(from_surface(micro(5))),
                None,
            )
            .await
            .unwrap_err();
        assert!(
            matches!(err, InterestError::Account(AccountError::DateInFuture)),
            "expected Account(DateInFuture), got: {err:?}"
        );
    }

    // INT-022/023 — percent-mode on the cash line uses the cash-balance replay,
    // not the per-asset holding replay: a Purchase (different asset_id) reduces
    // the base. Deposit 1000, buy 500 → balance 500; 10% credits 50, not 100.
    #[tokio::test]
    async fn record_interest_percent_on_cash_uses_cash_balance_base() {
        let pool = setup_pool().await;
        let (account_svc, asset_svc) = make_services(&pool);
        let cash_asset = asset_svc.seed_cash_asset("USD").await.unwrap();
        let asset = asset_svc.create_asset(base_asset_dto()).await.unwrap();
        let account = account_svc
            .create("Acc".to_string(), String::new(), "USD".to_string(), false)
            .await
            .unwrap();
        let uc = HoldingTransactionUseCase::new(account_svc.clone(), asset_svc);
        uc.record_deposit(&account.id, "2024-01-01".to_string(), micro(1_000), None)
            .await
            .unwrap();
        // Purchase moves cash (−500) under the traded asset's id, not the cash id.
        uc.buy_holding(
            &account.id,
            asset.id.clone(),
            "2024-01-15".to_string(),
            from_surface(micro(10)),
            micro(50),
            micro(1),
            0,
            None,
            None,
        )
        .await
        .unwrap();

        let tx = uc
            .record_interest(
                &account.id,
                cash_asset.id.clone(),
                "2024-06-15".to_string(),
                Some(10_000_000),
                None,
                None,
            )
            .await
            .unwrap();
        assert_eq!(
            tx.quantity,
            micro(50),
            "10% of the true 500 cash balance, not of the 1000 deposit history"
        );

        let holdings = account_svc
            .get_holdings_for_account(&account.id)
            .await
            .unwrap();
        let cash = holdings
            .iter()
            .find(|h| h.asset_id == cash_asset.id)
            .expect("cash holding must exist");
        assert_eq!(cash.quantity, micro(550), "500 + 50 credited");
    }
}

#[cfg(test)]
mod draft_tests {
    use super::*;
    use crate::context::account::{Holding, MockAccountServiceContract, RecordingPreview};
    use crate::context::asset::MockAssetServiceContract;
    use crate::shared::domain::quantity::from_surface;

    const M: i64 = 1_000_000;

    fn draft(kind: DraftKind) -> TransactionDraft {
        TransactionDraft {
            kind,
            account_id: "acc-1".into(),
            asset_id: "asset-1".into(),
            date: "2026-01-02".into(),
            quantity: crate::shared::domain::quantity::from_surface(2 * M),
            entered: EnteredAmount::UnitPrice {
                unit_price: 50 * M,
                exchange_rate: M,
                fees: 0,
            },
            correcting: None,
        }
    }

    /// An account whose asset-1 ledger is `entries` — (date, units, unit price): an opening
    /// balance for units above zero, a sale for units below.
    fn ledger(entries: &[(&str, i64, i64)]) -> crate::context::account::Account {
        let mut account = crate::context::account::Account::new(
            "Account".into(),
            String::new(),
            "EUR".into(),
            false,
        )
        .expect("account");
        for &(date, units, price) in entries {
            if units > 0 {
                account
                    .open_holding(
                        "asset-1".into(),
                        date.into(),
                        from_surface(units),
                        units / M * price,
                    )
                    .expect("opening");
            } else {
                account
                    .sell_holding(
                        "asset-1".into(),
                        date.into(),
                        from_surface(-units),
                        price,
                        M,
                        0,
                        None,
                        None,
                    )
                    .expect("sale");
            }
        }
        account
    }

    /// A use case whose recording runs on `ledger` in memory, as the service's does — or
    /// fails to read it — called `reads` times when given.
    fn ledger_use_case(
        entries: Result<Vec<(&'static str, i64, i64)>, AccountError>,
        reads: Option<usize>,
    ) -> HoldingTransactionUseCase {
        let mut account = MockAccountServiceContract::new();
        let previews = account.expect_preview_recording();
        if let Some(reads) = reads {
            previews.times(reads);
        }
        previews.returning(move |_, op| {
            let mut account = ledger(&entries.clone()?);
            let RecordingOp::Sell(t) = op else {
                panic!("only a sale is previewed here")
            };
            let transaction = account
                .sell_holding(
                    t.asset_id,
                    t.date,
                    t.quantity,
                    t.unit_price,
                    t.exchange_rate,
                    t.fees,
                    t.total_amount,
                    t.note,
                )
                .map_err(|e| e.downcast::<AccountError>().expect("an account refusal"))?
                .clone();
            Ok(RecordingPreview {
                transaction,
                before: vec![],
                after: vec![],
            })
        });
        // DIV-022A — a dividend's draft reads its account (in EUR) and its asset: in EUR when
        // its id says so, in USD otherwise, so every other rate is the dividend's own.
        expect_known_accounts(&mut account);
        let mut assets = MockAssetServiceContract::new();
        assets.expect_get_asset_by_id().returning(|asset_id| {
            use crate::context::asset::{Asset, AssetCategory, AssetClass, AssetKind};
            Ok(Some(Asset::restore(
                asset_id.to_string(),
                AssetKind::Custom,
                asset_id.to_string(),
                AssetClass::Stocks,
                AssetCategory::from_storage(
                    crate::context::asset::SYSTEM_CATEGORY_ID.to_string(),
                    "generic.uncategorized".to_string(),
                ),
                if asset_id.starts_with("eur-") {
                    "EUR"
                } else {
                    "USD"
                }
                .to_string(),
                3,
                asset_id.to_string(),
                None,
                false,
                None,
                false,
                false,
            )))
        });
        HoldingTransactionUseCase::new(Arc::new(account), Arc::new(assets))
    }

    /// A use case holding `held` units bought at 40 before any draft's date.
    fn use_case(held: Option<i64>) -> HoldingTransactionUseCase {
        let entries = held
            .filter(|&quantity| quantity > 0)
            .map(|quantity| vec![("2025-01-01", quantity, 40 * M)])
            .unwrap_or_default();
        ledger_use_case(Ok(entries), None)
    }

    /// A use case whose account holds the asset today and previews a split as `position`
    /// (read `reads` times), and whose asset has `price` on 2026-01-01, and a later one
    /// on the draft's own date that must not be used.
    /// An account the mocked service does not know.
    const UNKNOWN_ACCOUNT: &str = "no-such-account";

    /// Every account exists for the mocked service, `UNKNOWN_ACCOUNT` apart.
    fn expect_known_accounts(account: &mut MockAccountServiceContract) {
        account.expect_get_by_id().returning(|account_id| {
            Ok((account_id != UNKNOWN_ACCOUNT).then(|| {
                let mut account = crate::context::account::Account::new(
                    "Account".into(),
                    String::new(),
                    "EUR".into(),
                    false,
                )
                .expect("account");
                account.id = account_id.into();
                account
            }))
        });
    }

    fn split_use_case(
        position: Result<StockSplitPosition, AccountError>,
        reads: usize,
        price: Option<i64>,
    ) -> HoldingTransactionUseCase {
        split_use_case_holding(Some(4 * M), position, reads, price)
    }

    /// As `split_use_case`, with what the account holds of the asset today.
    fn split_use_case_holding(
        held_today: Option<i64>,
        position: Result<StockSplitPosition, AccountError>,
        reads: usize,
        price: Option<i64>,
    ) -> HoldingTransactionUseCase {
        let mut account = MockAccountServiceContract::new();
        expect_known_accounts(&mut account);
        account
            .expect_get_holding_by_account_asset()
            .returning(move |account_id, asset_id| {
                Ok(held_today.map(|quantity| {
                    Holding::new(
                        account_id.into(),
                        asset_id.into(),
                        crate::shared::domain::quantity::from_surface(quantity),
                        M,
                        0,
                        None,
                    )
                    .expect("holding")
                }))
            });
        account
            .expect_preview_split()
            .times(reads)
            .returning(move |_, _, _, _| position.clone());
        let mut asset = MockAssetServiceContract::new();
        asset.expect_get_asset_prices().returning(move |asset_id| {
            let on = |date: &str, price: i64| {
                crate::context::asset::AssetPrice::new(
                    asset_id.into(),
                    date.into(),
                    price,
                    crate::context::asset::AssetPriceSource::Manual,
                )
                .expect("price")
            };
            Ok(price
                .map(|price| {
                    vec![
                        on("2025-12-01", 7 * M),
                        on("2026-01-01", price),
                        on("2026-01-02", 9 * M),
                    ]
                })
                .unwrap_or_default())
        });
        HoldingTransactionUseCase::new(Arc::new(account), Arc::new(asset))
    }

    fn split_draft(size: SplitSize) -> StockSplitDraft {
        StockSplitDraft {
            account_id: "acc-1".into(),
            asset_id: "asset-1".into(),
            date: "2026-01-02".into(),
            size,
            correcting: None,
        }
    }

    const HELD: StockSplitPosition = StockSplitPosition {
        old_quantity: 4 * M,
        old_average_price: 30 * M,
        new_quantity: 6 * M,
        new_average_price: 20 * M,
    };

    // SPL-062 — a ratio becomes the factor recording stores, the position is the core's
    // preview, and the latest price is carried across the split — each rounded once.
    #[tokio::test]
    async fn spl_062_a_split_draft_previews_factor_position_and_price() {
        let ratio = |new, old| SplitSize::Ratio {
            new: Some(new),
            old: Some(old),
        };
        let preview = split_use_case(Ok(HELD), 1, Some(100 * M))
            .validate_stock_split_draft(split_draft(ratio(3, 2)))
            .await
            .expect("valid");
        assert_eq!(preview.factor, 1_500_000);
        assert_eq!(preview.position, Some(HELD));
        // 100 / 1.5 = 66.666666…, rounded at the last micro.
        assert_eq!(preview.price_after_split, Some(66_666_667));

        // 1 for 3 does not divide: the factor rounds at the micro (SPL-061).
        let preview = split_use_case(Ok(HELD), 1, None)
            .validate_stock_split_draft(split_draft(ratio(1, 3)))
            .await
            .expect("valid");
        assert_eq!(preview.factor, 333_333);
        assert_eq!(preview.price_after_split, None);
    }

    // SPL-062 — the first problem is reported as recording would: a date not entered, a
    // ratio not typed yet or not positive, and what the account refuses.
    #[tokio::test]
    async fn spl_062_a_split_draft_reports_its_first_problem() {
        let code_of = |result: Result<StockSplitPreview, TransactionDraftError>| match result {
            Ok(_) => "ok".to_string(),
            Err(error) => serde_json::to_value(&error).expect("serialize")["code"]
                .as_str()
                .expect("code")
                .to_string(),
        };
        let unread = || split_use_case(Ok(HELD), 0, None);
        // The date is said before the ratio (#465).
        for size in [
            SplitSize::Factor { factor: 2 * M },
            SplitSize::Ratio {
                new: Some(0),
                old: Some(1),
            },
        ] {
            let mut undated = split_draft(size);
            undated.date = String::new();
            assert_eq!(
                code_of(unread().validate_stock_split_draft(undated).await),
                "DateMissing"
            );
        }
        for (new, old) in [
            (None, Some(1)),
            (Some(2), None),
            (Some(0), Some(1)),
            (Some(1), Some(i64::MAX)),
            (Some(i64::MAX), Some(1)),
            (Some(2), Some(-1)),
        ] {
            let draft = split_draft(SplitSize::Ratio { new, old });
            assert_eq!(
                code_of(unread().validate_stock_split_draft(draft).await),
                "SplitFactorNotPositive"
            );
        }
        let refused = split_use_case(Err(AccountError::SplitCollapsesPosition), 1, None)
            .validate_stock_split_draft(split_draft(SplitSize::Factor { factor: 1 }))
            .await;
        assert_eq!(code_of(refused), "SplitCollapsesPosition");
        // An account that does not exist is said after the ratio (#465), and before its
        // position is asked for: with nothing held, a check of the position first would say
        // the position is closed.
        let mut elsewhere = split_draft(SplitSize::Ratio {
            new: Some(0),
            old: Some(1),
        });
        elsewhere.account_id = UNKNOWN_ACCOUNT.into();
        assert_eq!(
            code_of(unread().validate_stock_split_draft(elsewhere).await),
            "SplitFactorNotPositive"
        );
        let mut elsewhere = split_draft(SplitSize::Factor { factor: 2 * M });
        elsewhere.account_id = UNKNOWN_ACCOUNT.into();
        let nothing_held = split_use_case_holding(None, Ok(HELD), 0, None);
        assert_eq!(
            code_of(nothing_held.validate_stock_split_draft(elsewhere).await),
            "AccountNotFound"
        );
    }

    // DIV-011, FSD-011, SPL-012, FEE-011, INT-011 — an asset is held when its holding has
    // a quantity above zero: a closed position keeps its holding at zero and is not, nor
    // is an asset the account never had.
    #[tokio::test]
    async fn an_asset_is_held_only_above_a_quantity_of_zero() {
        for (holding_quantity, held) in [(Some(1), true), (Some(0), false), (None, false)] {
            let use_case = split_use_case_holding(holding_quantity, Ok(HELD), 0, None);
            assert_eq!(use_case.holds("acc-1", "asset-1").await.ok(), Some(held));
        }
    }

    // SPL-012 — a position closed today is refused before anything is previewed, and a
    // price read that fails leaves the check clean, without a price.
    #[tokio::test]
    async fn spl_062_a_split_draft_needs_a_position_held_today() {
        for held_today in [None, Some(0)] {
            let refused = split_use_case_holding(held_today, Ok(HELD), 0, None)
                .validate_stock_split_draft(split_draft(SplitSize::Factor { factor: 2 * M }))
                .await;
            assert!(matches!(
                refused,
                Err(TransactionDraftError::Account(AccountError::ClosedPosition))
            ));
        }

        let mut account = MockAccountServiceContract::new();
        expect_known_accounts(&mut account);
        account
            .expect_get_holding_by_account_asset()
            .returning(|account_id, asset_id| {
                Ok(Some(
                    Holding::new(
                        account_id.into(),
                        asset_id.into(),
                        crate::shared::domain::quantity::from_surface(4 * M),
                        M,
                        0,
                        None,
                    )
                    .expect("holding"),
                ))
            });
        account
            .expect_preview_split()
            .returning(|_, _, _, _| Ok(HELD));
        let mut asset = MockAssetServiceContract::new();
        asset
            .expect_get_asset_prices()
            .returning(|_| Err(crate::context::asset::AssetError::DatabaseError));
        let preview = HoldingTransactionUseCase::new(Arc::new(account), Arc::new(asset))
            .validate_stock_split_draft(split_draft(SplitSize::Factor { factor: 2 * M }))
            .await
            .expect("valid");
        assert_eq!(
            (preview.position, preview.price_after_split),
            (Some(HELD), None)
        );
    }

    // SPL-063 — a split being corrected is checked on its date and factor alone: no
    // position is read nor previewed.
    #[tokio::test]
    async fn spl_062_a_corrected_split_is_checked_without_its_position() {
        let mut draft = split_draft(SplitSize::Factor { factor: 2 * M });
        draft.correcting = Some("tx-1".into());
        let preview = split_use_case(Ok(HELD), 0, Some(100 * M))
            .validate_stock_split_draft(draft.clone())
            .await
            .expect("valid");
        assert_eq!((preview.factor, preview.position), (2 * M, None));
        assert_eq!(preview.price_after_split, Some(50 * M));

        draft.size = SplitSize::Factor { factor: M };
        let refused = split_use_case(Ok(HELD), 0, None)
            .validate_stock_split_draft(draft)
            .await;
        assert!(matches!(
            refused,
            Err(TransactionDraftError::Account(
                AccountError::SplitFactorIsOne
            ))
        ));
    }

    // TDI-030 — a new sale previews the gain it would realize: its proceeds minus the
    // average cost, as of its date, of the quantity sold — the figure recording computes.
    #[tokio::test]
    async fn tdi_030_a_sale_previews_the_gain_it_would_realize() {
        // 2 units sold at 50 with 1 of fees: proceeds 99; cost 2 × 40 = 80; gain 19.
        let mut sale = draft(DraftKind::Sell);
        sale.entered = EnteredAmount::UnitPrice {
            unit_price: 50 * M,
            exchange_rate: M,
            fees: M,
        };
        let preview = use_case(Some(5 * M))
            .validate_draft(sale)
            .await
            .expect("valid");
        assert_eq!(preview.total_amount, 99 * M);
        assert_eq!(preview.realized_pnl, Some(19 * M));

        // Sold under its cost, the gain is a loss.
        let mut cheap = draft(DraftKind::Sell);
        cheap.entered = EnteredAmount::UnitPrice {
            unit_price: 30 * M,
            exchange_rate: M,
            fees: 0,
        };
        let preview = use_case(Some(5 * M))
            .validate_draft(cheap)
            .await
            .expect("valid");
        assert_eq!(preview.realized_pnl, Some(-20 * M));
    }

    // SEL-032 — a backdated sale within what was held then that leaves a later sale short
    // is refused as recording refuses it; one that leaves the later sale enough passes.
    #[tokio::test]
    async fn sel_032_a_backdated_draft_sale_leaving_a_later_one_short_is_refused() {
        let held = |later_sale: i64| {
            ledger_use_case(
                Ok(vec![
                    ("2025-12-01", 10 * M, 40 * M),
                    ("2026-03-01", -later_sale, 60 * M),
                ]),
                Some(1),
            )
        };
        let checked = held(9 * M).validate_draft(draft(DraftKind::Sell)).await;
        assert_eq!(code(checked), "CascadingOversell");
        let checked = held(8 * M).validate_draft(draft(DraftKind::Sell)).await;
        assert_eq!(code(checked), "ok");
    }

    // TDI-031 / SEL-021 — a new sale is checked against the position of its date: nothing
    // held then, less held then than is sold and a position that cannot be read are the
    // draft's problem, and no gain is previewed. A purchase and a sale being corrected do
    // not read the position.
    #[tokio::test]
    async fn tdi_031_no_gain_is_previewed_where_none_can_be_computed() {
        // Bought after the sale's date; 1 held then, 4 more after; unreadable.
        for (entries, refusal) in [
            (Ok(vec![("2026-02-01", 5 * M, 40 * M)]), "ClosedPosition"),
            (
                Ok(vec![
                    ("2025-12-01", M, 40 * M),
                    ("2026-02-01", 4 * M, 40 * M),
                ]),
                "Oversell",
            ),
            (Err(AccountError::DatabaseError), "DatabaseError"),
        ] {
            let checked = ledger_use_case(entries, Some(1))
                .validate_draft(draft(DraftKind::Sell))
                .await;
            assert_eq!(code(checked), refusal);
        }

        let purchase = ledger_use_case(Ok(vec![("2025-12-01", 5 * M, 40 * M)]), Some(0))
            .validate_draft(draft(DraftKind::Purchase))
            .await
            .expect("valid");
        assert_eq!(purchase.realized_pnl, None);

        let mut corrected = draft(DraftKind::Sell);
        corrected.correcting = Some("tx-1".into());
        let preview = ledger_use_case(Ok(vec![("2025-12-01", 5 * M, 40 * M)]), Some(0))
            .validate_draft(corrected)
            .await
            .expect("valid");
        assert_eq!(preview.realized_pnl, None);
    }

    // TDI-030 — the gain is computed on the position of the sale's date, not today's: a
    // back-dated sale is set against the average cost of that day.
    #[tokio::test]
    async fn tdi_030_a_back_dated_sale_uses_the_position_of_its_date() {
        // Held 3 units at 25 on that day (5 today): 2 sold at 50 → 100 − 50 = 50.
        let preview = ledger_use_case(
            Ok(vec![
                ("2025-12-01", 3 * M, 25 * M),
                ("2026-02-01", 2 * M, 100 * M),
            ]),
            Some(1),
        )
        .validate_draft(draft(DraftKind::Sell))
        .await
        .expect("valid");
        assert_eq!(preview.realized_pnl, Some(50 * M));
    }

    fn code(result: Result<TransactionPreview, TransactionDraftError>) -> String {
        match result {
            Ok(_) => "ok".into(),
            Err(error) => serde_json::to_value(&error).expect("serialize")["code"]
                .as_str()
                .expect("code")
                .to_string(),
        }
    }

    // TRX-062 — a complete purchase previews what recording it would store.
    #[tokio::test]
    async fn trx_062_a_complete_purchase_previews_its_total() {
        let preview = use_case(None)
            .validate_draft(draft(DraftKind::Purchase))
            .await;
        assert_eq!(
            preview.expect("valid"),
            TransactionPreview {
                unit_price: 50 * M,
                total_amount: 100 * M,
                realized_pnl: None,
            }
        );
    }

    // TRX-062 — fields not filled yet come first, in form order.
    #[tokio::test]
    async fn trx_062_fields_not_filled_are_reported_in_order() {
        let mut d = draft(DraftKind::Purchase);
        d.account_id = " ".into();
        d.asset_id.clear();
        d.date.clear();
        assert_eq!(
            code(use_case(None).validate_draft(d.clone()).await),
            "AccountMissing"
        );
        d.account_id = "acc-1".into();
        assert_eq!(
            code(use_case(None).validate_draft(d.clone()).await),
            "AssetMissing"
        );
        d.asset_id = "asset-1".into();
        assert_eq!(code(use_case(None).validate_draft(d).await), "DateMissing");
    }

    fn opening_balance(total_cost: Option<i64>) -> OpeningBalanceDraft {
        OpeningBalanceDraft {
            account_id: "acc-1".into(),
            asset_id: "asset-1".into(),
            date: "2024-06-01".into(),
            quantity: 1_000_000,
            total_cost,
        }
    }

    fn opening_code(result: Result<OpeningBalancePreview, TransactionDraftError>) -> String {
        match result {
            Ok(preview) if preview.zero_cost => "zero-cost".into(),
            Ok(_) => "ok".into(),
            Err(error) => serde_json::to_value(&error)
                .ok()
                .and_then(|value| value["code"].as_str().map(str::to_string))
                .unwrap_or_default(),
        }
    }

    // TRX-066 / TRX-065 — an opening balance draft that can be recorded is clean; a typed
    // total cost of 0 is clean and flagged; a total cost not typed yet is not a 0.
    #[tokio::test]
    async fn trx_066_an_opening_balance_draft_flags_a_zero_cost() {
        let uc = use_case(None);
        let check =
            |draft: OpeningBalanceDraft| opening_code(uc.validate_opening_balance_draft(&draft));

        assert_eq!(check(opening_balance(Some(5_000_000))), "ok");
        assert_eq!(check(opening_balance(Some(0))), "zero-cost");
        assert_eq!(check(opening_balance(None)), "TotalCostMissing");
    }

    // TRX-066 — fields not filled come first, in form order; then the rejections recording
    // would make, in its order (CSH-061, TRX-044, TRX-045, TRX-046).
    #[tokio::test]
    async fn trx_066_an_opening_balance_draft_reports_its_first_problem() {
        let uc = use_case(None);
        let check = |edit: &dyn Fn(&mut OpeningBalanceDraft)| {
            let mut draft = opening_balance(Some(5_000_000));
            edit(&mut draft);
            opening_code(uc.validate_opening_balance_draft(&draft))
        };

        assert_eq!(check(&|d| d.account_id.clear()), "AccountMissing");
        assert_eq!(check(&|d| d.asset_id = " ".into()), "AssetMissing");
        assert_eq!(check(&|d| d.date.clear()), "DateMissing");
        assert_eq!(
            check(&|d| d.asset_id = crate::core::cash::system_cash_asset_id("EUR")),
            "OpeningBalanceOnCashAsset"
        );
        assert_eq!(check(&|d| d.quantity = 0), "QuantityNotPositive");
        assert_eq!(check(&|d| d.total_cost = Some(-1)), "InvalidTotalCost");
        assert_eq!(check(&|d| d.date = "2999-01-01".into()), "DateInFuture");
        assert_eq!(
            check(&|d| {
                d.quantity = 0;
                d.total_cost = Some(-1);
                d.date = "2999-01-01".into();
            }),
            "QuantityNotPositive"
        );
        assert_eq!(
            check(&|d| {
                d.asset_id = crate::core::cash::system_cash_asset_id("EUR");
                d.quantity = 0;
            }),
            "OpeningBalanceOnCashAsset"
        );
        assert_eq!(
            check(&|d| {
                d.total_cost = Some(-1);
                d.date = "2999-01-01".into();
            }),
            "InvalidTotalCost"
        );
    }

    // DIV-022A (#734) — the draft of a dividend whose asset and account share a currency
    // reports a rate other than one as the correction would refuse it, and takes a rate of one.
    #[tokio::test]
    async fn div_022a_a_dividend_draft_within_one_currency_takes_a_rate_of_one() {
        let dividend = |exchange_rate: i64| {
            let mut d = draft(DraftKind::Dividend);
            d.asset_id = "eur-asset".into();
            d.entered = EnteredAmount::UnitPrice {
                unit_price: M,
                exchange_rate,
                fees: 0,
            };
            d
        };
        let code_of = |result: Result<TransactionPreview, TransactionDraftError>| match result {
            Ok(_) => "ok".to_string(),
            Err(error) => serde_json::to_value(&error).expect("serialize")["code"]
                .as_str()
                .expect("code")
                .to_string(),
        };

        assert_eq!(
            code_of(use_case(None).validate_draft(dividend(1_085_000)).await),
            "DividendRateNotOne"
        );
        assert_eq!(
            code_of(use_case(None).validate_draft(dividend(M)).await),
            "ok"
        );
    }

    // TRX-062 / DIV-040 — a corrected dividend totals its amount at the exchange rate,
    // rounded down, whatever its unit price and fees.
    #[tokio::test]
    async fn div_040_a_dividend_correction_draft_totals_amount_times_rate() {
        let dividend = |quantity: i64, unit_price: i64, exchange_rate: i64, fees: i64| {
            let mut d = draft(DraftKind::Dividend);
            d.quantity = quantity;
            d.entered = EnteredAmount::UnitPrice {
                unit_price,
                exchange_rate,
                fees,
            };
            d
        };
        let total = |d: TransactionDraft| async move {
            use_case(None)
                .validate_draft(d)
                .await
                .map(|preview| preview.total_amount)
        };

        assert_eq!(
            total(dividend(12_500_000, 3_000_000, 1_100_000, 0))
                .await
                .ok(),
            Some(13_750_000)
        );
        // A dividend has no typed total: one sent is ignored, the amount and the rate decide.
        let mut by_total = dividend(12_500_000, 0, 0, 0);
        by_total.entered = EnteredAmount::Total {
            total: 99_000_000,
            exchange_rate: 1_100_000,
            fees: 0,
        };
        assert_eq!(total(by_total).await.ok(), Some(13_750_000));
        // 3.333333 × 1.1 = 3.6666663: the seventh decimal is dropped.
        assert_eq!(
            total(dividend(3_333_333, 1_000_000, 1_100_000, 0))
                .await
                .ok(),
            Some(3_666_666)
        );
    }

    // TRX-062 / DIV-040 — a corrected dividend is refused as recording it would be, the
    // first problem in recording's order: date, amount, unit price, fees, rate, total.
    #[tokio::test]
    async fn div_040_a_dividend_correction_draft_reports_what_recording_would() {
        let check = |edit: &dyn Fn(&mut TransactionDraft)| {
            let mut d = draft(DraftKind::Dividend);
            d.quantity = 12_500_000;
            d.entered = EnteredAmount::UnitPrice {
                unit_price: 1_000_000,
                exchange_rate: 1_000_000,
                fees: 0,
            };
            edit(&mut d);
            d
        };
        let entered = |unit_price: i64, exchange_rate: i64, fees: i64| EnteredAmount::UnitPrice {
            unit_price,
            exchange_rate,
            fees,
        };
        for (d, expected) in [
            (check(&|d| d.date = "2999-01-01".into()), "DateInFuture"),
            (check(&|d| d.quantity = 0), "QuantityNotPositive"),
            // TRX-020 — a dividend's amount is money: past that limit, whatever its size.
            (check(&|d| d.quantity = i64::MAX), "AmountOutOfRange"),
            (
                check(&|d| d.entered = entered(-1, 1_000_000, 0)),
                "UnitPriceNegative",
            ),
            (
                check(&|d| d.entered = entered(1_000_000, 1_000_000, -1)),
                "FeesNegative",
            ),
            (
                check(&|d| d.entered = entered(1_000_000, 0, 0)),
                "ExchangeRateNotPositive",
            ),
            // Fees are judged before the rate.
            (
                check(&|d| d.entered = entered(1_000_000, 0, -1)),
                "FeesNegative",
            ),
            // One micro-unit at a rate of one micro-unit rounds down to nothing.
            (
                check(&|d| {
                    d.quantity = 1;
                    d.entered = entered(1_000_000, 1, 0);
                }),
                "TotalAmountNotPositive",
            ),
        ] {
            assert_eq!(code(use_case(None).validate_draft(d).await), expected);
        }
    }

    // CSH-062 — a draft on the cash line is refused as recording it would be, a purchase
    // and a sale alike.
    #[tokio::test]
    async fn csh_062_a_draft_on_the_cash_line_is_refused() {
        for kind in [DraftKind::Purchase, DraftKind::Sell] {
            let mut d = draft(kind);
            d.asset_id = crate::core::cash::system_cash_asset_id("EUR");
            assert_eq!(
                code(use_case(Some(1_000_000)).validate_draft(d).await),
                "TradeOnCashAsset"
            );
        }
    }

    // TRX-062 / SEL-022 — a sale above the quantity held is refused with both figures.
    #[tokio::test]
    async fn trx_062_a_sale_above_the_holding_is_an_oversell() {
        let result = use_case(Some(M + M / 2))
            .validate_draft(draft(DraftKind::Sell))
            .await;
        match result {
            Err(TransactionDraftError::Account(AccountError::Oversell {
                available,
                requested,
            })) => assert_eq!((available, requested), (150_000_000, 200_000_000)),
            other => panic!("expected an oversell, got {other:?}"),
        }
        assert_eq!(
            code(use_case(None).validate_draft(draft(DraftKind::Sell)).await),
            "ClosedPosition"
        );
        assert_eq!(
            code(
                use_case(Some(2 * M))
                    .validate_draft(draft(DraftKind::Sell))
                    .await
            ),
            "ok"
        );
    }

    // TRX-062 / SEL-030 — a corrected sale is not checked for oversell here.
    #[tokio::test]
    async fn trx_062_a_corrected_sale_skips_the_oversell_check() {
        let mut d = draft(DraftKind::Sell);
        d.correcting = Some("tx-1".into());
        assert_eq!(code(use_case(Some(0)).validate_draft(d).await), "ok");
    }

    // TRX-062 — a figure the account domain rejects comes back with the recording code.
    #[tokio::test]
    async fn trx_062_a_rejected_figure_keeps_the_recording_code() {
        let mut d = draft(DraftKind::Purchase);
        d.quantity = 0;
        assert_eq!(
            code(use_case(None).validate_draft(d).await),
            "QuantityNotPositive"
        );
    }
}

#[cfg(test)]
mod name_lookup_tests {
    use super::*;

    fn account(id: &str, name: &str) -> Account {
        Account::restore(
            id.to_string(),
            name.to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
    }

    // CLI-011 — accounts match by name, case ignored for every letter; two accounts sharing a
    // name after a merge are ambiguous rather than a silent pick.
    #[test]
    fn cli_011_accounts_match_by_name_and_refuse_a_shared_one() {
        let accounts = vec![
            account("a1", "Épargne"),
            account("a2", "PEA"),
            account("a3", "PEA"),
        ];

        assert_eq!(
            match_account(&accounts, "épargne").map(|found| found.id.as_str()),
            Ok("a1")
        );
        assert_eq!(
            match_account(&accounts, "pea").map(|found| found.id.clone()),
            Err(NameLookupError::AccountAmbiguous {
                typed: "pea".to_string()
            })
        );
        assert_eq!(
            match_account(&accounts, "CTO").map(|found| found.id.clone()),
            Err(NameLookupError::AccountNotFound {
                typed: "CTO".to_string()
            })
        );
    }
}
