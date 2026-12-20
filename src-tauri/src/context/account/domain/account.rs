use super::cost_basis::{CarriedLot, CostBasis, LotTake, MICRO};
use super::country::CostBasisMethod;
use super::fee_schedule::FeeCatchUpPosition;
use super::fraction::{FractionEntry, FractionPart, FractionView};
use super::holding::{Holding, HoldingAsOfReconstruction, HoldingSnapshot, StockSplitPosition};
use super::journal::CashEffect;
use super::profile::default_profile_id;
use super::transaction::{
    AgentRecording, EnteredAmount, Transaction, TransactionType, WriteOffReason,
};
use super::wrapper::{all_wrappers, country_well_formed, wrapper_known};
use crate::context::account::error::AccountError;
use crate::shared::domain::quantity::{quantity_text, QUANTITY_UNIT};
use crate::shared::infrastructure::uow::UnitOfWork;
use anyhow::{anyhow, Result};
use async_trait::async_trait;
use iso_currency::Currency;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::BTreeSet;
use std::result::Result as StdResult;
use std::str::FromStr;
use uuid::Uuid;

/// An emptied account put aside (ACC-060 to ACC-065).
mod archiving;
/// The sides of transfers: placed, removed and re-costed (TRF).
mod transfers;

pub use archiving::TransferEnd;

/// What the user should know about an opening balance that can be recorded (TRX-066).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpeningBalanceNotice {
    /// TRX-065 — its total cost is 0: it declares no net invested amount, so the account's
    /// lifetime performance may not be computed (PRF-087) or may be overstated.
    pub zero_cost: bool,
}

/// A single change produced by an aggregate operation, applied atomically by the repository.
#[derive(Debug, Clone)]
pub enum AccountChange {
    /// A new transaction, recorded by the user or generated (FEE-040).
    TransactionInserted(Transaction),
    /// An existing transaction's fields were updated.
    TransactionUpdated(Transaction),
    /// A transaction was permanently removed.
    TransactionDeleted(String),
    /// A holding was created or updated (upsert).
    HoldingUpserted(Holding),
    /// A holding was removed (no transactions remain for the pair).
    HoldingDeleted {
        /// Account the holding belonged to.
        account_id: String,
        /// Asset the holding represented.
        asset_id: String,
    },
    /// CBM-030 — the account's cost basis method changed.
    MethodChanged(CostBasisMethod),
}

/// TRF-022 — a cost in the sending account's currency, converted at `exchange_rate`
/// (micro-units) into the receiving account's, rounded down; held at i64's end, never
/// wrapped, so a cost past the limit is refused as one (TRX-020).
pub fn converted_cost(cost: i64, exchange_rate: i64) -> i64 {
    crate::shared::domain::amount::saturate(cost as i128 * exchange_rate as i128 / 1_000_000)
}

/// CBM-024 (b) — the lots a transfer out carries, as its transfer in brings them: each cost
/// converted at `exchange_rate`, the lots adding up to the converted cost `received`.
pub fn received_lots(lots: &[CarriedLot], exchange_rate: i64, received: i64) -> Vec<CarriedLot> {
    CarriedLot::converted(lots, |cost| converted_cost(cost, exchange_rate), received)
}

/// Whether a holding replay enforces the ledger invariants (oversell, insufficient cash,
/// split guards) as every write does, or tolerates them where the ledger may already break
/// them: an inconsistent holding is kept, with its negative figures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Invariants {
    /// Reject the write that would break an invariant.
    Enforced,
    /// Keep every transaction; the holding shows the break.
    Tolerated,
}

/// What a one-off management fee entered by its resulting quantity removes (FEE-028/029).
/// Quantities read as decimal text (TRX-024B); the percentage is in micro-percent
/// (1% = 1_000_000), floored.
#[derive(Debug, Serialize, Clone, PartialEq, Eq, Type)]
pub struct ManagementFeeRemoval {
    /// Quantity held as of the fee's date.
    #[serde(serialize_with = "crate::shared::domain::quantity::as_text")]
    #[specta(type = String)]
    pub held_quantity: i64,
    /// Quantity the fee removes: held minus resulting, exactly.
    #[serde(serialize_with = "crate::shared::domain::quantity::as_text")]
    #[specta(type = String)]
    pub removed_quantity: i64,
    /// Share of the holding the removal represents.
    pub percent_micros: i64,
}

/// IMP-035A — a debit a day's recordings left in the ledger, as the day's cash judges it.
#[derive(Debug, Clone)]
pub struct DayDebit {
    /// The transaction.
    pub id: String,
    /// The cash it takes out (micro-units).
    pub amount: i64,
    /// IMP-038 — whether a deposit may be added for it.
    pub fundable: bool,
}

/// IMP-035A — what the cash makes of a debit it does not cover.
#[derive(Debug, Clone)]
pub enum CashRuling {
    /// IMP-038 — it takes this deposit before it (micro-units).
    Funded(i64),
    /// CSH-080 — it is refused.
    Refused(AccountError),
}

/// A cash movement as the replay orders it (CSH-082).
struct CashStep<'a> {
    date: &'a str,
    /// Whether it takes cash out: a day's credits come first.
    out: bool,
    /// When it was entered; empty for a credit that is only supposed, which no order needs.
    entered: &'a str,
    effect: CashEffect,
}

/// Where an account stood before new transactions were tried on it (`Account::attempt`).
struct RecordingMark {
    transactions: usize,
    pending_changes: usize,
    holdings: Vec<Holding>,
}

/// CBM-014 — the method a country implies, with the country it comes from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct ImpliedCostBasis {
    /// The method (CBM-011).
    pub method: CostBasisMethod,
    /// The country it comes from (ISO 3166-1 alpha-2): the wrapper's, else the account's,
    /// else the portfolio's.
    pub country: String,
}

/// CBM-011 / CBM-014 — the method an account of `country` (none: the portfolio's) in
/// `wrapper` starts with: its wrapper's country's when the wrapper belongs to a country's
/// list, otherwise its own country's; the weighted average where the country sets none.
pub fn implied_cost_basis(
    country: Option<&str>,
    wrapper: Option<&str>,
    portfolio_country: &str,
) -> ImpliedCostBasis {
    let wrapper_country = wrapper.and_then(|id| {
        all_wrappers()
            .iter()
            .find(|candidate| candidate.id == id)
            .and_then(|candidate| candidate.country)
    });
    let country = wrapper_country
        .or(country.filter(|country| !country.is_empty()))
        .unwrap_or(portfolio_country);
    ImpliedCostBasis {
        method: CostBasisMethod::implied_by(country),
        country: country.to_string(),
    }
}

/// CBM-034 — one lot of a holding as it is shown: when it came in, what it brought and cost,
/// what it still holds, and whether it came at no cost.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct HoldingLot {
    /// The date of the transaction that brought it in (`YYYY-MM-DD`).
    pub acquired_on: String,
    /// The units it brought in, rescaled by the splits since, as decimal text (TRX-024B).
    pub quantity: String,
    /// What they cost when they came in, in the account's currency (micro-units).
    pub cost: i64,
    /// The units it still holds, as decimal text; "0" once taken whole.
    pub remaining: String,
    /// Whether it came at no cost: free shares or interest (CBM-020).
    pub free: bool,
}

/// EXP-026 — one lot a removal took: the removal, the lot's acquisition date, the units taken
/// and their cost, and whether the lot came at no cost.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemovalLot {
    /// The sale, write-off or transfer out.
    pub transaction_id: String,
    /// Its asset.
    pub asset_id: String,
    /// The lot's acquisition date (`YYYY-MM-DD`).
    pub acquired_on: String,
    /// The units taken from the lot, in stored quantity units (TRX-024).
    pub quantity: i64,
    /// Their cost, in the account's currency (micro-units).
    pub cost: i64,
    /// Whether the lot came from free shares or interest (CBM-020).
    pub free: bool,
}

/// What `Account::replay_pair` gives for one (account, asset) pair.
/// CBM-024 — the lots each transfer out carries, by transaction id.
type CarriedByTransfer = std::collections::HashMap<String, Vec<CarriedLot>>;

struct ReplayedPair {
    quantity: i128,
    average_price: i64,
    total_realized_pnl: i64,
    last_sold_date: Option<String>,
    /// A sale's or write-off's realized P&L, a transfer out's cost, by transaction id.
    pnl_map: std::collections::HashMap<String, i64>,
    /// The cost basis as the replay left it: its lots are read only when shown (CBM-034).
    basis: CostBasis,
    /// EXP-026 — what each removal took, lot by lot, by transaction id; none under the
    /// weighted average.
    takes: std::collections::HashMap<String, Vec<LotTake>>,
    /// CBM-024 — the lots each transfer out carries, by transaction id; none under the
    /// weighted average.
    carried: CarriedByTransfer,
}

/// Represents a financial account — the Aggregate Root of the Account bounded context.
/// Owns all holdings and transactions for this account.
///
/// The `holdings`, `transactions`, and `pending_changes` fields are populated only
/// when the aggregate is loaded for mutation via `AccountRepository::get_with_holdings_and_transactions`.
/// They are excluded from Tauri serialization and TypeScript bindings.
#[derive(Debug, Serialize, Deserialize, Clone, Type)]
pub struct Account {
    /// Unique identifier (uuid).
    pub id: String,
    /// User defined name.
    pub name: String,
    /// Bank brand name (free text, ACC-026); empty string means unset.
    pub bank_name: String,
    /// ISO 4217 currency code for this account (TRX-021).
    pub currency: String,
    /// Whether the % management-fee mechanism (one-off fees + schedules) is
    /// available on this account (FEE-075). New accounts start disabled.
    pub management_fees_enabled: bool,
    /// ACC-041 — the account's own country (ISO 3166-1 alpha-2), when it differs from the
    /// portfolio's.
    #[serde(default)]
    pub country: Option<String>,
    /// ACC-043 — the identifier of the tax wrapper the account sits in (ACC-040).
    #[serde(default)]
    pub wrapper: Option<String>,
    /// CBM-010 — how the account sets the cost of the units that leave it.
    #[serde(default)]
    pub cost_basis_method: CostBasisMethod,
    /// PFL-010 — the profile the account belongs to.
    #[serde(default = "default_profile_id")]
    pub profile_id: String,
    /// ACC-050 — whose name the account is in: free text, none when unset. No figure
    /// reads it (ACC-052).
    #[serde(default)]
    pub holder: Option<String>,
    /// ACC-060 — whether the account is put aside: its history kept, nothing written in it.
    #[serde(default)]
    pub archived: bool,
    /// Holdings owned by this account. Populated only in aggregate load — excluded from bindings.
    #[serde(skip)]
    #[specta(skip)]
    pub holdings: Vec<Holding>,
    /// Transactions owned by this account. Populated only in aggregate load — excluded from bindings.
    #[serde(skip)]
    #[specta(skip)]
    pub transactions: Vec<Transaction>,
    /// Pending changes to persist atomically. Drained by `AccountRepository::save` on success.
    #[serde(skip)]
    #[specta(skip)]
    pub(crate) pending_changes: Vec<AccountChange>,
    /// IMP-035A — set while a day's rows are tried with the cash guard set aside
    /// (`attempt_cash_aside`).
    #[serde(skip)]
    #[specta(skip)]
    cash_aside: bool,
}

impl Account {
    /// Creates a new Account. Trims the name before validation and storage (R1).
    ///
    /// FEE-075's "new accounts default to disabled" is enforced by the creation
    /// DTO/form default, threaded through `management_fees_enabled`.
    pub fn new(
        name: String,
        bank_name: String,
        currency: String,
        management_fees_enabled: bool,
    ) -> StdResult<Self, AccountError> {
        let name = name.trim().to_string();
        if name.is_empty() {
            return Err(AccountError::NameEmpty);
        }
        let bank_name = bank_name.trim().to_string();
        Self::validate_currency(&currency)?;
        Ok(Self {
            id: Uuid::new_v4().to_string(),
            name,
            bank_name,
            currency,
            management_fees_enabled,
            country: None,
            wrapper: None,
            cost_basis_method: CostBasisMethod::default(),
            profile_id: default_profile_id(),
            holder: None,
            archived: false,
            holdings: Vec::new(),
            transactions: Vec::new(),
            pending_changes: Vec::new(),
            cash_aside: false,
        })
    }

    /// Updates an existing Account. Trims and validates identically to new() (R1, R2).
    pub fn with_id(
        id: String,
        name: String,
        bank_name: String,
        currency: String,
        management_fees_enabled: bool,
    ) -> StdResult<Self, AccountError> {
        let name = name.trim().to_string();
        if name.is_empty() {
            return Err(AccountError::NameEmpty);
        }
        let bank_name = bank_name.trim().to_string();
        Self::validate_currency(&currency)?;
        Ok(Self {
            id,
            name,
            bank_name,
            currency,
            management_fees_enabled,
            country: None,
            wrapper: None,
            cost_basis_method: CostBasisMethod::default(),
            profile_id: default_profile_id(),
            holder: None,
            archived: false,
            holdings: Vec::new(),
            transactions: Vec::new(),
            pending_changes: Vec::new(),
            cash_aside: false,
        })
    }

    /// Reconstructs a thin Account from storage without validation (CRUD load — no aggregate data).
    pub fn restore(
        id: String,
        name: String,
        bank_name: String,
        currency: String,
        management_fees_enabled: bool,
    ) -> Self {
        Self {
            id,
            name,
            bank_name,
            currency,
            management_fees_enabled,
            country: None,
            wrapper: None,
            cost_basis_method: CostBasisMethod::default(),
            profile_id: default_profile_id(),
            holder: None,
            archived: false,
            holdings: Vec::new(),
            transactions: Vec::new(),
            pending_changes: Vec::new(),
            cash_aside: false,
        }
    }

    /// Reconstructs an Account with its full aggregate state from storage.
    /// Used exclusively by `AccountRepository::get_with_holdings_and_transactions`.
    #[allow(clippy::too_many_arguments)]
    pub fn restore_with_positions(
        id: String,
        name: String,
        bank_name: String,
        currency: String,
        management_fees_enabled: bool,
        holdings: Vec<Holding>,
        transactions: Vec<Transaction>,
    ) -> Self {
        Self {
            id,
            name,
            bank_name,
            currency,
            management_fees_enabled,
            country: None,
            wrapper: None,
            cost_basis_method: CostBasisMethod::default(),
            profile_id: default_profile_id(),
            holder: None,
            archived: false,
            holdings,
            transactions,
            pending_changes: Vec::new(),
            cash_aside: false,
        }
    }

    /// ACC-041/043 — the account with its country and wrapper, both optional: a country is two
    /// upper-case letters; a wrapper is one the lists hold, for an account of any country, or
    /// `stored_wrapper` — the one the account already has, kept though the lists do
    /// not know it (ACC-040). A blank value is none.
    pub fn classified(
        mut self,
        country: Option<String>,
        wrapper: Option<String>,
        stored_wrapper: Option<&str>,
    ) -> StdResult<Self, AccountError> {
        let country = country.filter(|country| !country.trim().is_empty());
        let wrapper = wrapper
            .map(|wrapper| wrapper.trim().to_string())
            .filter(|wrapper| !wrapper.is_empty());
        if let Some(country) = &country {
            if !country_well_formed(country) {
                return Err(AccountError::InvalidCountry {
                    country: country.clone(),
                });
            }
        }
        if let Some(wrapper) = &wrapper {
            if !wrapper_known(wrapper) && stored_wrapper != Some(wrapper.as_str()) {
                return Err(AccountError::WrapperNotAvailable {
                    wrapper: wrapper.clone(),
                });
            }
        }
        self.country = country;
        self.wrapper = wrapper;
        Ok(self)
    }

    /// CBM-011 — the method the account's country implies: its wrapper's country when the
    /// wrapper belongs to a country's list, otherwise its own country, else the portfolio's.
    pub fn implied_cost_basis(&self, portfolio_country: &str) -> CostBasisMethod {
        implied_cost_basis(
            self.country.as_deref(),
            self.wrapper.as_deref(),
            portfolio_country,
        )
        .method
    }

    /// CBM-011 — a new account on the method its country implies.
    pub fn with_implied_cost_basis(mut self, portfolio_country: &str) -> Self {
        self.cost_basis_method = self.implied_cost_basis(portfolio_country);
        self
    }

    /// PFL-010 — the account in `profile_id`.
    pub fn with_profile(mut self, profile_id: String) -> Self {
        self.profile_id = profile_id;
        self
    }

    /// ACC-002A (owner, 2026-11-22) — an update keeps the stored account's currency, fixed
    /// once the account is created.
    pub fn keeps_currency_of(&self, current: &Account) -> StdResult<(), AccountError> {
        if self.currency != current.currency {
            return Err(AccountError::CurrencyNotChangeable);
        }
        Ok(())
    }

