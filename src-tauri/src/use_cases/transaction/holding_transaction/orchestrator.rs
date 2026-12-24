use super::error::{
    FreeSharesError, FreeSharesTask, SplitError, SplitTask, TransactionDraftError,
    TransactionDraftTask, WriteOffError, WriteOffTask,
};
use crate::context::account::date_entered;
use crate::context::account::{
    Account, AccountError, AccountService, AgentRecording, EnteredAmount, FractionEntry,
    FractionOperation, FractionPart, FractionView, RecordingOp, RecordingPreview,
    StockSplitPosition, TradeOp, Transaction, TransactionType, WriteOffReason,
};
use crate::context::asset::{Asset, AssetClass, AssetServiceContract};
use crate::core::logger::BACKEND;
use crate::shared::domain::quantity::stored_non_cash_quantity;
use crate::use_cases::shared::name_lookup::{self, find_by_name, NameLookupError, NamedTarget};
use crate::use_cases::transaction::shared::{
    ensure_account, ensure_cash_for, ensure_corrected_dividend_rate, ensure_held_asset,
    ensure_rate_for, seed_cash_for, HeldAsset,
};
use jiff::civil::Date;
use std::sync::Arc;

/// An opening balance: checked as it is entered, recorded, and previewed.
mod opening_balance;

pub use opening_balance::{OpeningBalanceDraft, OpeningBalancePreview};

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

/// Single orchestrator for every operation that mutates a `Holding` through a `Transaction`:
/// opening balance, buy, sell, correct, cancel.
///
/// Injects `Arc<AccountService>` + `Arc<AssetService>` and shares them across its methods.
/// `asset_service` gives `open_holding` and `sell_holding` their archived-asset guards (TRX-050,
/// SEL-037) and seeds the system Cash Asset before a cash-affecting operation (CSH-010).
pub struct HoldingTransactionUseCase {
    pub(super) account_service: Arc<AccountService>,
    pub(super) asset_service: Arc<dyn AssetServiceContract>,
}

impl HoldingTransactionUseCase {
    /// Creates a new HoldingTransactionUseCase.
    pub fn new(
        account_service: Arc<AccountService>,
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
                ensure_rate_for(
                    &self.account_service,
                    &*self.asset_service,
                    &draft.account_id,
                    &draft.asset_id,
                    exchange_rate,
                )
                .await?;
                let total_amount = Account::preview_dividend_correction(
                    date_entered(&draft.date)?,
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
        let date = date_entered(&draft.date)?;
        let (unit_price, total_amount) =
            Account::preview_trade(transaction_type, date, draft.quantity, draft.entered)?;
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
                .check_draft_recording(
                    &draft.account_id,
                    RecordingOp::Sell(TradeOp {
                        asset_id: draft.asset_id.clone(),
                        date,
                        quantity: draft.quantity,
                        unit_price,
                        exchange_rate,
                        fees,
                        total_amount: typed_total,
                        note: None,
                    }),
                )
                .await?;
            realized_pnl = recorded.realized_pnl;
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
        crate::use_cases::transaction::shared::holds(&self.account_service, account_id, asset_id)
            .await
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
        let date = date_entered(&draft.date)?;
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

    /// CLI-011 — the one account and the one asset named (`name_lookup::find_by_name`).
    pub async fn find_by_name(
        &self,
        account: &str,
        asset: &str,
    ) -> Result<NamedTarget, NameLookupError> {
        find_by_name(&self.account_service, &*self.asset_service, account, asset).await
    }

    /// CLI-011 — the one asset `typed` names (`name_lookup::find_asset_by_name`).
    pub async fn find_asset_by_name(&self, typed: &str) -> Result<Asset, NameLookupError> {
        name_lookup::find_asset_by_name(&*self.asset_service, typed).await
    }

    /// CLI-011 — the one account with this name (`name_lookup::find_account_by_name`).
    pub async fn find_account_by_name(&self, typed: &str) -> Result<Account, NameLookupError> {
        name_lookup::find_account_by_name(&self.account_service, typed).await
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
        date: Date,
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

    /// Records a purchase of an asset into an account (TRX-027).
    /// Seeds the system Cash Asset for the account's currency (CSH-010) before delegating;
    /// the aggregate replays the cash holding inside `Account::buy_holding` (CSH-040 / CSH-041).
    #[allow(clippy::too_many_arguments)]
    pub async fn buy_holding(
        &self,
        account_id: &str,
        asset_id: String,
        date: Date,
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
        date: Date,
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
        date: Date,
        quantity: i64,
        unit_price: i64,
        exchange_rate: i64,
        fees: i64,
        total_amount: Option<i64>,
        note: Option<String>,
    ) -> Result<Transaction, AccountError> {
        self.account_service.ensure_not_archived(account_id).await?;
        ensure_corrected_dividend_rate(
            &self.account_service,
            &*self.asset_service,
            transaction_id,
            exchange_rate,
        )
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
        date: Date,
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
        date: Date,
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
        date: Date,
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
        date: Date,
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
        date: Date,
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
        date: Date,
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
        date: Date,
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
        date: Date,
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
        date: Date,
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
        date: Date,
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
        date: Date,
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
        date: Date,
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

    /// The account exists and is not archived (`shared::ensure_account`).
    async fn ensure_account(&self, account_id: &str) -> Result<(), AccountError> {
        ensure_account(&self.account_service, account_id).await
    }

    /// The account is there and its cash line seeded (`shared::ensure_cash_for`).
    pub(super) async fn ensure_cash_for(
        &self,
        account_id: &str,
        op: &str,
    ) -> Result<(), AccountError> {
        ensure_cash_for(&self.account_service, &*self.asset_service, account_id, op).await
    }

    /// `ensure_cash_for`, an archived account included (`shared::seed_cash_for`).
    async fn seed_cash_for(&self, account_id: &str, op: &str) -> Result<(), AccountError> {
        seed_cash_for(&self.account_service, &*self.asset_service, account_id, op).await
    }
}

#[cfg(test)]
#[path = "orchestrator_tests.rs"]
mod tests;