    /// ACC-050 — the account in `holder`'s name, trimmed; an empty one is none.
    pub fn with_holder(mut self, holder: Option<String>) -> Self {
        self.holder = holder
            .map(|holder| holder.trim().to_string())
            .filter(|holder| !holder.is_empty());
        self
    }

    /// The account with the method storage holds (CBM-010).
    pub fn with_cost_basis_method(mut self, method: CostBasisMethod) -> Self {
        self.cost_basis_method = method;
        self
    }

    /// ACC-041 — the account's country: its own, or the portfolio's.
    pub fn effective_country<'a>(&'a self, portfolio_country: &'a str) -> &'a str {
        self.country.as_deref().unwrap_or(portfolio_country)
    }

    /// ACC-041 — the account with the country and wrapper storage holds, as they are.
    pub fn with_stored_classification(
        mut self,
        country: Option<String>,
        wrapper: Option<String>,
    ) -> Self {
        self.country = country;
        self.wrapper = wrapper;
        self
    }

    /// FEE-077 — fail-fast guard: the % management-fee mechanism must be enabled
    /// on this account before a fee instrument can be created.
    pub fn ensure_management_fees_enabled(&self) -> StdResult<(), AccountError> {
        if self.management_fees_enabled {
            Ok(())
        } else {
            Err(AccountError::ManagementFeesDisabled)
        }
    }

    /// Returns the pending changes accumulated by aggregate operations since last save.
    pub fn pending_changes(&self) -> &[AccountChange] {
        &self.pending_changes
    }

    /// TRX-020 — every figure the pending changes would store, those the replay computes
    /// included (a realized P&L, a cost moved, a unit cost), within the largest amount.
    pub fn written_figures_within_limit(&self) -> StdResult<(), AccountError> {
        use crate::shared::domain::amount::LARGEST_AMOUNT;
        let beyond = |figure: i64| figure.unsigned_abs() > LARGEST_AMOUNT.unsigned_abs();
        for change in &self.pending_changes {
            let (unit_price, amounts): (i64, &[i64]) = match change {
                AccountChange::TransactionInserted(tx) | AccountChange::TransactionUpdated(tx) => (
                    tx.unit_price,
                    &[tx.total_amount, tx.realized_pnl.unwrap_or(0)],
                ),
                AccountChange::HoldingUpserted(holding) => {
                    (holding.average_price, &[holding.total_realized_pnl])
                }
                _ => continue,
            };
            if beyond(unit_price) {
                return Err(AccountError::UnitPriceOutOfRange);
            }
            if amounts.iter().copied().any(beyond) {
                return Err(AccountError::AmountOutOfRange);
            }
        }
        Ok(())
    }

    // -------------------------------------------------------------------------
    // Aggregate Root methods (B28 — domain/business vocabulary)
    // -------------------------------------------------------------------------

    /// Records a purchase of an asset into this account (TRX-020, TRX-026, TRX-060).
    ///
    /// Creates a Transaction internally, then upserts the Holding with the updated
    /// VWAP and quantity. Enqueues the changes for atomic persistence.
    ///
    /// When `total_amount` is provided (TRX-060), the typed all-in total (fees
    /// included, account currency) is stored verbatim and `unit_price` is derived
    /// from it; the caller-supplied `unit_price` is ignored.
    #[allow(clippy::too_many_arguments)]
    pub fn buy_holding(
        &mut self,
        asset_id: String,
        date: String,
        quantity: i64,
        unit_price: i64,
        exchange_rate: i64,
        fees: i64,
        total_amount: Option<i64>,
        note: Option<String>,
    ) -> Result<&Transaction> {
        Self::ensure_tradable(&asset_id)?;
        let (unit_price, total_amount) = match total_amount {
            // TRX-060 — the typed total is ground truth; the unit price is derived.
            Some(total) => Self::derive_purchase_from_total(total, quantity, exchange_rate, fees)?,
            None => (
                unit_price,
                Self::compute_purchase_total(quantity, unit_price, exchange_rate, fees),
            ),
        };
        let tx = Transaction::new(
            self.id.clone(),
            asset_id.clone(),
            TransactionType::Purchase,
            date,
            quantity,
            unit_price,
            exchange_rate,
            fees,
            total_amount,
            note,
            None,
        )?;
        self.transactions.push(tx);
        let tx_ref = self
            .transactions
            .last()
            .ok_or_else(|| anyhow!("BUG: tx list empty after push in account {}", self.id))?;

        let pair_txs: Vec<&Transaction> = self
            .transactions
            .iter()
            .filter(|t| t.asset_id == asset_id)
            .collect();
        let (holding, _) = self.recalculate_holding(&asset_id, &pair_txs)?;

        self.pending_changes
            .push(AccountChange::TransactionInserted(tx_ref.clone()));
        self.pending_changes
            .push(AccountChange::HoldingUpserted(holding.clone()));
        self.upsert_holding_in_memory(holding);

        // CSH-040 — Purchase debits cash. CSH-041 raises InsufficientCash here when needed.
        self.replay_cash_holding()?;

        self.transactions
            .last()
            .ok_or_else(|| anyhow!("BUG: tx list empty after push in account {}", self.id))
    }

    /// Records a sale of an asset from this account (SEL-012, SEL-021, SEL-023, SEL-024, SEL-050).
    ///
    /// Validates the position is open and the quantity is available, creates a Transaction,
    /// updates the Holding with the recalculated VWAP and realized P&L.
    ///
    /// When `total_amount` is provided (SEL-050), the typed all-in net proceeds
    /// (after fees, account currency) are stored verbatim and `unit_price` is
    /// derived from them; the caller-supplied `unit_price` is ignored.
    #[allow(clippy::too_many_arguments)]
    pub fn sell_holding(
        &mut self,
        asset_id: String,
        date: String,
        quantity: i64,
        unit_price: i64,
        exchange_rate: i64,
        fees: i64,
        total_amount: Option<i64>,
        note: Option<String>,
    ) -> Result<&Transaction> {
        Self::ensure_tradable(&asset_id)?;
        // SEL-012 / SEL-021 — what was held on the sale's date; the replay below refuses a
        // backdated sale that leaves a later one short (SEL-032).
        let held = Self::quantity_held_as_of(&self.transactions, &asset_id, &date);
        Self::ensure_held(held, quantity)?;

        let (unit_price, total_amount) = match total_amount {
            // SEL-050 — the typed net proceeds are ground truth; the unit price is derived.
            Some(total) => Self::derive_sell_from_total(total, quantity, exchange_rate, fees)?,
            None => (
                unit_price,
                Self::compute_sell_total(quantity, unit_price, exchange_rate, fees),
            ),
        };
        let tx = Transaction::new(
            self.id.clone(),
            asset_id.clone(),
            TransactionType::Sell,
            date,
            quantity,
            unit_price,
            exchange_rate,
            fees,
            total_amount,
            note,
            None, // realized_pnl computed below
        )?;
        self.place_sale(tx)
    }

    /// FRA-024 / FRA-024B — the Fraction of an operation dated `operation_date`, in its group
    /// `operation_group_id`: paid on its own date or the operation's, never before it (owner,
    /// 2026-11-29), and with no note.
    pub fn record_fraction_of_operation(
        &mut self,
        asset_id: String,
        operation_date: &str,
        fraction: FractionPart,
        operation_group_id: &str,
    ) -> Result<&Transaction> {
        let paid_on = fraction.date.unwrap_or_else(|| operation_date.to_string());
        if paid_on.as_str() < operation_date {
            return Err(AccountError::FractionBeforeItsOperation.into());
        }
        self.record_fraction(
            asset_id,
            paid_on,
            fraction.quantity,
            fraction.cash,
            Some(operation_group_id.to_string()),
            None,
        )
    }

    /// SEL-020 to SEL-024 — places a sale or a Fraction (FRA-020, FRA-021): its asset replayed
    /// with the realized result attached, and the cash credited.
    fn place_sale(&mut self, tx: Transaction) -> Result<&Transaction> {
        let asset_id = tx.asset_id.clone();
        self.transactions.push(tx);

        let pair_txs: Vec<&Transaction> = self
            .transactions
            .iter()
            .filter(|t| t.asset_id == asset_id)
            .collect();
        let (holding, pnl_map) = self.recalculate_holding(&asset_id, &pair_txs)?;

        // Attach computed realized_pnl to the new sell transaction
        let tx_ref = self
            .transactions
            .last_mut()
            .ok_or_else(|| anyhow!("BUG: tx list empty after push in account {}", self.id))?;
        let realized_pnl = pnl_map.get(&tx_ref.id).copied();
        tx_ref.realized_pnl = realized_pnl;
        let tx_snapshot = tx_ref.clone();

        self.pending_changes
            .push(AccountChange::TransactionInserted(tx_snapshot));
        self.pending_changes
            .push(AccountChange::HoldingUpserted(holding.clone()));
        self.upsert_holding_in_memory(holding);

        // CSH-050 — Sell credits the account's always-present Cash Holding (CSH-012).
        // Sell never raises InsufficientCash.
        self.replay_cash_holding()?;

        self.transactions
            .last()
            .ok_or_else(|| anyhow!("BUG: tx list empty after push in account {}", self.id))
    }

    /// FRA-010 / FRA-011 / FRA-020 — a Fraction: `quantity`, below one share, sold for `cash`
    /// credited in the account's currency, as a sale's quantity leaves (no fees, a rate of
    /// one), optionally in the operation group `operation_group_id` (FRA-012).
    #[allow(clippy::too_many_arguments)]
    pub fn record_fraction(
        &mut self,
        asset_id: String,
        date: String,
        quantity: i64,
        cash: i64,
        operation_group_id: Option<String>,
        note: Option<String>,
    ) -> Result<&Transaction> {
        Self::ensure_tradable(&asset_id)?;
        if quantity <= 0 {
            return Err(AccountError::QuantityNotPositive.into());
        }
        if quantity >= QUANTITY_UNIT as i64 {
            return Err(AccountError::FractionNotBelowOneShare.into());
        }
        let held = Self::quantity_held_as_of(&self.transactions, &asset_id, &date);
        Self::ensure_held(held, quantity)?;
        let (unit_price, total_amount) =
            Self::derive_sell_from_total(cash, quantity, super::share_exchange::RATE_OF_ONE, 0)?;
        let tx = Transaction::new(
            self.id.clone(),
            asset_id,
            TransactionType::Fraction,
            date,
            quantity,
            unit_price,
            super::share_exchange::RATE_OF_ONE,
            0,
            total_amount,
            note,
            None,
        )?
        .with_operation_group_id(operation_group_id);
        self.place_sale(tx)
    }

    /// FRA-013 / FRA-013A / FRA-013B — a Fraction recorded alone: in the group it is given, or
    /// in that of the operation it names — a split, free shares or a share exchange's received
    /// side, of its asset. An operation without a group takes a new one with the Fraction,
    /// every part of a share exchange included.
    pub fn record_fraction_alone(&mut self, entry: FractionEntry) -> Result<&Transaction> {
        let FractionEntry {
            asset_id,
            date,
            quantity,
            cash,
            operation_group_id,
            operation_id,
            note,
        } = entry;
        let Some(operation_id) = operation_id else {
            return self.record_fraction(asset_id, date, quantity, cash, operation_group_id, note);
        };
        if operation_group_id.is_some() {
            return Err(AccountError::FractionGroupAndOperation.into());
        }
        let operation = self
            .transactions
            .iter()
            .find(|line| line.id == operation_id)
            .ok_or(AccountError::FractionOperationNotFound)?;
        if !Self::takes_a_fraction(operation.transaction_type) {
            return Err(AccountError::FractionOperationOfAnotherType.into());
        }
        if operation.asset_id != asset_id {
            return Err(AccountError::FractionOperationOfAnotherAsset.into());
        }
        let (group, ungrouped) = match &operation.operation_group_id {
            Some(group) => (group.clone(), Vec::new()),
            None => {
                let lines = match &operation.share_exchange_id {
                    Some(exchange) => self
                        .share_exchange_parts(exchange)
                        .into_iter()
                        .map(|part| part.id.clone())
                        .collect(),
                    None => vec![operation.id.clone()],
                };
                (Uuid::new_v4().to_string(), lines)
            }
        };
        let sold = self
            .record_fraction(asset_id, date, quantity, cash, Some(group.clone()), note)?
            .id
            .clone();
        self.give_group(&ungrouped, &group);
        self.transactions
            .iter()
            .find(|line| line.id == sold)
            .ok_or_else(|| anyhow!("BUG: fraction {} missing in account {}", sold, self.id))
    }

    /// FRA-013A — whether a line of this type is an operation a Fraction may name.
    fn takes_a_fraction(kind: TransactionType) -> bool {
        matches!(
            kind,
            TransactionType::Split
                | TransactionType::FreeShares
                | TransactionType::ShareExchangeReceived
        )
    }

    /// FRA-013A — the operations a Fraction of `asset_id` recorded alone may name, newest
    /// first: by date, then in the order entered.
    pub fn fraction_operations(&self, asset_id: &str) -> Vec<&Transaction> {
        let mut operations: Vec<&Transaction> = self
            .transactions
            .iter()
            .filter(|line| {
                line.asset_id == asset_id && Self::takes_a_fraction(line.transaction_type)
            })
            .collect();
        operations.sort_by(|a, b| b.replay_order(a));
        operations
    }

    /// FRA-013B — puts the recorded lines `ids` in the operation group `operation_group_id`:
    /// a change to each, written as any other.
    fn give_group(&mut self, ids: &[String], operation_group_id: &str) {
        for line in &mut self.transactions {
            if ids.contains(&line.id) {
                line.operation_group_id = Some(operation_group_id.to_string());
                self.pending_changes
                    .push(AccountChange::TransactionUpdated(line.clone()));
            }
        }
    }

    /// Corrects the fields of an existing transaction and recalculates the affected holding
    /// (TRX-031, SEL-031, SEL-032).
    ///
    /// The transaction type is immutable — `correct_transaction` preserves it.
    /// Performs a cascading oversell check after recalculation.
    ///
    /// When `total_amount` is provided on a `Purchase` or `Sell` correction
    /// (TRX-061, SEL-051), the typed all-in total is stored verbatim and
    /// `unit_price` is derived from it; the caller-supplied `unit_price` is
    /// ignored. On every other transaction type the field is ignored and the
    /// type-specific recompute applies.
    ///
    /// On a recalculation/replay failure only the spliced transaction slot is
    /// restored — derived state already mutated by the attempt (sibling sells'
    /// realized P&L, the upserted holding) is not rolled back. Callers must
    /// discard the aggregate on `Err` and reload, as `AccountService` does.
    #[allow(clippy::too_many_arguments)]
    pub fn correct_transaction(
        &mut self,
        tx_id: &str,
        date: String,
        quantity: i64,
        unit_price: i64,
        exchange_rate: i64,
        fees: i64,
        total_amount: Option<i64>,
        note: Option<String>,
    ) -> Result<&Transaction> {
        let existing = self
            .transactions
            .iter()
            .find(|t| t.id == tx_id)
            .ok_or(AccountError::TransactionNotFound)?;
        // TRF-031 — a part of a transfer is corrected as its transfer.
        if existing.is_transfer_part() {
            return Err(AccountError::PartOfTransfer.into());
        }
        // SHX-031 — a part of a share exchange is corrected as its exchange.
        if existing.is_share_exchange_part() {
            return Err(AccountError::PartOfShareExchange.into());
        }

        let tx_type = existing.transaction_type;
        let asset_id = existing.asset_id.clone();
        let created_at = existing.created_at.clone();
        // IMP-051A — a corrected deposit stays an added deposit.
        let added_deposit = existing.added_deposit;
        // FRA-030 — a corrected line keeps the operation group it was recorded with.
        let operation_group_id = existing.operation_group_id.clone();
        // FRA-030 — a corrected Fraction stays below one share, at a rate of one, with no fees.
        if tx_type == TransactionType::Fraction {
            if quantity >= QUANTITY_UNIT as i64 {
                return Err(AccountError::FractionNotBelowOneShare.into());
            }
            if exchange_rate != super::share_exchange::RATE_OF_ONE || fees != 0 {
                return Err(AccountError::FractionWithFeesOrRate.into());
            }
        }

        let updated_tx = if tx_type == TransactionType::FreeShares {
            // FSD-040 — the zero-cost convention carries total_amount = 0, which the
            // generic validator rejects; rebuild via the identity-preserving
            // free-shares factory (validates date bounds + quantity > 0 per FSD-021).
            Transaction::free_shares_with_id(
                tx_id.to_string(),
                self.id.clone(),
                asset_id.clone(),
                date,
                quantity,
                note,
                created_at,
            )?
        } else if tx_type == TransactionType::ManagementFee {
            // FEE-023 — like FreeShares, total_amount = 0 trips the generic validator;
            // rebuild via the identity-preserving management-fee factory (FEE-021).
            Transaction::management_fee_with_id(
                tx_id.to_string(),
                self.id.clone(),
                asset_id.clone(),
                date,
                quantity,
                note,
                created_at,
            )?
        } else if tx_type == TransactionType::WriteOff {
            // WOF-030 — a write-off keeps its zero-proceeds packing and its reason; the
            // reason itself is corrected by `correct_write_off`. WOF-033 — a stored write-off
            // without one is refused, never given a reason the user did not choose.
            let reason = existing
                .write_off_reason
                .ok_or(AccountError::WriteOffWithoutReason)?;
            Transaction::write_off_with_id(
                tx_id.to_string(),
                self.id.clone(),
                asset_id.clone(),
                date,
                quantity,
                reason,
                note,
                created_at,
            )?
        } else if tx_type == TransactionType::Interest {
            // INT-040 — like FreeShares, total_amount = 0 trips the generic validator;
            // rebuild via the identity-preserving interest factory (INT-021).
            Transaction::interest_with_id(
                tx_id.to_string(),
                self.id.clone(),
                asset_id.clone(),
                date,
                quantity,
                note,
                created_at,
            )?
        } else if tx_type == TransactionType::Split {
            // SPL-030 — a correction sends the factor as its `quantity`; money fields are
            // ignored. Rebuild via the identity-preserving split factory (SPL-011).
            Transaction::split_with_id(
                tx_id.to_string(),
                self.id.clone(),
                asset_id.clone(),
                date,
                quantity,
                note,
                created_at,
            )?
        } else {
            let (unit_price, total_amount) = match (tx_type, total_amount) {
                // TRX-061 — the typed total is ground truth: stored verbatim,
                // unit price derived from it (same validation as TRX-060).
                (TransactionType::Purchase, Some(total)) => {
                    Self::derive_purchase_from_total(total, quantity, exchange_rate, fees)?
                }
                // SEL-051 — the typed net proceeds are ground truth: stored
                // verbatim, unit price derived from them (same validation as SEL-050).
                (TransactionType::Sell | TransactionType::Fraction, Some(total)) => {
                    Self::derive_sell_from_total(total, quantity, exchange_rate, fees)?
                }
                (TransactionType::Purchase, None) => (
                    unit_price,
                    Self::compute_purchase_total(quantity, unit_price, exchange_rate, fees),
                ),
                (TransactionType::Sell | TransactionType::Fraction, None) => (
                    unit_price,
                    Self::compute_sell_total(quantity, unit_price, exchange_rate, fees),
                ),
                // TRX-051 — the typed total cost is stored verbatim and the unit
                // price derived by the TRX-047 rule, as at creation.
                (TransactionType::OpeningBalance, Some(total)) => {
                    Self::derive_opening_balance_from_total(total, quantity)?
                }
                (TransactionType::OpeningBalance, None) => (
                    unit_price,
                    Self::compute_opening_balance_total(quantity, unit_price),
                ),
                // CSH-022 / CSH-032: cash transactions carry total_amount == quantity (no fees, no FX).
                (TransactionType::Deposit | TransactionType::Withdrawal, _) => {
                    (unit_price, quantity)
                }
                // DIV-040: dividend total_amount = floor(quantity × exchange_rate / MICRO).
                // A correction takes the amount in the asset's currency as its quantity.
                (TransactionType::Dividend, _) => {
                    (unit_price, Self::dividend_total(quantity, exchange_rate))
                }
                // Never reached — FreeShares / ManagementFee / Interest / Split
                // take the dedicated branches above.
                (
                    TransactionType::FreeShares
                    | TransactionType::ManagementFee
                    | TransactionType::Interest
                    | TransactionType::Split
                    | TransactionType::WriteOff
                    | TransactionType::TransferOut
                    | TransactionType::TransferIn
                    | TransactionType::ShareExchangeGiven
                    | TransactionType::ShareExchangeReceived
                    | TransactionType::ShareExchangeCash,
                    _,
                ) => (unit_price, 0),
            };

            Transaction::with_id(
                tx_id.to_string(),
                self.id.clone(),
                asset_id.clone(),
                tx_type,
                date,
                quantity,
                unit_price,
                exchange_rate,
                fees,
                total_amount,
                note,
                None, // realized_pnl recomputed below
                created_at,
            )?
            .with_added_deposit(added_deposit)
        };

        self.splice_correction(
            tx_id,
            updated_tx.with_operation_group_id(operation_group_id),
        )
    }

    /// Puts a corrected transaction in the place of the one it corrects and replays what it
    /// touches (TRX-031, SEL-032); on a refusal the history keeps the original.
    fn splice_correction(&mut self, tx_id: &str, updated_tx: Transaction) -> Result<&Transaction> {
        let tx_type = updated_tx.transaction_type;
        let asset_id = updated_tx.asset_id.clone();

        // SEL-030 / WOF-030 — a sale or a write-off is refused as its recording is, against
        // what was held just before it in the replay order, itself left out.
        if matches!(
            tx_type,
            TransactionType::Sell | TransactionType::Fraction | TransactionType::WriteOff
        ) {
            let before: Vec<Transaction> = self
                .transactions
                .iter()
                .filter(|t| {
                    t.id != tx_id && t.asset_id == asset_id && t.replay_order(&updated_tx).is_lt()
                })
                .cloned()
                .collect();
            let held = Self::quantity_held_as_of(&before, &asset_id, &updated_tx.date);
            Self::ensure_held(held, updated_tx.quantity)?;
        }

        // DIV-040 — the dividend being corrected is judged on its new date, whatever its
        // date was; DIV-045B spares only the other dividends already so.
        let mut unheld_dividends = self.dividends_before_holding(&asset_id);
        unheld_dividends.remove(tx_id);

        // Replace the transaction in-memory, keeping the original so a failed
        // recalculation restores the history instead of leaving the splice behind
        let original_tx = match self.transactions.iter_mut().find(|t| t.id == tx_id) {
            Some(slot) => std::mem::replace(slot, updated_tx),
            None => return Err(AccountError::TransactionNotFound.into()),
        };

        // DIV-040 — a dividend moved before the asset was first held, or a purchase moved
        // after one of its dividends, is refused.
        if let Err(e) = self.ensure_dividends_follow_holding(&asset_id, &unheld_dividends) {
            if let Some(slot) = self.transactions.iter_mut().find(|t| t.id == tx_id) {
                *slot = original_tx;
            }
            return Err(e.into());
        }

        // Full recalculation for the (account, asset) pair — SEL-032 cascading check inside.
        // CSH-013 — the Cash Holding is not recalculated here: `replay_cash_holding` (below)
        // is its sole manager, over every transaction that moves cash.
        let recalculated = if crate::core::cash::is_cash_asset(&asset_id) {
            None
        } else {
            let pair_txs: Vec<&Transaction> = self
                .transactions
                .iter()
                .filter(|t| t.asset_id == asset_id)
                .collect();
            match self.recalculate_holding(&asset_id, &pair_txs) {
                Ok(result) => Some(result),
                Err(e) => {
                    if let Some(slot) = self.transactions.iter_mut().find(|t| t.id == tx_id) {
                        *slot = original_tx;
                    }
                    return Err(e);
                }
            }
        };

        // Attach updated realized_pnl to every sale and write-off of the pair, the corrected
        // one included (WOF-030); the corrected transaction is recorded once, below.
        if let Some((_, pnl_map)) = &recalculated {
            for tx in self
                .transactions
                .iter_mut()
                .filter(|t| t.asset_id == asset_id)
            {
                if matches!(
                    tx.transaction_type,
                    TransactionType::Sell | TransactionType::Fraction | TransactionType::WriteOff
                ) {
                    tx.realized_pnl = pnl_map.get(&tx.id).copied();
                    if tx.id != tx_id {
                        self.pending_changes
                            .push(AccountChange::TransactionUpdated(tx.clone()));
                    }
                }
            }
        }
        // The corrected transaction itself — always record so the repository gets the latest state
        let corrected = self
            .transactions
            .iter()
            .find(|t| t.id == tx_id)
            .ok_or_else(|| {
                anyhow!(
                    "BUG: tx {} missing after update in account {}",
                    tx_id,
                    self.id
                )
            })?;
        // Ensure the corrected tx is always recorded (re-push to overwrite any earlier entry;
        // repository applies changes in order so the last write wins)
        self.pending_changes
            .push(AccountChange::TransactionUpdated(corrected.clone()));

        if let Some((holding, _)) = recalculated {
            self.pending_changes
                .push(AccountChange::HoldingUpserted(holding.clone()));
            self.upsert_holding_in_memory(holding);
        }

        // CSH-042 / CSH-051 — chronological replay over Deposit / Withdrawal / Purchase / Sell.
        // OpeningBalance corrections do not touch cash (CSH-060), so the replay is harmless on them.
        if let Err(e) = self.replay_cash_holding() {
            if let Some(slot) = self.transactions.iter_mut().find(|t| t.id == tx_id) {
                *slot = original_tx;
            }
            return Err(e.into());
        }

        self.transactions
            .iter()
            .find(|t| t.id == tx_id)
            .ok_or_else(|| {
                anyhow!(
                    "BUG: tx {} missing after update in account {}",
                    tx_id,
                    self.id
                )
            })
    }

    /// Deletes an existing transaction and recalculates (or removes) the associated holding
    /// (TRX-034, SEL-033, SEL-026).
    pub fn cancel_transaction(&mut self, tx_id: &str) -> Result<()> {
        let asset_id = self
            .transactions
            .iter()
            .find(|t| t.id == tx_id)
            .ok_or(AccountError::TransactionNotFound)?
            .asset_id
            .clone();
        let pos = self
            .transactions
            .iter()
            .position(|t| t.id == tx_id)
            .ok_or(AccountError::TransactionNotFound)?;
        let unheld_dividends = self.dividends_before_holding(&asset_id);
        let removed = self.transactions.remove(pos);
        // DIV-040 — removing what first brought the asset in is refused while a dividend
        // of it is dated after.
        if let Err(e) = self.ensure_dividends_follow_holding(&asset_id, &unheld_dividends) {
            self.transactions.insert(pos, removed);
            return Err(e.into());
        }
        self.pending_changes
            .push(AccountChange::TransactionDeleted(tx_id.to_string()));

        let remaining: Vec<&Transaction> = self
            .transactions
            .iter()
            .filter(|t| t.asset_id == asset_id)
            .collect();

        if crate::core::cash::is_cash_asset(&asset_id) {
            // CSH-013 — the Cash Holding is never deleted and is not recalculated via the
            // asset-holding path; `replay_cash_holding` (below) is its sole manager and
            // upserts it with the recomputed balance (staying at 0 when no cash remains).
        } else if remaining.is_empty() {
            // Remove the holding — no transactions left for this pair
            self.holdings
                .retain(|h| !(h.account_id == self.id && h.asset_id == asset_id));
            self.pending_changes.push(AccountChange::HoldingDeleted {
                account_id: self.id.clone(),
                asset_id,
            });
        } else {
            // SEL-033 — full recalculation updates realized_pnl on remaining sells
            let (holding, pnl_map) = self.recalculate_holding(&asset_id, &remaining)?;
            for tx in self.transactions.iter_mut().filter(|t| {
                t.asset_id == asset_id
                    && matches!(
                        t.transaction_type,
                        TransactionType::Sell
                            | TransactionType::Fraction
                            | TransactionType::WriteOff
                    )
            }) {
                tx.realized_pnl = pnl_map.get(&tx.id).copied();
                self.pending_changes
                    .push(AccountChange::TransactionUpdated(tx.clone()));
            }
            self.pending_changes
                .push(AccountChange::HoldingUpserted(holding.clone()));
            self.upsert_holding_in_memory(holding);
        }

        // CSH-024 / CSH-051 — replay cash after the cancellation. Cancelling a Deposit, Buy, or
        // Sell can change the cash trajectory; cancelling a Withdrawal only ever raises the
        // running balance and never trips InsufficientCash. OpeningBalance cancels are harmless.
        self.replay_cash_holding()?;

        Ok(())
    }

    /// Seeds a holding directly from a quantity and total cost, without full transaction history
    /// (TRX-042, TRX-047, TRX-048).
    ///
    /// `total_amount = total_cost` (direct). `unit_price = floor(total_cost * QUANTITY_UNIT / quantity)`.
    /// `fees = 0`, `exchange_rate = 1_000_000`. TRX-026 formula does not apply.
    /// OpeningBalance rows participate in VWAP identically to Purchase (TRX-048).
    /// The cash line cannot be seeded via an opening balance (CSH-061); initial
    /// cash is recorded via a Deposit instead.
    pub fn open_holding(
        &mut self,
        asset_id: String,
        date: String,
        quantity: i64,
        total_cost: i64,
    ) -> Result<&Transaction> {
        Self::preview_opening_balance(&asset_id, &date, quantity, total_cost)?;
        let (unit_price, total_cost) =
            Self::derive_opening_balance_from_total(total_cost, quantity)?;
        let tx = Transaction::new(
            self.id.clone(),
            asset_id.clone(),
            TransactionType::OpeningBalance,
            date,
            quantity,
            unit_price,
            1_000_000, // exchange_rate = 1.0 (TRX-047)
            0,         // fees = 0 (TRX-047)
            total_cost,
            None, // no note (TRX-043)
            None, // realized_pnl not applicable
        )?;
        self.transactions.push(tx);
        let tx_ref = self
            .transactions
            .last()
            .ok_or_else(|| anyhow!("BUG: tx list empty after push in account {}", self.id))?;

        let pair_txs: Vec<&Transaction> = self
            .transactions
            .iter()
            .filter(|t| t.asset_id == asset_id)
            .collect();
        let (holding, _) = self.recalculate_holding(&asset_id, &pair_txs)?;

        self.pending_changes
            .push(AccountChange::TransactionInserted(tx_ref.clone()));
        self.pending_changes
            .push(AccountChange::HoldingUpserted(holding.clone()));
        self.upsert_holding_in_memory(holding);

        self.transactions
            .last()
            .ok_or_else(|| anyhow!("BUG: tx list empty after push in account {}", self.id))
    }

    // -------------------------------------------------------------------------
    // Cash transactions (CSH spec)
    // -------------------------------------------------------------------------

    /// Returns the deterministic asset_id of the system Cash Asset for this account's currency
    /// (CSH-011). Format: `system-cash-{ccy_lower}` (e.g. `system-cash-eur`).
    pub fn cash_asset_id(&self) -> String {
        crate::core::cash::system_cash_asset_id(&self.currency)
    }

    /// Returns the current cash balance for this account, or 0 if no Cash Holding exists yet.
    pub fn cash_holding_quantity(&self) -> i64 {
        self.holding_quantity(&self.cash_asset_id())
    }

    /// Seeds the account's Cash Holding at a zero balance (CSH-012). Idempotent —
    /// a no-op when a Cash Holding already exists. Enqueues a `HoldingUpserted`
    /// change so the eager 0-balance holding is persisted alongside the account.
    /// `average_price` is `1_000_000` (1.0 micros — cash is its own unit, ADR-001).
    pub fn seed_cash_holding(&mut self) {
        let cash_asset_id = self.cash_asset_id();
        if self.holdings.iter().any(|h| h.asset_id == cash_asset_id) {
            return;
        }
        let holding = Holding::new(self.id.clone(), cash_asset_id, 0, 1_000_000, 0, None)
            .expect("0-balance cash holding has invariant-safe values (qty 0, price 1.0)");
        self.pending_changes
            .push(AccountChange::HoldingUpserted(holding.clone()));
        self.upsert_holding_in_memory(holding);
    }

    /// What `back_to` needs to undo the recording of new transactions, which leaves the
    /// earlier ones as they are.
    fn mark(&self) -> RecordingMark {
        RecordingMark {
            transactions: self.transactions.len(),
            pending_changes: self.pending_changes.len(),
            holdings: self.holdings.clone(),
        }
    }

    fn back_to(&mut self, mark: RecordingMark) {
        debug_assert!(self.transactions.len() >= mark.transactions);
        self.transactions.truncate(mark.transactions);
        self.pending_changes.truncate(mark.pending_changes);
        self.holdings = mark.holdings;
    }

    /// New transactions tried on this account: refused, it is left as it was. `record` only
    /// appends transactions and touches only them, the holdings and the queued changes; not
    /// for `correct_transaction`, which changes earlier ones: its callers discard the aggregate.
    pub fn attempt<T>(
        &mut self,
        record: impl FnOnce(&mut Self) -> StdResult<T, AccountError>,
    ) -> StdResult<T, AccountError> {
        let mark = self.mark();
        let recorded = record(self);
        if recorded.is_err() {
            self.back_to(mark);
        }
        recorded
    }

    /// IMP-035A — a day's recordings tried together: `record` as `attempt` limits it, run with
    /// the cash guard set aside, so a debit the day's cash does not cover yet is taken and the
    /// Cash Holding may read below zero meanwhile. Refused by `record`, the account is left as
    /// it was; `record` returns `Ok` only once `cash_shortfall` finds the ledger covered, or as
    /// short as it was.
    pub fn attempt_cash_aside<T, E>(
        &mut self,
        record: impl FnOnce(&mut Self) -> StdResult<T, E>,
    ) -> StdResult<T, E> {
        let mark = self.mark();
        self.cash_aside = true;
        let recorded = record(self);
        self.cash_aside = false;
        if recorded.is_err() {
            self.back_to(mark);
        }
        recorded
    }

    /// CSH-080 / IMP-035A — the refusal the cash guard gives this ledger, if any, the
    /// transactions `left_out` not counted.
    pub fn cash_shortfall(&self, left_out: &[String]) -> Option<AccountError> {
        self.cash_replayed(Invariants::Enforced, left_out, None)
            .err()
    }

    /// IMP-035A / IMP-038 — the cash's ruling on each of `debits`, a day's debits already in
    /// this ledger, in the order given: each is judged with the day's credits, the debits
    /// before it the cash covered and the deposits added for them. One the cash does not
    /// cover takes on `date`, the day, the smallest deposit that covers it when one may be
    /// added for it, and is refused otherwise (CSH-080); one it covers has no ruling.
    pub fn rule_day_debits(&self, date: &str, debits: &[DayDebit]) -> Vec<Option<CashRuling>> {
        let mut rulings = Vec::with_capacity(debits.len());
        let mut refused: Vec<String> = Vec::new();
        let mut added: i64 = 0;
        for (position, debit) in debits.iter().enumerate() {
            let later = debits.iter().skip(position + 1).map(|later| &later.id);
            let left_out: Vec<String> = refused.iter().chain(later).cloned().collect();
            let short = |funding: i64| {
                let credited = Some((date, added.saturating_add(funding)));
                self.cash_replayed(Invariants::Enforced, &left_out, credited)
                    .err()
            };
            let ruling = match short(0) {
                None => None,
                Some(refusal) if !debit.fundable => Some(CashRuling::Refused(refusal)),
                Some(_) => {
                    // A deposit of its own amount covers it, the cash covering the ledger
                    // without it: the smallest lies between none and that.
                    let (mut low, mut high) = (0, debit.amount);
                    while high - low > 1 {
                        let middle = low + (high - low) / 2;
                        if short(middle).is_none() {
                            high = middle;
                        } else {
                            low = middle;
                        }
                    }
                    Some(CashRuling::Funded(high))
                }
            };
            match &ruling {
                Some(CashRuling::Funded(funding)) => added = added.saturating_add(*funding),
                Some(CashRuling::Refused(_)) => refused.push(debit.id.clone()),
                None => {}
            }
            rulings.push(ruling);
        }
        rulings
    }

    /// Aggregate-root method: applies a pre-built Deposit transaction to this
    /// account (CSH-022). The transaction must have been built via
    /// `Transaction::new_deposit` so TRX-020 is already validated. Pushes to
    /// history, queues the `TransactionInserted` change, and replays the cash
    /// holding (CSH-012 — credits the account's always-present Cash Holding).
    ///
    /// Returns a `Result` for signature symmetry with `apply_withdrawal`, but
    /// the only failure path (`replay_cash_holding` raising `InsufficientCash`)
    /// is unreachable for a Deposit: deposits only add to the running balance,
    /// so back-dating one cannot create an interim shortfall.
    pub fn apply_deposit(&mut self, tx: Transaction) -> StdResult<Transaction, AccountError> {
        self.transactions.push(tx.clone());
        self.pending_changes
            .push(AccountChange::TransactionInserted(tx.clone()));
        self.replay_cash_holding()?;
        Ok(tx)
    }

    /// Aggregate-root method: applies a pre-built Withdrawal transaction to
    /// this account (CSH-032). The transaction must have been built via
    /// `Transaction::new_withdrawal`. The cash replay judges it on its date
    /// (CSH-031, CSH-082); a rejected transaction is never left in
    /// `self.transactions`. Withdrawals debit the account's always-present Cash
    /// Holding (CSH-012).
    pub fn apply_withdrawal(&mut self, tx: Transaction) -> StdResult<Transaction, AccountError> {
        self.transactions.push(tx.clone());
        self.pending_changes
            .push(AccountChange::TransactionInserted(tx.clone()));
        if let Err(e) = self.replay_cash_holding() {
            self.transactions.pop();
            self.pending_changes.pop();
            return Err(e);
        }
        Ok(tx)
    }

    /// Aggregate-root method: applies a pre-built Dividend transaction to this
    /// account (DIV-023). The transaction must have been built via
    /// `Transaction::new_dividend`. Pushes to history, queues the
    /// `TransactionInserted` change for the dividend, and replays the cash
    /// holding (CSH-012 — credits the account's always-present Cash Holding).
    ///
    /// The paying asset's holding (`asset_id`) is left untouched (DIV-024):
    /// only the Cash Holding is updated. Never raises `InsufficientCash` —
    /// dividends are credit-only.
    pub fn apply_dividend(&mut self, tx: Transaction) -> StdResult<Transaction, AccountError> {
        // DIV-023/024 — credit-only, identical to a Deposit: push to history,
        // queue the insert, replay the cash holding (credits it per CSH-012).
        // The paying asset's holding is intentionally not recomputed — a dividend
        // never affects its quantity or cost basis.
        self.transactions.push(tx.clone());
        self.pending_changes
            .push(AccountChange::TransactionInserted(tx.clone()));
        self.replay_cash_holding()?;
        Ok(tx)
    }

    /// Aggregate-root method: applies a pre-built FreeShares transaction to this
    /// account (FSD-022). The transaction must have been built via
    /// `Transaction::free_shares`. Pushes to history, recomputes the distributing
    /// asset's holding (quantity rises at zero cost — the average price dilutes,
    /// FSD-023), and queues the changes. The Cash Holding is never touched
    /// (FSD-022d — a distribution has no cash leg).
    pub fn apply_free_shares(&mut self, tx: Transaction) -> Result<Transaction> {
        self.transactions.push(tx.clone());
        let pair_txs: Vec<&Transaction> = self
            .transactions
            .iter()
            .filter(|t| t.asset_id == tx.asset_id)
            .collect();
        let (holding, _) = match self.recalculate_holding(&tx.asset_id, &pair_txs) {
            Ok(result) => result,
            Err(e) => {
                self.transactions.pop();
                return Err(e);
            }
        };

        self.pending_changes
            .push(AccountChange::TransactionInserted(tx.clone()));
        self.pending_changes
            .push(AccountChange::HoldingUpserted(holding.clone()));
        self.upsert_holding_in_memory(holding);
        Ok(tx)
    }

    /// SEL-012 / SEL-021 / WOF-010 — what takes units out needs a position held then, and
    /// no more than it.
    fn ensure_held(held: i64, quantity: i64) -> Result<()> {
        if held <= 0 {
            return Err(AccountError::ClosedPosition.into());
        }
        if quantity > held {
            return Err(AccountError::Oversell {
                available: held,
                requested: quantity,
            }
            .into());
        }
        Ok(())
    }

    /// Aggregate-root method: applies a pre-built write-off (WOF-010/012/020/021), built
    /// via `Transaction::write_off`. Refused on the cash line, on a position not held on
    /// the write-off's date, and above what is held then; the replay refuses a backdated
    /// one that leaves a later sale or write-off oversold. Its realized P&L is the cost it
    /// takes out, negated, set from the replay.
    pub fn apply_write_off(&mut self, tx: Transaction) -> Result<Transaction> {
        Self::ensure_tradable(&tx.asset_id)?;
        let held = Self::quantity_held_as_of(&self.transactions, &tx.asset_id, &tx.date);
        Self::ensure_held(held, tx.quantity)?;
        self.transactions.push(tx.clone());
        let pair_txs: Vec<&Transaction> = self
            .transactions
            .iter()
            .filter(|t| t.asset_id == tx.asset_id)
            .collect();
        let (holding, pnl_map) = match self.recalculate_holding(&tx.asset_id, &pair_txs) {
            Ok(result) => result,
            Err(e) => {
                self.transactions.pop();
                return Err(e);
            }
        };
        let tx_ref = self
            .transactions
            .last_mut()
            .ok_or_else(|| anyhow!("BUG: tx list empty after push in account {}", self.id))?;
        tx_ref.realized_pnl = pnl_map.get(&tx_ref.id).copied();
        let recorded = tx_ref.clone();

        self.pending_changes
            .push(AccountChange::TransactionInserted(recorded.clone()));
        self.pending_changes
            .push(AccountChange::HoldingUpserted(holding.clone()));
        self.upsert_holding_in_memory(holding);
        Ok(recorded)
    }

    /// WOF-030 — corrects a write-off's date, quantity, reason and note, checked again on
    /// the corrected history as a recording is; any other transaction is refused as not
    /// found. A refusal leaves the write-off as it was.
    pub fn correct_write_off(
        &mut self,
        tx_id: &str,
        date: String,
        quantity: i64,
        reason: WriteOffReason,
        note: Option<String>,
    ) -> Result<Transaction> {
        let existing = self
            .transactions
            .iter()
            .find(|t| t.id == tx_id && t.transaction_type == TransactionType::WriteOff)
            .ok_or(AccountError::TransactionNotFound)?;
        // TRF-031 — a fee in kind is corrected as its transfer.
        if existing.is_transfer_part() {
            return Err(AccountError::PartOfTransfer.into());
        }
        let corrected = Transaction::write_off_with_id(
            tx_id.to_string(),
            self.id.clone(),
            existing.asset_id.clone(),
            date,
            quantity,
            reason,
            note,
            existing.created_at.clone(),
        )?;
        self.splice_correction(tx_id, corrected).cloned()
    }

    /// AGT-091 — takes the transactions `ids` out of this account, for a transfer to be
    /// placed in their stead: nothing is replayed here — the transfer's placement replays
    /// its asset and `settle_cash` the cash — so no state between the two is checked.
    pub fn take_out(&mut self, ids: &[String]) -> Result<()> {
        for id in ids {
            let position = self
                .transactions
                .iter()
                .position(|t| &t.id == id)
                .ok_or(AccountError::TransactionNotFound)?;
            self.transactions.remove(position);
            self.pending_changes
                .push(AccountChange::TransactionDeleted(id.clone()));
        }
        Ok(())
    }

    /// AGT-091 — replays the cash once transactions were taken out and a transfer placed: a
    /// later debit left short refuses it (CSH-080).
    pub fn settle_cash(&mut self) -> Result<()> {
        Ok(self.replay_cash_holding()?)
    }

    /// CBM-030 — the account on `method`: every holding replayed under it and every sale's
    /// and write-off's realized P&L refreshed; the transfers out are re-costed by
    /// `restate_transfers_out`, which the caller follows (TRF-025). The replay tolerates a
    /// ledger already inconsistent: the quantities do not move (CBM-026).
    /// The method it has already changes nothing (CBM-031).
    pub fn change_cost_basis_method(&mut self, method: CostBasisMethod) -> Result<()> {
        if self.cost_basis_method == method {
            return Ok(());
        }
        self.cost_basis_method = method;
        self.pending_changes
            .push(AccountChange::MethodChanged(method));
        for asset_id in self.non_cash_assets() {
            let pair_txs: Vec<&Transaction> = self
                .transactions
                .iter()
                .filter(|t| t.asset_id == asset_id)
                .collect();
            let (holding, pnl_map) =
                self.replay_holding(&asset_id, &pair_txs, Invariants::Tolerated)?;
            // No transfer is left out: every sale and write-off follows the new method.
            self.refresh_leaving(&asset_id, &pnl_map, "");
            self.pending_changes
                .push(AccountChange::HoldingUpserted(holding.clone()));
            self.upsert_holding_in_memory(holding);
        }
        Ok(())
    }

    /// The assets of the account's non-cash holdings, in a stable order.
    fn non_cash_assets(&self) -> std::collections::BTreeSet<String> {
        self.transactions
            .iter()
            .filter(|t| !crate::core::cash::is_cash_asset(&t.asset_id))
            .map(|t| t.asset_id.clone())
            .collect()
    }

    /// The realized P&L of the asset's sales and write-offs, as the replay `pnl_map` gives
    /// them, for every one outside `transfer_id` whose figure moved (SEL-033).
    fn refresh_leaving(
        &mut self,
        asset_id: &str,
        pnl_map: &std::collections::HashMap<String, i64>,
        transfer_id: &str,
    ) {
        for tx in self
            .transactions
            .iter_mut()
            .filter(|t| t.asset_id == asset_id && t.transfer_id.as_deref() != Some(transfer_id))
        {
            let changed = match tx.transaction_type {
                TransactionType::Sell | TransactionType::Fraction | TransactionType::WriteOff => {
                    let pnl = pnl_map.get(&tx.id).copied();
                    let changed = tx.realized_pnl != pnl;
                    tx.realized_pnl = pnl;
                    changed
                }
                // TRF-025 — a transfer out is re-costed by `restate_transfers_out`, which
                // tells its transfer in to follow.
                _ => false,
            };
            if changed {
                self.pending_changes
                    .push(AccountChange::TransactionUpdated(tx.clone()));
            }
        }
    }

    /// The parts of the share exchange `share_exchange_id` this account holds (SHX entity).
    pub fn share_exchange_parts(&self, share_exchange_id: &str) -> Vec<&Transaction> {
        self.transactions
            .iter()
            .filter(|t| t.share_exchange_id.as_deref() == Some(share_exchange_id))
            .collect()
    }

    /// SHX-010 to SHX-012, SHX-020 to SHX-024 — places the parts of the share exchange
    /// `share_exchange_id`: `parts` replace those it had (none for a new one). The quantity
    /// given is held on the date, the exchange left out (SHX-012); the given side takes its
    /// cost under the account's method, the cash part its share of it and the received side
    /// the rest, with its lots under FIFO (SHX-023); both holdings and the cash are replayed
    /// with the invariants enforced. A refusal leaves the account as it was. Returns the
    /// parts as placed.
    pub fn place_share_exchange(
        &mut self,
        share_exchange_id: &str,
        parts: Vec<Transaction>,
    ) -> Result<Vec<Transaction>> {
        let given = parts
            .iter()
            .find(|t| t.transaction_type == TransactionType::ShareExchangeGiven)
            .cloned()
            .ok_or(AccountError::ShareExchangeNotFound)?;
        let received_asset = parts
            .iter()
            .find(|t| t.transaction_type == TransactionType::ShareExchangeReceived)
            .map(|t| t.asset_id.clone())
            .ok_or(AccountError::ShareExchangeNotFound)?;
        Self::ensure_tradable(&given.asset_id)?;
        Self::ensure_tradable(&received_asset)?;
        if given.asset_id == received_asset {
            return Err(AccountError::ShareExchangeSameAsset.into());
        }
        // SHX-030B — a correction keeps the exchange's kind: a spin-off stays a spin-off.
        if let Some(stored) = self
            .share_exchange_parts(share_exchange_id)
            .into_iter()
            .find(|t| t.transaction_type == TransactionType::ShareExchangeGiven)
        {
            if stored.is_spin_off_given() != given.is_spin_off_given() {
                return Err(AccountError::ShareExchangeKindChanged.into());
            }
        }
        let before = self.transactions.clone();
        let previous: Vec<String> = self
            .share_exchange_parts(share_exchange_id)
            .iter()
            .map(|t| t.id.clone())
            .collect();
        // SHX-012 — the quantity given is held on its date, the exchange itself left out.
        let others: Vec<Transaction> = self
            .transactions
            .iter()
            .filter(|t| t.share_exchange_id.as_deref() != Some(share_exchange_id))
            .cloned()
            .collect();
        let held = Self::quantity_held_as_of(&others, &given.asset_id, &given.date);
        if given.is_spin_off_given() {
            // SHX-012A — the original is held on a spin-off's date.
            if held <= 0 {
                return Err(AccountError::ClosedPosition.into());
            }
        } else {
            Self::ensure_held(held, given.quantity)?;
        }
        let unheld_given = self.dividends_before_holding(&given.asset_id);
        let unheld_received = self.dividends_before_holding(&received_asset);
        self.transactions
            .retain(|t| t.share_exchange_id.as_deref() != Some(share_exchange_id));
        self.transactions.extend(parts);
        let placed = (|| -> Result<Vec<Transaction>> {
            // DIV-045 — a dividend of either asset left before any holding refuses it.
            self.ensure_dividends_follow_holding(&given.asset_id, &unheld_given)?;
            self.ensure_dividends_follow_holding(&received_asset, &unheld_received)?;
            self.settle_share_exchange(share_exchange_id, Invariants::Enforced)?;
            self.replay_cash_holding()?;
            Ok(self
                .share_exchange_parts(share_exchange_id)
                .into_iter()
                .cloned()
                .collect())
        })();
        let placed = match placed {
            Ok(placed) => placed,
            Err(e) => {
                self.transactions = before;
                return Err(e);
            }
        };
        // `settle_share_exchange` queued the parts as updated: an id this account did not
        // hold is an insertion.
        self.pending_changes.retain(|change| match change {
            AccountChange::TransactionUpdated(t) => !placed.iter().any(|p| p.id == t.id),
            _ => true,
        });
        for id in &previous {
            if !placed.iter().any(|t| &t.id == id) {
                self.pending_changes
                    .push(AccountChange::TransactionDeleted(id.clone()));
            }
        }
        for tx in &placed {
            self.pending_changes.push(if previous.contains(&tx.id) {
                AccountChange::TransactionUpdated(tx.clone())
            } else {
                AccountChange::TransactionInserted(tx.clone())
            });
        }
        Ok(placed)
    }

    /// SHX-040 — removes every part of the share exchange `share_exchange_id` and replays
    /// both holdings and the cash with the invariants enforced: a later transaction of the
    /// received asset left above what is held, a dividend of it left before any holding, or a
    /// later debit left short of cash refuses it, the account left as it was.
    pub fn remove_share_exchange(&mut self, share_exchange_id: &str) -> Result<()> {
        let parts: Vec<Transaction> = self
            .share_exchange_parts(share_exchange_id)
            .into_iter()
            .cloned()
            .collect();
        if parts.is_empty() {
            return Err(AccountError::ShareExchangeNotFound.into());
        }
        let assets: BTreeSet<String> = parts.iter().map(|t| t.asset_id.clone()).collect();
        let before = self.transactions.clone();
        let unheld: Vec<(String, BTreeSet<String>)> = assets
            .iter()
            .map(|asset| (asset.clone(), self.dividends_before_holding(asset)))
            .collect();
        self.transactions
            .retain(|t| t.share_exchange_id.as_deref() != Some(share_exchange_id));
        let settled = (|| -> Result<Vec<Holding>> {
            let mut holdings = Vec::new();
            for (asset, already) in &unheld {
                self.ensure_dividends_follow_holding(asset, already)?;
                let pair_txs: Vec<&Transaction> = self
                    .transactions
                    .iter()
                    .filter(|t| &t.asset_id == asset)
                    .collect();
                let (holding, pnl_map) = self.recalculate_holding(asset, &pair_txs)?;
                self.refresh_leaving(asset, &pnl_map, "");
                holdings.push(holding);
            }
            self.replay_cash_holding()?;
            Ok(holdings)
        })();
        let holdings = match settled {
            Ok(holdings) => holdings,
            Err(e) => {
                self.transactions = before;
                return Err(e);
            }
        };
        for part in parts {
            self.pending_changes
                .push(AccountChange::TransactionDeleted(part.id));
        }
        for holding in holdings {
            self.pending_changes
                .push(AccountChange::HoldingUpserted(holding.clone()));
            self.upsert_holding_in_memory(holding);
        }
        Ok(())
    }

    /// FRA-024 — puts the lines `ids`, entered in this unit of work, in the operation group
    /// `operation_group_id`, as held and as they will be written.
    pub fn join_group(&mut self, ids: &[String], operation_group_id: &str) {
        let joining = |t: &mut Transaction| {
            if ids.contains(&t.id) {
                t.operation_group_id = Some(operation_group_id.to_string());
            }
        };
        self.transactions.iter_mut().for_each(joining);
        for change in &mut self.pending_changes {
            if let AccountChange::TransactionInserted(t) = change {
                joining(t);
            }
        }
    }

    /// FRA-025 — the Fraction `fraction` of this account read as its preview: its cost, its
    /// result and what is held of its asset after it on its date.
    pub fn fraction_view(&self, fraction: &Transaction) -> FractionView {
        let realized_pnl = fraction.realized_pnl.unwrap_or(0);
        let text = |quantity| quantity_text(&fraction.asset_id, quantity);
        FractionView {
            quantity: text(fraction.quantity),
            date: fraction.date.clone(),
            cash: fraction.total_amount,
            cost: fraction.total_amount - realized_pnl,
            realized_pnl,
            held_after: text(Self::quantity_held_as_of(
                &self.transactions,
                &fraction.asset_id,
                &fraction.date,
            )),
            // FRA-024A — what its operation brings in: free shares' or an exchange's whole
            // entitlement of its asset, read from the group's other lines; none for a split.
            brought_in: fraction.operation_group_id.as_ref().and_then(|group| {
                self.transactions
                    .iter()
                    .find(|line| {
                        line.operation_group_id.as_ref() == Some(group)
                            && line.asset_id == fraction.asset_id
                            && matches!(
                                line.transaction_type,
                                TransactionType::FreeShares
                                    | TransactionType::ShareExchangeReceived
                            )
                    })
                    .map(|line| text(line.quantity))
            }),
        }
    }

    /// FRA-041 — removes, in one write, every line of the account carrying the operation group
    /// `operation_group_id` (a share exchange among them with all its parts), its holdings and
    /// the cash replayed once with the invariants enforced on the history without the whole
    /// group; a refusal leaves the account as it was. A group no line carries is rejected.
    pub fn remove_operation_group(&mut self, operation_group_id: &str) -> Result<()> {
        let exchanges: BTreeSet<String> = self
            .transactions
            .iter()
            .filter(|t| t.operation_group_id.as_deref() == Some(operation_group_id))
            .filter_map(|t| t.share_exchange_id.clone())
            .collect();
        let leaving = |t: &Transaction| {
            t.operation_group_id.as_deref() == Some(operation_group_id)
                || t.share_exchange_id
                    .as_ref()
                    .is_some_and(|id| exchanges.contains(id))
        };
        let parts: Vec<Transaction> = self
            .transactions
            .iter()
            .filter(|t| leaving(t))
            .cloned()
            .collect();
        if parts.is_empty() {
            return Err(AccountError::OperationGroupNotFound.into());
        }
        let assets: BTreeSet<String> = parts.iter().map(|t| t.asset_id.clone()).collect();
        let before = self.transactions.clone();
        let unheld: Vec<(String, BTreeSet<String>)> = assets
            .iter()
            .map(|asset| (asset.clone(), self.dividends_before_holding(asset)))
            .collect();
        let ids: BTreeSet<String> = parts.iter().map(|t| t.id.clone()).collect();
        self.transactions.retain(|t| !ids.contains(&t.id));
        let settled = (|| -> Result<Vec<Holding>> {
            let mut holdings = Vec::new();
            for (asset, already) in &unheld {
                self.ensure_dividends_follow_holding(asset, already)?;
                let pair_txs: Vec<&Transaction> = self
                    .transactions
                    .iter()
                    .filter(|t| &t.asset_id == asset)
                    .collect();
                let (holding, pnl_map) = self.recalculate_holding(asset, &pair_txs)?;
                self.refresh_leaving(asset, &pnl_map, "");
                holdings.push(holding);
            }
            self.replay_cash_holding()?;
            Ok(holdings)
        })();
        let holdings = match settled {
            Ok(holdings) => holdings,
            Err(e) => {
                self.transactions = before;
                return Err(e);
            }
        };
        for part in parts {
            self.pending_changes
                .push(AccountChange::TransactionDeleted(part.id));
        }
        for holding in holdings {
            self.pending_changes
                .push(AccountChange::HoldingUpserted(holding.clone()));
            self.upsert_holding_in_memory(holding);
        }
        Ok(())
    }

    /// SHX-025 — gives every share exchange of this account the figures its given holding
    /// now gives, in date order so a chain of exchanges follows to its end: a write that
    /// changed the given holding's cost or lots before one rewrites its parts and replays the
    /// holding received. The replays tolerate a ledger already inconsistent. Returns whether any
    /// exchange moved.
    pub fn restate_share_exchanges(&mut self) -> bool {
        let mut exchanges: Vec<(String, String, String)> = self
            .transactions
            .iter()
            .filter(|t| t.transaction_type == TransactionType::ShareExchangeGiven)
            .filter_map(|t| {
                t.share_exchange_id
                    .clone()
                    .map(|id| (t.date.clone(), t.created_at.clone(), id))
            })
            .collect();
        exchanges.sort();
        let mut moved = false;
        for (_, _, id) in exchanges {
            // A tolerated replay raises no ledger guard; an exchange that lost a side is
            // left as it stands, and said so.
            match self.settle_share_exchange(&id, Invariants::Tolerated) {
                Ok(settled) => moved |= settled,
                Err(e) => {
                    tracing::error!(target: crate::core::logger::BACKEND, share_exchange_id = %id, err = ?e, "restate_share_exchanges: not settled");
                }
            }
        }
        moved
    }

    /// SHX-020 to SHX-023 — replays the given holding to the cost and lots the given side of
    /// `share_exchange_id` takes, gives the cash part its share and realized result and the
    /// received side the rest, then replays both holdings; each part whose figures moved is
    /// queued as updated. Returns whether any moved.
    fn settle_share_exchange(
        &mut self,
        share_exchange_id: &str,
        invariants: Invariants,
    ) -> Result<bool> {
        let part = |kind: TransactionType| {
            self.transactions
                .iter()
                .find(|t| {
                    t.transaction_type == kind
                        && t.share_exchange_id.as_deref() == Some(share_exchange_id)
                })
                .cloned()
        };
        let given =
            part(TransactionType::ShareExchangeGiven).ok_or(AccountError::ShareExchangeNotFound)?;
        let received = part(TransactionType::ShareExchangeReceived)
            .ok_or(AccountError::ShareExchangeNotFound)?;
        let cash = part(TransactionType::ShareExchangeCash);

        let pair_txs: Vec<&Transaction> = self
            .transactions
            .iter()
            .filter(|t| t.asset_id == given.asset_id)
            .collect();
        let (_, pnl_map, mut carried) =
            self.replay_holding_with_lots(&given.asset_id, &pair_txs, invariants)?;
        let cost_given = pnl_map.get(&given.id).copied().unwrap_or(0);
        let taken = carried.remove(&given.id).unwrap_or_default();
        let value = received.value_received.map_or(0, |per_share| {
            super::share_exchange::value_of_shares_received(
                per_share,
                received.quantity,
                received.exchange_rate,
            )
        });
        let figures = super::share_exchange::ShareExchangeFigures::of(
            cost_given,
            cash.as_ref().map(|c| c.total_amount),
            value,
        );
        let lots_received = if given.is_spin_off_given() {
            // SHX-023A — a spin-off: one lot for each lot of the original.
            super::share_exchange::lots_of_a_spin_off(&taken, received.quantity, cost_given)
        } else {
            super::share_exchange::lots_received(
                &taken,
                given.quantity,
                received.quantity,
                cost_given,
                figures.cost_received,
            )
        };

        let mut updated = Vec::new();
        for tx in self
            .transactions
            .iter_mut()
            .filter(|t| t.share_exchange_id.as_deref() == Some(share_exchange_id))
        {
            let moved = match tx.transaction_type {
                TransactionType::ShareExchangeGiven
                    if tx.total_amount != cost_given || tx.carried_lots != taken =>
                {
                    tx.total_amount = cost_given;
                    tx.unit_price = Transaction::unit_cost(cost_given, tx.quantity);
                    tx.carried_lots = taken.clone();
                    true
                }
                TransactionType::ShareExchangeReceived
                    if tx.total_amount != figures.cost_received
                        || tx.carried_lots != lots_received =>
                {
                    tx.total_amount = figures.cost_received;
                    tx.unit_price = Transaction::unit_cost(figures.cost_received, tx.quantity);
                    tx.carried_lots = lots_received.clone();
                    true
                }
                TransactionType::ShareExchangeCash if tx.realized_pnl != figures.cash_realized => {
                    tx.realized_pnl = figures.cash_realized;
                    true
                }
                _ => false,
            };
            if moved {
                updated.push(tx.clone());
            }
        }
        let moved = !updated.is_empty();
        for tx in updated {
            self.pending_changes
                .push(AccountChange::TransactionUpdated(tx));
        }
        for asset in [given.asset_id, received.asset_id] {
            let pair_txs: Vec<&Transaction> = self
                .transactions
                .iter()
                .filter(|t| t.asset_id == asset)
                .collect();
            let (holding, pnl_map) = self.replay_holding(&asset, &pair_txs, invariants)?;
            self.refresh_leaving(&asset, &pnl_map, "");
            if moved || invariants == Invariants::Enforced {
                self.pending_changes
                    .push(AccountChange::HoldingUpserted(holding.clone()));
                self.upsert_holding_in_memory(holding);
            }
        }
        Ok(moved)
    }

    /// Aggregate-root method: applies a pre-built Split transaction to this
    /// account (SPL-020). The transaction must have been built via
    /// `Transaction::split`.
    ///
    /// The cash line cannot be split (SPL-012). The chronological replay applies
    /// the rescale at the split's date and enforces the open-position and
    /// collapse guards (SPL-012/021).
    pub fn apply_split(&mut self, tx: Transaction) -> Result<Transaction> {
        if crate::core::cash::is_cash_asset(&tx.asset_id) {
            return Err(AccountError::SplitOnCashAsset.into());
        }
        self.transactions.push(tx.clone());
        let pair_txs: Vec<&Transaction> = self
            .transactions
            .iter()
            .filter(|t| t.asset_id == tx.asset_id)
            .collect();
        let (holding, _) = match self.recalculate_holding(&tx.asset_id, &pair_txs) {
            Ok(result) => result,
            Err(e) => {
                self.transactions.pop();
                return Err(e);
            }
        };

        self.pending_changes
            .push(AccountChange::TransactionInserted(tx.clone()));
        self.pending_changes
            .push(AccountChange::HoldingUpserted(holding.clone()));
        self.upsert_holding_in_memory(holding);
        Ok(tx)
    }

    /// Applies a management fee deduction to the held asset (FEE-012/023).
    ///
    /// Removes `tx.quantity` shares at zero cost from the (account, asset) holding;
    /// the VWAP numerator is unchanged so the average price concentrates.
    /// No cash leg — the type never enters `replay_cash_holding`.
    /// The `CascadingOversell` guard in `recalculate_holding` catches any deduction
    /// that would drive the holding negative after a chronological replay.
    pub fn apply_management_fee(&mut self, tx: Transaction) -> Result<Transaction> {
        self.deduct_management_fee(tx)
    }

    /// Applies a management fee deduction the application generated on its own (FEE-040):
    /// the same holding mechanics as `apply_management_fee`. A period whose deduction the
    /// account already holds — generated again after a cursor that could not be saved, or by
    /// a schedule created again — is settled: the held deduction is returned and nothing
    /// changes (FEE-048A).
    pub fn apply_generated_management_fee(&mut self, tx: Transaction) -> Result<Transaction> {
        if let Some(held) = self.transactions.iter().find(|held| held.id == tx.id) {
            return Ok(held.clone());
        }
        self.deduct_management_fee(tx)
    }

    fn deduct_management_fee(&mut self, tx: Transaction) -> Result<Transaction> {
        self.transactions.push(tx.clone());
        let pair_txs: Vec<&Transaction> = self
            .transactions
            .iter()
            .filter(|t| t.asset_id == tx.asset_id)
            .collect();
        let (holding, _) = match self.recalculate_holding(&tx.asset_id, &pair_txs) {
            Ok(result) => result,
            Err(e) => {
                self.transactions.pop();
                return Err(e);
            }
        };

        self.pending_changes
            .push(AccountChange::TransactionInserted(tx.clone()));
        self.pending_changes
            .push(AccountChange::HoldingUpserted(holding.clone()));
        self.upsert_holding_in_memory(holding);
        Ok(tx)
    }

    /// `replay_cash_holding` with the insufficient-cash guard set aside (IMP-035A):
    /// the balance may go below zero.
    fn replay_cash_holding_tolerantly(&mut self) {
        let running = self
            .replayed_cash_balance(Invariants::Tolerated)
            .unwrap_or(0);
        // A tolerated replay raises no guard, so it cannot fail.
        let _ = self.upsert_cash_holding(running, Invariants::Tolerated);
    }

    /// Aggregate-root method: applies a pre-built Interest transaction to this
    /// account (INT-023/024). The transaction must have been built via
    /// `Transaction::interest`.
    ///
    /// For a non-cash asset the credited quantity is added at zero cost — the
    /// FreeShares mechanics: the VWAP numerator is unchanged, so the average
    /// price dilutes (INT-024). For the account's Cash Asset the credit goes
    /// through the cash replay instead: push to history, queue the insert, and
    /// re-run `replay_cash_holding` (INT-023 — the balance rises by
    /// `tx.quantity`; no Deposit is recorded). Credit-only, so the replay's
    /// `InsufficientCash` path is unreachable for the interest itself.
    pub fn apply_interest(&mut self, tx: Transaction) -> Result<Transaction> {
        if crate::core::cash::is_cash_asset(&tx.asset_id) {
            // INT-023 — cash-line interest: `replay_cash_holding` is the Cash
            // Holding's sole manager and picks up the Interest credit.
            self.transactions.push(tx.clone());
            self.pending_changes
                .push(AccountChange::TransactionInserted(tx.clone()));
            self.replay_cash_holding()?;
            return Ok(tx);
        }

        // INT-024 — non-cash asset: zero-cost quantity add (FSD-023 mechanics).
        self.transactions.push(tx.clone());
        let pair_txs: Vec<&Transaction> = self
            .transactions
            .iter()
            .filter(|t| t.asset_id == tx.asset_id)
            .collect();
        let (holding, _) = match self.recalculate_holding(&tx.asset_id, &pair_txs) {
            Ok(result) => result,
            Err(e) => {
                self.transactions.pop();
                return Err(e);
            }
        };

        self.pending_changes
            .push(AccountChange::TransactionInserted(tx.clone()));
        self.pending_changes
            .push(AccountChange::HoldingUpserted(holding.clone()));
        self.upsert_holding_in_memory(holding);
        Ok(tx)
    }

    // Cash deposit / withdrawal recording is composed at the application layer
    // (see `AccountService::record_deposit` / `record_withdrawal`) by chaining
    // `Transaction::new_deposit` / `new_withdrawal` (TRX-020) and `apply_deposit`
    // / `apply_withdrawal` (CSH-080). The legacy `Account::record_*` wrappers —
    // which used to live here and return the now-deleted `CashOperationError`
    // composite — survive only as `#[cfg(test)]` test ergonomics helpers (see
    // the `cfg(test)` impl block at the bottom of this file). Production code
    // MUST go through the service.

    /// Replays the cash holding from scratch over every transaction that moves cash
    /// (`cash_effect`; an opening balance moves none, CSH-060), in the order CSH-082 gives.
    /// Raises `InsufficientCash` when a day would end below zero (CSH-080).
    ///
    /// On success, queues a `HoldingUpserted` change and updates `self.holdings` in
    /// memory. CSH-013: the Cash Holding is never deleted here — it persists at
    /// quantity 0 when no cash remains (removed only when the account is deleted).
    ///
    /// Returns a typed `AccountError` rather than `anyhow::Result` because
    /// `InsufficientCash` is the only failure mode and callers benefit from knowing it
    /// statically.
    fn replay_cash_holding(&mut self) -> Result<(), AccountError> {
        if self.cash_aside {
            self.replay_cash_holding_tolerantly();
            return Ok(());
        }
        let running = self.replayed_cash_balance(Invariants::Enforced)?;
        self.upsert_cash_holding(running, Invariants::Enforced)
    }

    /// The cash balance the ledger replays to, walking the cash-affecting transactions day
    /// by day, a day's credits before its debits (CSH-082). `Invariants::Enforced` raises
    /// `InsufficientCash` at the debit a day's cash cannot cover (CSH-080);
    /// `Invariants::Tolerated` lets it.
    fn replayed_cash_balance(&self, invariants: Invariants) -> Result<i64, AccountError> {
        self.cash_replayed(invariants, &[], None)
    }

    /// `replayed_cash_balance` over the ledger without the transactions `left_out` and with
    /// `added`, an amount credited on a date.
    fn cash_replayed(
        &self,
        invariants: Invariants,
        left_out: &[String],
        added: Option<(&str, i64)>,
    ) -> Result<i64, AccountError> {
        // Every transaction that moves cash, `cash_effect` alone saying which, in date order
        // and within a day the credits before the debits, each group in the order entered
        // (CSH-082).
        let mut by_day: Vec<CashStep> = self
            .transactions
            .iter()
            .filter(|transaction| !left_out.contains(&transaction.id))
            .map(|transaction| (transaction, Self::cash_effect(transaction)))
            .filter(|(_, effect)| !matches!(effect, CashEffect::None))
            .map(|(transaction, effect)| CashStep {
                date: &transaction.date,
                out: matches!(effect, CashEffect::Out(_)),
                entered: &transaction.created_at,
                effect,
            })
            .collect();
        if let Some((date, amount)) = added {
            by_day.push(CashStep {
                date,
                out: false,
                entered: "",
                effect: CashEffect::In(amount),
            });
        }
        by_day.sort_by(|a, b| (a.date, a.out, a.entered).cmp(&(b.date, b.out, b.entered)));

        let mut running: i64 = 0;
        for step in by_day {
            match step.effect {
                CashEffect::In(amount) => running = running.saturating_add(amount),
                CashEffect::Out(amount) => {
                    if invariants == Invariants::Enforced && running < amount {
                        return Err(AccountError::InsufficientCash {
                            current_balance_micros: running,
                            currency: self.currency.clone(),
                        });
                    }
                    running = running.saturating_sub(amount);
                }
                CashEffect::None => {}
            }
        }
        Ok(running)
    }

    /// Upserts the Cash Holding at `running` with average_price = 1.0,
    /// total_realized_pnl = 0, last_sold_date = None — invariants from the spec entity
    /// definition. CSH-013 — the Cash Holding persists for the account's lifetime: unlike
    /// other holdings (TRX-034) it is never deleted by transaction cleanup; it stays at
    /// quantity 0 when the account holds no cash and is removed only with the account.
    /// Enforced, the holding is validated like any write; tolerated, an overdrawn
    /// balance is kept as the arithmetic says.
    fn upsert_cash_holding(
        &mut self,
        running: i64,
        invariants: Invariants,
    ) -> Result<(), AccountError> {
        let cash_asset_id = self.cash_asset_id();
        let existing_id = self
            .holdings
            .iter()
            .find(|h| h.asset_id == cash_asset_id)
            .map(|existing| existing.id.clone());
        let holding = match (invariants, existing_id) {
            (Invariants::Enforced, Some(id)) => Holding::with_id(
                id,
                self.id.clone(),
                cash_asset_id,
                running,
                1_000_000,
                0,
                None,
            )?,
            (Invariants::Enforced, None) => {
                Holding::new(self.id.clone(), cash_asset_id, running, 1_000_000, 0, None)?
            }
            (Invariants::Tolerated, id) => Holding::restore(
                id.unwrap_or_else(|| Uuid::new_v4().to_string()),
                self.id.clone(),
                cash_asset_id,
                running,
                1_000_000,
                0,
                None,
            ),
        };
        self.pending_changes
            .push(AccountChange::HoldingUpserted(holding.clone()));
        self.upsert_holding_in_memory(holding);
        Ok(())
    }

    // -------------------------------------------------------------------------
    // Private helpers
    // -------------------------------------------------------------------------

    /// Returns the current quantity for a (account, asset) pair, or 0 if no holding exists.
    fn holding_quantity(&self, asset_id: &str) -> i64 {
        self.holdings
            .iter()
            .find(|h| h.asset_id == asset_id)
            .map(|h| h.quantity)
            .unwrap_or(0)
    }

    /// Upserts a holding in the in-memory list.
    fn upsert_holding_in_memory(&mut self, holding: Holding) {
        if let Some(existing) = self
            .holdings
            .iter_mut()
            .find(|h| h.asset_id == holding.asset_id)
        {
            *existing = holding;
        } else {
            self.holdings.push(holding);
        }
    }

    /// Full chronological recalculation of Holding state and realized P&L for the given
    /// transaction slice (TRX-030, SEL-024, SEL-025, SEL-026, SEL-027, SEL-032).
    ///
    /// Returns `(updated_holding, sell_tx_id → realized_pnl)`.
    /// Returns `AccountError::CascadingOversell` if any sell exceeds running qty.
    fn recalculate_holding(
        &self,
        asset_id: &str,
        transactions: &[&Transaction],
    ) -> Result<(Holding, std::collections::HashMap<String, i64>)> {
        self.replay_holding(asset_id, transactions, Invariants::Enforced)
    }

    /// `recalculate_holding` with the holding invariants either enforced (every write)
    /// or tolerated (a change of method, a day's rows tried): tolerated, a sell beyond the position drives
    /// the quantity negative, a withdrawal beyond the balance overdraws it, and a split on a
    /// closed or collapsing position leaves the quantity as the arithmetic says.
    fn replay_holding(
        &self,
        asset_id: &str,
        transactions: &[&Transaction],
        invariants: Invariants,
    ) -> Result<(Holding, std::collections::HashMap<String, i64>)> {
        self.replay_holding_with_lots(asset_id, transactions, invariants)
            .map(|(holding, pnl_map, _)| (holding, pnl_map))
    }

    /// `replay_holding`, with the lots each transfer out carries (CBM-024).
    fn replay_holding_with_lots(
        &self,
        asset_id: &str,
        transactions: &[&Transaction],
        invariants: Invariants,
    ) -> Result<(
        Holding,
        std::collections::HashMap<String, i64>,
        CarriedByTransfer,
    )> {
        let enforced = invariants == Invariants::Enforced;
        let replayed = Self::replay_pair(transactions, self.cost_basis_method, enforced)?;
        let total_quantity = replayed.quantity;
        let average_price = replayed.average_price;
        let total_realized_pnl = replayed.total_realized_pnl;
        let last_sold_date = replayed.last_sold_date;
        let pnl_map = replayed.pnl_map;
        let carried = replayed.carried;

        // TRX-024C — a holding past what storage holds is refused; tolerated, it stands at it.
        let quantity = match i64::try_from(total_quantity) {
            Ok(quantity) => quantity,
            Err(_) if enforced => return Err(AccountError::QuantityOutOfRange.into()),
            Err(_) => total_quantity.clamp(i64::MIN as i128, i64::MAX as i128) as i64,
        };

        let existing_id = self
            .holdings
            .iter()
            .find(|h| h.asset_id == asset_id)
            .map(|existing| existing.id.clone());
        let holding = match (invariants, existing_id) {
            (Invariants::Enforced, Some(id)) => Holding::with_id(
                id,
                self.id.clone(),
                asset_id.to_string(),
                quantity,
                average_price,
                total_realized_pnl,
                last_sold_date,
            )?,
            (Invariants::Enforced, None) => Holding::new(
                self.id.clone(),
                asset_id.to_string(),
                quantity,
                average_price,
                total_realized_pnl,
                last_sold_date,
            )?,
            // A negative quantity is the inconsistency itself, kept as it stands.
            (Invariants::Tolerated, id) => Holding::restore(
                id.unwrap_or_else(|| Uuid::new_v4().to_string()),
                self.id.clone(),
                asset_id.to_string(),
                quantity,
                average_price,
                total_realized_pnl,
                last_sold_date,
            ),
        };

        Ok((holding, pnl_map, carried))
    }

    /// One (account, asset) pair replayed in chronological order (SEL-024, TRX-036) under
    /// `method` (CBM): its quantity, average price, realized P&L and last sale date, and for
    /// each sale and write-off its realized P&L and for each transfer out the cost it moved, by
    /// id (TRF-020/023). `enforced`, a sale, a fee or a transfer beyond the position, a split on
    /// a closed position or one that collapses it is refused (SEL-030/031, FEE-027,
    /// SPL-012/021); otherwise the arithmetic stands.
    fn replay_pair(
        transactions: &[&Transaction],
        method: CostBasisMethod,
        enforced: bool,
    ) -> Result<ReplayedPair> {
        let mut txs_by_date: Vec<&Transaction> = transactions.to_vec();
        txs_by_date.sort_by(|a, b| a.replay_order(b));
        let mut basis = CostBasis::new(method);
        let mut last_vwap: i64 = 0;
        let mut pnl_map = std::collections::HashMap::new();
        // EXP-026 — what each removal took, lot by lot, under FIFO.
        let mut takes = std::collections::HashMap::new();
        let mut carried = std::collections::HashMap::new();
        let mut total_realized_pnl: i64 = 0;
        let mut last_sold_date: Option<String> = None;
        let beyond =
            |basis: &CostBasis, t: &Transaction| enforced && t.quantity as i128 > basis.quantity();
        for t in &txs_by_date {
            match t.transaction_type {
                // TRX-030/048, TRF-020, CBM-020 — units in at their cost.
                TransactionType::Purchase | TransactionType::OpeningBalance => {
                    basis.acquire(&t.date, t.quantity, t.total_amount)
                }
                // CBM-024 — a transfer in brings the lots it carries, each at its date; one
                // that carries none, one lot dated the transfer.
                // SHX-022 / SHX-023 — a share exchange's received side, the same way.
                TransactionType::TransferIn | TransactionType::ShareExchangeReceived
                    if t.carries_its_lots() =>
                {
                    basis.acquire_carried(&t.carried_lots)
                }
                TransactionType::TransferIn | TransactionType::ShareExchangeReceived => {
                    basis.acquire(&t.date, t.quantity, t.total_amount)
                }
                // TRF-020/023/024, SHX-020 — a transfer out and a share exchange's given side
                // leave at their cost (CBM-022), the cost moved kept in the map under the id;
                // they realize nothing and, leaving nothing held, close the position as a sale
                // does.
                // SHX-020A / SHX-012A — a spin-off's given side takes no units and moves the
                // percentage of the cost, lot by lot under FIFO; the original must still be
                // held at its date. It closes nothing.
                TransactionType::ShareExchangeGiven if t.is_spin_off_given() => {
                    if enforced && basis.quantity() <= 0 {
                        return Err(AccountError::CascadingOversell.into());
                    }
                    let taken = basis.lower(t.spin_off_percentage.unwrap_or(0));
                    if !basis.last_takes().is_empty() {
                        // EXP-026 / SHX-053 — the export's lots: no units taken, the cost
                        // given; the lots carried keep the units held for SHX-023A.
                        let exported = basis
                            .last_takes()
                            .iter()
                            .map(|take| LotTake {
                                quantity: 0,
                                ..take.clone()
                            })
                            .collect();
                        takes.insert(t.id.clone(), exported);
                        carried.insert(
                            t.id.clone(),
                            CarriedLot::taken(basis.last_takes(), taken.cost),
                        );
                    }
                    pnl_map.insert(t.id.clone(), taken.cost);
                }
                TransactionType::TransferOut | TransactionType::ShareExchangeGiven => {
                    if beyond(&basis, t) {
                        return Err(AccountError::CascadingOversell.into());
                    }
                    let taken = basis.take(t.quantity);
                    if !basis.last_takes().is_empty() {
                        takes.insert(t.id.clone(), basis.last_takes().to_vec());
                        carried.insert(
                            t.id.clone(),
                            CarriedLot::taken(basis.last_takes(), taken.cost),
                        );
                    }
                    last_vwap = taken.average_before;
                    pnl_map.insert(t.id.clone(), taken.cost);
                    last_sold_date = Some(t.date.clone());
                }
                // SEL-024, WOF-020/021, CBM-022 — a sale realizes its proceeds minus the cost
                // of what it took; a write-off is a sale with no proceeds.
                TransactionType::Sell | TransactionType::Fraction | TransactionType::WriteOff => {
                    if beyond(&basis, t) {
                        return Err(AccountError::CascadingOversell.into());
                    }
                    let taken = basis.take(t.quantity);
                    if !basis.last_takes().is_empty() {
                        takes.insert(t.id.clone(), basis.last_takes().to_vec());
                    }
                    last_vwap = taken.average_before;
                    let pnl = t.total_amount - taken.cost;
                    pnl_map.insert(t.id.clone(), pnl);
                    total_realized_pnl = total_realized_pnl.saturating_add(pnl);
                    // The replay runs in date order: the sale at hand is the latest so far.
                    last_sold_date = Some(t.date.clone());
                }
                // The cash line is replayed on its own (CSH-013); a Dividend never affects
                // the paying asset's holding (DIV-024).
                TransactionType::Deposit
                | TransactionType::Withdrawal
                | TransactionType::Dividend => {}
                // SHX-021 — a share exchange's cash part moves neither the quantity nor the
                // cost; its realized result, set when the exchange is placed, counts as a
                // sale's (SEL-024).
                TransactionType::ShareExchangeCash => {
                    total_realized_pnl =
                        total_realized_pnl.saturating_add(t.realized_pnl.unwrap_or(0));
                }
                // FSD-022/023, INT-024, CBM-020 — units in at no cost: the average dilutes.
                TransactionType::FreeShares | TransactionType::Interest => {
                    basis.acquire_free(&t.date, t.quantity)
                }
                // FEE-023/027, CBM-023 — units out at no cost: the average concentrates; a fee
                // that finds fewer units than it removes is a downstream oversell.
                TransactionType::ManagementFee => {
                    if beyond(&basis, t) {
                        return Err(AccountError::CascadingOversell.into());
                    }
                    last_vwap = basis.shrink(t.quantity);
                }
                // SPL-020, CBM-025 — the quantity rescales by the factor, the cost kept; no
                // split on a closed position, none that floors an open one to zero.
                TransactionType::Split => {
                    if enforced && basis.quantity() == 0 {
                        return Err(AccountError::ClosedPosition.into());
                    }
                    if enforced && basis.quantity() * t.factor() as i128 / MICRO == 0 {
                        return Err(AccountError::SplitCollapsesPosition.into());
                    }
                    basis.split(t.factor());
                }
            }
        }
        // SEL-026 / TRX-040 / CBM-027 — at zero, the average price before the last removal.
        Ok(ReplayedPair {
            quantity: basis.quantity(),
            average_price: basis.average_price().unwrap_or(last_vwap),
            total_realized_pnl,
            last_sold_date,
            pnl_map,
            basis,
            takes,
            carried,
        })
    }

    /// FEE-022a — the held quantity of `asset_id` as of `date`, reconstructed from
    /// this account's transactions (read-only replay; mirrors `holding_snapshot_as_of`).
    pub fn holding_quantity_as_of(&self, asset_id: &str, date: &str) -> i64 {
        Self::quantity_held_as_of(&self.transactions, asset_id, date)
    }

    /// FEE-028 — what a one-off management fee removes when it is entered as the quantity
    /// `asset_id` should hold after it, as of `date`: the held quantity minus the resulting
    /// one, exactly. Rejects a date outside the transaction bounds (TRX-020) before
    /// replaying, then a resulting quantity below zero or not strictly below the held
    /// quantity.
    pub fn management_fee_removal(
        &self,
        asset_id: &str,
        date: &str,
        resulting_quantity: i64,
    ) -> StdResult<ManagementFeeRemoval, AccountError> {
        Transaction::validate_date(date)?;
        if resulting_quantity < 0 {
            return Err(AccountError::ResultingQuantityNegative);
        }
        let held_quantity = self.holding_quantity_as_of(asset_id, date);
        if resulting_quantity >= held_quantity {
            return Err(AccountError::ResultingQuantityNotBelowHeld { held_quantity });
        }
        let removed_quantity = held_quantity - resulting_quantity;
        let percent_micros =
            (removed_quantity as i128 * 100_000_000 / held_quantity as i128) as i64;
        Ok(ManagementFeeRemoval {
            held_quantity,
            removed_quantity,
            percent_micros,
        })
    }

    /// TDI-010 — Reconstructs an asset holding's quantity and VWAP average cost
    /// as of `as_of` by replaying only the transactions (for `asset_id`) dated on
    /// or before that date. A read-only valuation over already-validated history,
    /// so it omits the oversell / insufficient-cash guards of
    /// `recalculate_holding` (TDI-013); the VWAP accumulation is otherwise the
    /// same (TRX-040 / SEL-026). `as_of` must be an ISO `YYYY-MM-DD` string for the
    /// lexicographic date cut-off to be correct (validated by the caller).
    pub fn holding_snapshot_as_of(
        transactions: &[Transaction],
        asset_id: &str,
        as_of: &str,
        method: CostBasisMethod,
    ) -> HoldingSnapshot {
        // The cash line has one computation, over every transaction of the account that
        // moves cash; its unit is its own, so its average price is 1. Like every as-of
        // read it reports 0 for a negative balance.
        if crate::core::cash::is_cash_asset(asset_id) {
            return HoldingSnapshot {
                quantity: Self::cash_balance_as_of(transactions, as_of),
                average_price: 1_000_000,
            };
        }
        let reconstruction = Self::reconstruct_holding_as_of(transactions, asset_id, as_of, method);
        HoldingSnapshot {
            quantity: reconstruction.quantity,
            average_price: reconstruction.average_price,
        }
    }

    /// Full point-in-time reconstruction of a non-cash holding as of `as_of`: quantity,
    /// VWAP average cost, cumulative realized P&L, and the most recent sell date —
    /// replayed from the asset's transactions dated on or before that date. A
    /// read-only valuation over already-validated history, so it omits the
    /// oversell / insufficient-cash guards of `recalculate_holding`; the VWAP
    /// accumulation and realized-P&L formula are otherwise the same (TRX-040 /
    /// SEL-024 / SEL-026). `as_of` must be an ISO `YYYY-MM-DD` string for the
    /// lexicographic date cut-off to be correct (validated by the caller).
    pub(crate) fn reconstruct_holding_as_of(
        transactions: &[Transaction],
        asset_id: &str,
        as_of: &str,
        method: CostBasisMethod,
    ) -> HoldingAsOfReconstruction {
        let txs: Vec<&Transaction> = transactions
            .iter()
            .filter(|t| t.asset_id == asset_id && t.date.as_str() <= as_of)
            .collect();
        let replayed = match Self::replay_pair(&txs, method, false) {
            Ok(replayed) => replayed,
            // Tolerated, the replay refuses nothing.
            Err(_) => return HoldingAsOfReconstruction::default(),
        };
        HoldingAsOfReconstruction {
            // A read-only replay over already-validated history never goes negative;
            // clamp defensively so internally-inconsistent stored data can never
            // surface a negative quantity (the field contract is "0 when not held").
            quantity: replayed.quantity.clamp(0, i64::MAX as i128) as i64,
            average_price: replayed.average_price,
            total_realized_pnl: replayed.total_realized_pnl,
            last_sold_date: replayed.last_sold_date,
        }
    }

    /// CBM-034 — the lots of the account's holding of `asset_id`, every one, oldest first;
    /// none under the weighted average. Nothing is refused.
    pub fn lots_of(&self, asset_id: &str) -> Vec<HoldingLot> {
        // CBM-034A — the cash line is its own unit: it has no lot.
        if crate::core::cash::is_cash_asset(asset_id) {
            return Vec::new();
        }
        let pair: Vec<&Transaction> = self
            .transactions
            .iter()
            .filter(|t| t.asset_id == asset_id)
            .collect();
        let replayed = match Self::replay_pair(&pair, self.cost_basis_method, false) {
            Ok(replayed) => replayed,
            // Tolerated, the replay refuses nothing; logged should a guard ever reach it.
            Err(e) => {
                tracing::debug!(target: crate::core::logger::BACKEND, err = ?e, "lots_of: the replay refused");
                return Vec::new();
            }
        };
        replayed
            .basis
            .history()
            .into_iter()
            .map(|lot| HoldingLot {
                acquired_on: lot.acquired_on,
                quantity: crate::shared::domain::quantity::non_cash_quantity_text(
                    lot.acquired.clamp(0, i64::MAX as i128) as i64,
                ),
                cost: (lot.acquired_cost / QUANTITY_UNIT) as i64,
                remaining: crate::shared::domain::quantity::non_cash_quantity_text(
                    lot.quantity.clamp(0, i64::MAX as i128) as i64,
                ),
                free: lot.free,
            })
            .collect()
    }

    /// EXP-026 — for every sale, write-off and transfer out among an account's `transactions`,
    /// under its `method`, the lots it took,
    /// oldest first; none under the weighted average. Nothing is refused.
    pub fn removal_lots_in(
        transactions: &[Transaction],
        method: CostBasisMethod,
    ) -> Vec<RemovalLot> {
        let assets: std::collections::BTreeSet<&str> = transactions
            .iter()
            .filter(|t| !crate::core::cash::is_cash_asset(&t.asset_id))
            .map(|t| t.asset_id.as_str())
            .collect();
        let mut rows = Vec::new();
        for asset_id in assets {
            let pair: Vec<&Transaction> = transactions
                .iter()
                .filter(|t| t.asset_id == asset_id)
                .collect();
            let replayed = match Self::replay_pair(&pair, method, false) {
                Ok(replayed) => replayed,
                // Tolerated, the replay refuses nothing; logged should a guard ever reach it.
                Err(e) => {
                    tracing::debug!(target: crate::core::logger::BACKEND, err = ?e, "removal_lots_in: the replay refused");
                    continue;
                }
            };
            for transaction in &pair {
                for take in replayed.takes.get(&transaction.id).into_iter().flatten() {
                    rows.push(RemovalLot {
                        transaction_id: transaction.id.clone(),
                        asset_id: asset_id.to_string(),
                        acquired_on: take.acquired_on.clone(),
                        quantity: take.quantity.clamp(0, i64::MAX as i128) as i64,
                        cost: (take.cost / QUANTITY_UNIT) as i64,
                        free: take.free,
                    });
                }
            }
        }
        rows
    }

    /// CBM-026 — the quantity of `asset_id` held as of `as_of`, which no method changes.
    pub(crate) fn quantity_held_as_of(
        transactions: &[Transaction],
        asset_id: &str,
        as_of: &str,
    ) -> i64 {
        Self::reconstruct_holding_as_of(transactions, asset_id, as_of, CostBasisMethod::default())
            .quantity
    }

    /// DIV-011 — whether the asset was held on `date` or before it: a dividend is paid days
    /// to months after the date that gave the right to it, so a position sold in between
    /// still receives it. What first brings a quantity in is a purchase, an opening balance
    /// or a transfer in.
    pub(crate) fn held_on_or_before(
        transactions: &[Transaction],
        asset_id: &str,
        date: &str,
    ) -> bool {
        transactions
            .iter()
            .filter(|t| {
                t.asset_id == asset_id
                    && matches!(
                        t.transaction_type,
                        TransactionType::Purchase
                            | TransactionType::OpeningBalance
                            | TransactionType::TransferIn
                            | TransactionType::ShareExchangeReceived
                    )
            })
            .any(|t| t.date.as_str() <= date)
    }

    /// DIV-011 — the dividends of `asset_id` dated before the account first held it.
    pub(crate) fn dividends_before_holding(
        &self,
        asset_id: &str,
    ) -> std::collections::BTreeSet<String> {
        self.transactions
            .iter()
            .filter(|t| {
                t.asset_id == asset_id
                    && t.transaction_type == TransactionType::Dividend
                    && !Self::held_on_or_before(&self.transactions, asset_id, &t.date)
            })
            .map(|t| t.id.clone())
            .collect()
    }

    /// DIV-040 — a change is refused when it leaves a dividend of `asset_id` dated before
    /// the asset was first held; one `already` so before the change does not refuse it.
    pub(crate) fn ensure_dividends_follow_holding(
        &self,
        asset_id: &str,
        already: &std::collections::BTreeSet<String>,
    ) -> StdResult<(), AccountError> {
        if self.dividends_before_holding(asset_id).is_subset(already) {
            Ok(())
        } else {
            Err(AccountError::DividendBeforeHolding)
        }
    }

    /// SHX-010 / SHX-011 — the cash paid in the account's own currency, and the value of the
    /// shares received in it, take a rate of one: any other rate is refused, never replaced.
    pub fn ensure_share_exchange_rates(
        &self,
        entry: &super::share_exchange::ShareExchangeEntry,
    ) -> StdResult<(), AccountError> {
        use super::share_exchange::RATE_OF_ONE;
        let cash_rate = entry.cash_paid.map(|(_, rate)| rate);
        if (entry.given_currency == self.currency && cash_rate.is_some_and(|r| r != RATE_OF_ONE))
            || (entry.received_currency == self.currency && entry.value_rate != RATE_OF_ONE)
        {
            return Err(AccountError::ShareExchangeRateNotOne);
        }
        Ok(())
    }

    /// DIV-022A — a dividend of an asset in `asset_currency` takes a rate of one when the
    /// account shares that currency: any other rate is refused, never replaced.
    pub fn ensure_dividend_rate(
        &self,
        asset_currency: &str,
        exchange_rate: i64,
    ) -> StdResult<(), AccountError> {
        const RATE_OF_ONE: i64 = 1_000_000;
        if self.currency == asset_currency && exchange_rate != RATE_OF_ONE {
            return Err(AccountError::DividendRateNotOne);
        }
        Ok(())
    }

    /// The cash a transaction moves on the account's cash line: Deposit / Sell / Dividend
    /// bring in their total, Withdrawal / Purchase take out theirs, a cash transfer's sides
    /// bring in and take out theirs (TRF-073), interest on the cash line brings in its
    /// quantity (INT-023); every other type moves no cash (SPL-010).
    pub(crate) fn cash_effect(transaction: &Transaction) -> CashEffect {
        match transaction.transaction_type {
            // SHX-021 — a share exchange's cash part credits what was paid.
            TransactionType::Deposit
            | TransactionType::Sell
            | TransactionType::Fraction
            | TransactionType::Dividend
            | TransactionType::ShareExchangeCash => CashEffect::In(transaction.total_amount),
            TransactionType::Withdrawal | TransactionType::Purchase => {
                CashEffect::Out(transaction.total_amount)
            }
            // TRF-073 — a cash transfer in is a credit and a cash transfer out a debit; a
            // transfer of any other asset moves no cash (TRF-020).
            TransactionType::TransferIn if transaction.is_cash_transfer_side() => {
                CashEffect::In(transaction.total_amount)
            }
            TransactionType::TransferOut if transaction.is_cash_transfer_side() => {
                CashEffect::Out(transaction.total_amount)
            }
            // INT-023 — interest on the cash line credits the balance by `quantity`;
            // interest on a non-cash asset never touches cash.
            TransactionType::Interest
                if crate::core::cash::is_cash_asset(&transaction.asset_id) =>
            {
                CashEffect::In(transaction.quantity)
            }
            TransactionType::Interest
            | TransactionType::OpeningBalance
            | TransactionType::FreeShares
            | TransactionType::ManagementFee
            | TransactionType::Split
            | TransactionType::WriteOff
            | TransactionType::TransferOut
            | TransactionType::TransferIn
            | TransactionType::ShareExchangeGiven
            | TransactionType::ShareExchangeReceived => CashEffect::None,
        }
    }

    /// Cash balance as of `as_of_date` (inclusive), reconstructed from the cash effect of
    /// each transaction (`cash_effect`). ISO `YYYY-MM-DD` dates compare lexicographically,
    /// so a string cut-off matches the chronological one. Clamped at 0. A read-only
    /// valuation over already-validated history, mirroring the placement of
    /// `reconstruct_holding_as_of`.
    pub(crate) fn cash_balance_as_of(transactions: &[Transaction], as_of_date: &str) -> i64 {
        let mut balance: i128 = 0;
        for transaction in transactions {
            if transaction.date.as_str() > as_of_date {
                continue;
            }
            balance += Self::cash_effect(transaction).signed() as i128;
        }
        let value = balance.max(0);
        debug_assert!(
            value <= i64::MAX as i128 && value >= i64::MIN as i128,
            "cash_balance_as_of overflows i64: {value}"
        );
        value as i64
    }

    /// TRX-066 — an opening balance checked as recording it would be, nothing written
    /// (CSH-061, TRX-044, TRX-045, TRX-046). Returns what the user should know about it.
    pub fn preview_opening_balance(
        asset_id: &str,
        date: &str,
        quantity: i64,
        total_cost: i64,
    ) -> StdResult<OpeningBalanceNotice, AccountError> {
        // CSH-061 — the cash line is never seeded via an opening balance; a
        // cash-line OpeningBalance would count as a typed-cost flow in the
        // performance bridge while contributing nothing to end value.
        if crate::core::cash::is_cash_asset(asset_id) {
            return Err(AccountError::OpeningBalanceOnCashAsset);
        }
        Transaction::ensure_quantity(quantity)?;
        // TRX-045 — a zero-cost position is valid (e.g. a mined / gifted /
        // airdropped asset seeded as a starting position); only a negative
        // total cost is rejected.
        let (unit_price, _) = Self::derive_opening_balance_from_total(total_cost, quantity)?;
        // TRX-020 — the draft refuses what recording would: a figure past the limit.
        Transaction::ensure_amount(total_cost)?;
        Transaction::ensure_amount(unit_price)?;
        Transaction::validate_date(date)?;
        Ok(OpeningBalanceNotice {
            zero_cost: total_cost == 0,
        })
    }

    /// DIV-040 — a dividend's total in account currency: its amount at the exchange rate,
    /// rounded down.
    fn dividend_total(amount: i64, exchange_rate: i64) -> i64 {
        // Saturated, never wrapped: a total past the limit is refused (TRX-020).
        crate::shared::domain::amount::saturate(
            (amount as i128 * exchange_rate as i128) / 1_000_000,
        )
    }

    /// TRX-062 / DIV-040 — the total a corrected dividend would record, validated as
    /// recording it would be; nothing is written. `amount` is the dividend's amount in the
    /// asset's currency, which a correction carries as its quantity.
    pub fn preview_dividend_correction(
        date: &str,
        amount: i64,
        unit_price: i64,
        exchange_rate: i64,
        fees: i64,
    ) -> StdResult<i64, AccountError> {
        let total = Self::dividend_total(amount, exchange_rate);
        Transaction::validate(
            &TransactionType::Dividend,
            date,
            amount,
            unit_price,
            exchange_rate,
            fees,
            total,
        )?;
        Ok(total)
    }

    /// CSH-062 — a purchase or a sale is never recorded on a Cash Asset: cash moves by a
    /// Deposit or a Withdrawal. Recording and the draft check both ask here.
    pub fn ensure_tradable(asset_id: &str) -> StdResult<(), AccountError> {
        if crate::core::cash::is_cash_asset(asset_id) {
            return Err(AccountError::TradeOnCashAsset);
        }
        Ok(())
    }

    /// TRX-062 — the unit price and total a purchase or sale would record from what the
    /// user entered, validated as recording it would be (TRX-020, TRX-026, TRX-060,
    /// SEL-023, SEL-050). Returns `(unit_price, total_amount)`; nothing is written.
    pub fn preview_trade(
        transaction_type: TransactionType,
        date: &str,
        quantity: i64,
        entered: EnteredAmount,
    ) -> StdResult<(i64, i64), AccountError> {
        Transaction::validate_date(date)?;
        if quantity <= 0 {
            return Err(AccountError::QuantityNotPositive);
        }
        let sell = matches!(
            transaction_type,
            TransactionType::Sell | TransactionType::Fraction
        );
        let (exchange_rate, fees) = match entered {
            EnteredAmount::UnitPrice {
                exchange_rate,
                fees,
                ..
            }
            | EnteredAmount::Total {
                exchange_rate,
                fees,
                ..
            } => (exchange_rate, fees),
        };
        if fees < 0 {
            return Err(AccountError::FeesNegative);
        }
        if exchange_rate <= 0 {
            return Err(AccountError::ExchangeRateNotPositive);
        }
        let (unit_price, total_amount) = match (entered, sell) {
            (EnteredAmount::UnitPrice { unit_price, .. }, false) => (
                unit_price,
                Self::compute_purchase_total(quantity, unit_price, exchange_rate, fees),
            ),
            (EnteredAmount::UnitPrice { unit_price, .. }, true) => (
                unit_price,
                Self::compute_sell_total(quantity, unit_price, exchange_rate, fees),
            ),
            (EnteredAmount::Total { total, .. }, false) => {
                Self::derive_purchase_from_total(total, quantity, exchange_rate, fees)?
            }
            (EnteredAmount::Total { total, .. }, true) => {
                Self::derive_sell_from_total(total, quantity, exchange_rate, fees)?
            }
        };
        Transaction::validate(
            &transaction_type,
            date,
            quantity,
            unit_price,
            exchange_rate,
            fees,
            total_amount,
        )?;
        Ok((unit_price, total_amount))
    }

    /// Computes total_amount for a Purchase (TRX-026).
    /// Formula: floor(floor(qty × price / QUANTITY_UNIT) × rate / MICRO) + fees
    pub fn compute_purchase_total(
        quantity: i64,
        unit_price: i64,
        exchange_rate: i64,
        fees: i64,
    ) -> i64 {
        let qty = quantity as i128;
        let price = unit_price as i128;
        let rate = exchange_rate as i128;
        // Saturated, never wrapped: a total past i64 is refused as past the limit (TRX-020).
        crate::shared::domain::amount::saturate(
            (qty.saturating_mul(price) / QUANTITY_UNIT).saturating_mul(rate) / MICRO + fees as i128,
        )
    }

    /// Computes total_amount for a Sell (SEL-023).
    /// Formula: floor(floor(qty × price / QUANTITY_UNIT) × rate / MICRO) - fees
    pub fn compute_sell_total(
        quantity: i64,
        unit_price: i64,
        exchange_rate: i64,
        fees: i64,
    ) -> i64 {
        let qty = quantity as i128;
        let price = unit_price as i128;
        let rate = exchange_rate as i128;
        crate::shared::domain::amount::saturate(
            (qty.saturating_mul(price) / QUANTITY_UNIT).saturating_mul(rate) / MICRO - fees as i128,
        )
    }

    /// Derives the unit price implied by a user-entered all-in total (TRX-060, SEL-050).
    /// Formula: round((securities_amount × MICRO × QUANTITY_UNIT) / (quantity × exchange_rate)),
    /// rounding half up. `securities_amount` is the account-currency micro-amount
    /// attributable to the securities themselves — `total − fees` for a purchase,
    /// `total + fees` for a sell — and is never negative in a transaction that is
    /// recorded: a total below its fees and negative fees are rejected (TRX-060, SEL-020).
    fn derive_unit_price_from_total(
        securities_amount: i128,
        quantity: i64,
        exchange_rate: i64,
    ) -> StdResult<i64, AccountError> {
        if quantity <= 0 {
            return Err(AccountError::QuantityNotPositive);
        }
        if exchange_rate <= 0 {
            return Err(AccountError::ExchangeRateNotPositive);
        }
        let numerator = securities_amount * MICRO * QUANTITY_UNIT;
        let denominator = quantity as i128 * exchange_rate as i128;
        let rounded = (numerator + denominator / 2) / denominator;
        // TRX-020 — no larger than the largest amount.
        if rounded > crate::shared::domain::amount::LARGEST_AMOUNT as i128 {
            return Err(AccountError::UnitPriceOutOfRange);
        }
        i64::try_from(rounded).map_err(|_| AccountError::UnitPriceOutOfRange)
    }

    /// TRX-060 / TRX-061 — validates a typed all-in purchase total (strictly
    /// positive, covers the fees) and derives the unit price from its securities
    /// part (`total − fees`). Returns `(unit_price, total_amount)`.
    fn derive_purchase_from_total(
        total: i64,
        quantity: i64,
        exchange_rate: i64,
        fees: i64,
    ) -> StdResult<(i64, i64), AccountError> {
        if total <= 0 {
            return Err(AccountError::TotalAmountNotPositive);
        }
        if total < fees {
            return Err(AccountError::TotalAmountBelowFees);
        }
        let unit_price = Self::derive_unit_price_from_total(
            total as i128 - fees as i128,
            quantity,
            exchange_rate,
        )?;
        Ok((unit_price, total))
    }

    /// SEL-050 / SEL-051 — validates typed net sell proceeds (strictly positive)
    /// and derives the unit price with the fees added back (`total + fees`).
    /// Returns `(unit_price, total_amount)`.
    fn derive_sell_from_total(
        total: i64,
        quantity: i64,
        exchange_rate: i64,
        fees: i64,
    ) -> StdResult<(i64, i64), AccountError> {
        if total <= 0 {
            return Err(AccountError::TotalAmountNotPositive);
        }
        let unit_price = Self::derive_unit_price_from_total(
            total as i128 + fees as i128,
            quantity,
            exchange_rate,
        )?;
        Ok((unit_price, total))
    }

    /// TRX-047 — an opening balance's unit price from its total cost:
    /// `floor(total_cost × QUANTITY_UNIT / quantity)`; a negative total cost (TRX-045) and a
    /// non-positive quantity (TRX-044) are rejected.
    /// Returns `(unit_price, total_cost)`.
    fn derive_opening_balance_from_total(
        total_cost: i64,
        quantity: i64,
    ) -> StdResult<(i64, i64), AccountError> {
        if quantity <= 0 {
            return Err(AccountError::QuantityNotPositive);
        }
        if total_cost < 0 {
            return Err(AccountError::InvalidTotalCost);
        }
        // Saturated, never wrapped: a unit price past the limit is refused (TRX-020).
        Ok((
            crate::shared::domain::amount::saturate(
                total_cost as i128 * QUANTITY_UNIT / quantity as i128,
            ),
            total_cost,
        ))
    }

    /// Computes total_amount for an OpeningBalance correction (TRX-051).
    /// Formula: floor(qty × unit_price / QUANTITY_UNIT) — no exchange_rate factor.
    fn compute_opening_balance_total(quantity: i64, unit_price: i64) -> i64 {
        crate::shared::domain::amount::saturate(
            quantity as i128 * unit_price as i128 / QUANTITY_UNIT,
        )
    }

    /// SPL-062 — what a split of `factor` on `date` would make of an asset's position:
    /// the holding as of that date, then the same once a copy of the account has applied
    /// the split as recording does. Refused as recording refuses. Changes nothing.
    pub fn preview_split(
        &self,
        asset_id: &str,
        date: &str,
        factor: i64,
    ) -> Result<StockSplitPosition> {
        let split = Transaction::split(
            self.id.clone(),
            asset_id.to_string(),
            date.to_string(),
            factor,
            None,
        )?;
        let before = Self::holding_snapshot_as_of(
            &self.transactions,
            asset_id,
            date,
            self.cost_basis_method,
        );
        let mut replayed = self.clone();
        replayed.apply_split(split)?;
        // TRX-020 — refused as recording refuses a split whose average passes the limit.
        replayed.written_figures_within_limit()?;
        let after = Self::holding_snapshot_as_of(
            &replayed.transactions,
            asset_id,
            date,
            self.cost_basis_method,
        );
        Ok(StockSplitPosition {
            old_quantity: before.quantity,
            old_average_price: before.average_price,
            new_quantity: after.quantity,
            new_average_price: after.average_price,
        })
    }

    /// TDI-030 — the gain a sale would realize against a position held at `average_price`:
    /// the figure recording it computes (SEL-024), from the same rule.
    pub fn preview_realized_pnl(total_sell_amount: i64, average_price: i64, quantity: i64) -> i64 {
        Self::compute_realized_pnl(total_sell_amount, average_price, quantity)
    }

    /// Computes realized P&L for a sell (SEL-024).
    /// realized_pnl = total_sell_amount - floor(vwap_before_sell × sold_quantity / QUANTITY_UNIT)
    fn compute_realized_pnl(
        total_sell_amount: i64,
        vwap_before_sell: i64,
        sold_quantity: i64,
    ) -> i64 {
        // Held at i64's end, never wrapped, so a P&L past the limit is refused (TRX-020).
        let cost_basis = vwap_before_sell as i128 * sold_quantity as i128 / QUANTITY_UNIT;
        crate::shared::domain::amount::saturate(total_sell_amount as i128 - cost_basis)
    }

    fn validate_currency(currency: &str) -> StdResult<(), AccountError> {
        if Currency::from_str(currency).is_err() {
            return Err(AccountError::InvalidCurrency {
                currency: currency.to_string(),
            });
        }
        Ok(())
    }
}

/// Interface for account persistence.
#[cfg_attr(test, mockall::automock)]
#[async_trait]
pub trait AccountRepository: Send + Sync {
    /// Fetches all accounts.
    async fn get_all(&self) -> Result<Vec<Account>>;
    /// Fetches an account by its ID.
    async fn get_by_id(&self, id: &str) -> Result<Option<Account>>;
    /// Finds an account by name (case-insensitive, R3).
    async fn find_by_name(&self, name: &str, profile_id: &str) -> Result<Option<Account>>;
    /// `find_by_name` inside `unit`, seeing what it wrote (ADR-006).
    async fn find_by_name_in(
        &self,
        unit: &mut UnitOfWork,
        name: &str,
        profile_id: &str,
    ) -> Result<Option<Account>>;
    /// Persists a new account.
    async fn create(&self, account: Account) -> Result<Account>;
    /// ACC-025 — persists a new account with its pending changes (its cash line) and, when an
    /// agent created it, its mark (AGT-068), inside `unit`, committed with it (ADR-006).
    async fn create_in(
        &self,
        unit: &mut UnitOfWork,
        account: &mut Account,
        mark: Option<AgentRecording>,
    ) -> Result<()>;
    /// AGT-068 — the mark of every account an agent created on this computer, by account id.
    async fn agent_creations(&self) -> Result<Vec<(String, AgentRecording)>>;
    /// Updates an existing account.
    async fn update(&self, account: Account) -> Result<Account>;
    /// Permanently deletes an account inside `unit`, its holdings cascading with it (ACC-005,
    /// ADR-006).
    async fn delete_in(&self, unit: &mut UnitOfWork, id: &str) -> Result<()>;
    /// ACC-060 — archives the account while no holding of it has a quantity above zero,
    /// checked in the statement that writes; whether it did.
    async fn archive_if_empty(&self, id: &str) -> Result<bool>;
    /// ACC-063 — unarchives the account.
    async fn unarchive(&self, id: &str) -> Result<()>;
    /// Loads the full aggregate: account + all holdings + all transactions (ordered by date, created_at).
    async fn get_with_holdings_and_transactions(&self, id: &str) -> Result<Option<Account>>;
    /// Atomically applies all pending changes accumulated by aggregate operations.
    /// Clears `pending_changes` on the aggregate after a successful commit.
    async fn save(&self, account: &mut Account) -> Result<()>;
    /// Persists the pending changes of every account in `accounts` in one database
    /// transaction: all of them or none (TRF-020, TRF-025, TRF-040).
    /// One repository writing several aggregates of its own, not a use case opening a
    /// transaction across contexts (`docs/ddd-divergences.md` § 17).
    async fn save_all<'a>(&self, accounts: &mut [&'a mut Account]) -> Result<()>;
    /// `save_all` inside `unit`, committed with it (ADR-006).
    async fn save_all_in<'a>(
        &self,
        unit: &mut UnitOfWork,
        accounts: &mut [&'a mut Account],
    ) -> Result<()>;
    /// `save_all`, every transaction of `marked` marked with `mark` in the same write
    /// (AGT-045, AGT-049): the transactions and their marks exist together or not at all.
    async fn save_all_marked<'a>(
        &self,
        accounts: &mut [&'a mut Account],
        marked: &[String],
        mark: &AgentRecording,
    ) -> Result<()>;
    /// `save_all`, the fee catch-up cursor moved to `position` in the same write (FEE-043): a
    /// generated deduction and the cursor that passes it exist together or not at all.
    async fn save_all_with_cursor<'a>(
        &self,
        accounts: &mut [&'a mut Account],
        position: &FeeCatchUpPosition,
    ) -> Result<()>;
    /// The accounts holding a part of the transfer `transfer_id`, sending side first.
    async fn transfer_accounts(&self, transfer_id: &str) -> Result<Vec<String>>;
    /// SHX entity — the account holding the parts of the share exchange `share_exchange_id`,
    /// or none.
    async fn share_exchange_account(&self, share_exchange_id: &str) -> Result<Option<String>>;

    /// PFL-012 / PFL-014 — the identifier of the profile in use.
    async fn profile_in_use(&self) -> Result<String>;
    /// PFL-021 — the profile a new account goes into: `given` when it exists, the profile in use
    /// when none is given (PFL-012, PFL-014); `None` for an unknown `given`.
    async fn profile_for_new_account(&self, given: Option<String>) -> Result<Option<String>>;
}

/// Test-only convenience helpers for cash recording. Production code composes
/// the same logic at the application layer (`AccountService::record_deposit` /
/// `record_withdrawal`); these helpers exist purely so existing tests can
/// continue to call `acc.record_deposit(...)` without spelling out the
/// factory + apply two-step on every line. They return `AccountError`
/// directly (the only possible non-input failure source on valid test data);
/// factory failures are `.expect()`-ed since test inputs are assumed valid.
#[cfg(test)]
impl Account {
    /// Test-only helper mirroring the legacy production wrapper. `pub(crate)`
    /// so non-test code in other crates can never accidentally call it.
    /// Tests passing `amount <= 0` will panic via the factory's
    /// `AmountNotPositive` (caught by `.expect()`); to assert that error type
    /// directly, call `Transaction::new_deposit` instead of this helper.
    pub(crate) fn record_deposit(
        &mut self,
        date: String,
        amount: i64,
        note: Option<String>,
    ) -> StdResult<Transaction, AccountError> {
        let tx =
            Transaction::new_deposit(self.id.clone(), self.cash_asset_id(), date, amount, note)
                .expect("test transaction inputs must be valid");
        self.apply_deposit(tx)
    }

    /// Test-only helper mirroring the legacy production wrapper. See
    /// `record_deposit` for the panic-on-invalid-input contract.
    pub(crate) fn record_withdrawal(
        &mut self,
        date: String,
        amount: i64,
        note: Option<String>,
    ) -> StdResult<Transaction, AccountError> {
        let tx =
            Transaction::new_withdrawal(self.id.clone(), self.cash_asset_id(), date, amount, note)
                .expect("test transaction inputs must be valid");
        self.apply_withdrawal(tx)
    }
}

#[cfg(test)]
#[path = "management_fee_tests.rs"]
mod management_fee_tests;

#[cfg(test)]
#[path = "account_tests.rs"]
mod tests;

/// An account holding two assets, an inconsistent ledger, and the day an as-of read stops on:
/// what the tests of one asset in one account do not see.
#[cfg(test)]
#[path = "account_two_asset_and_inconsistent_ledger_tests.rs"]
mod two_asset_and_inconsistent_ledger_tests;

#[cfg(test)]
#[path = "account_preview_trade_tests.rs"]
mod preview_trade_tests;

#[cfg(test)]
#[path = "account_write_off_tests.rs"]
mod write_off_tests;

#[cfg(test)]
#[path = "account_carried_lots_tests.rs"]
mod carried_lots_tests;
