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
use sqlx::SqliteConnection;
use std::collections::BTreeSet;
use std::result::Result as StdResult;
use std::str::FromStr;
use uuid::Uuid;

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
/// wrapped, so a cost past the limit is refused as one (SYN-034).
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
    /// portfolio's; read as absent from a change written before it existed.
    #[serde(default)]
    pub country: Option<String>,
    /// ACC-043 — the identifier of the tax wrapper the account sits in (ACC-040).
    #[serde(default)]
    pub wrapper: Option<String>,
    /// CBM-010 — how the account sets the cost of the units that leave it; read as the
    /// weighted average from a change written before it existed (CBM-012).
    #[serde(default)]
    pub cost_basis_method: CostBasisMethod,
    /// PFL-010 — the profile the account belongs to; read as the default profile from a
    /// change written before profiles existed (PFL-060).
    #[serde(default = "default_profile_id")]
    pub profile_id: String,
    /// ACC-050 — whose name the account is in: free text, none when unset; read as none from a
    /// change written before it existed (SYN-035). No figure reads it (ACC-052).
    #[serde(default)]
    pub holder: Option<String>,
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
            holdings,
            transactions,
            pending_changes: Vec::new(),
            cash_aside: false,
        }
    }

    /// ACC-041/043 — the account with its country and wrapper, both optional: a country is two
    /// upper-case letters; a wrapper is one the lists hold, for an account of any country, or
    /// `stored_wrapper` — the one the account already has, kept though this device's lists do
    /// not know it (ACC-040). A blank value is none.
    pub fn classified(
        mut self,
        country: Option<String>,
        wrapper: Option<String>,
        stored_wrapper: Option<&str>,
    ) -> StdResult<Self, AccountError> {
        let country = country
            .map(|country| country.trim().to_string())
            .filter(|country| !country.is_empty());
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

    /// SYN-034 — every figure the pending changes would store, those the replay computes
    /// included (a realized P&L, a cost moved, a unit cost), within what every device reads.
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
        operations.sort_by(|a, b| (&b.date, &b.created_at).cmp(&(&a.date, &a.created_at)));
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
                    t.id != tx_id
                        && t.asset_id == asset_id
                        && (t.date < updated_tx.date
                            || (t.date == updated_tx.date && t.created_at < updated_tx.created_at))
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

    /// The parts of the transfer `transfer_id` this account holds, in replay order.
    pub fn transfer_parts(&self, transfer_id: &str) -> Vec<&Transaction> {
        self.transactions
            .iter()
            .filter(|t| t.transfer_id.as_deref() == Some(transfer_id))
            .collect()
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

    /// TRF-072 / TRF-074 — places the side of the cash transfer `transfer_id` this account
    /// holds: `side` replaces the one it had here, whose identity it keeps (none for a new
    /// transfer). The cash is replayed under the guard, the side a debit or a credit of its
    /// day (TRF-073); a refusal leaves the account as it was. Returns the side as placed.
    pub fn place_cash_transfer_side(
        &mut self,
        transfer_id: &str,
        mut side: Transaction,
    ) -> StdResult<Transaction, AccountError> {
        let before = self.transactions.clone();
        let mut replaced = self
            .transfer_parts(transfer_id)
            .into_iter()
            .map(|part| (part.id.clone(), part.created_at.clone()));
        let kept = replaced.next();
        let dropped: Vec<String> = replaced.map(|(id, _)| id).collect();
        let corrected = kept.is_some();
        if let Some((id, created_at)) = kept {
            side.id = id;
            side.created_at = created_at;
        }
        self.transactions
            .retain(|t| t.transfer_id.as_deref() != Some(transfer_id));
        self.transactions.push(side.clone());
        if let Err(refusal) = self.replay_cash_holding() {
            self.transactions = before;
            return Err(refusal);
        }
        self.pending_changes
            .extend(dropped.into_iter().map(AccountChange::TransactionDeleted));
        self.pending_changes.push(if corrected {
            AccountChange::TransactionUpdated(side.clone())
        } else {
            AccountChange::TransactionInserted(side.clone())
        });
        Ok(side)
    }

    /// TRF-020/021/030 — places the parts of a transfer this account holds: `parts` replace
    /// those `transfer_id` had here (none for a new transfer). A part whose id it had is
    /// updated, a new one inserted, one no longer among `parts` deleted. The holding is
    /// replayed with the invariants enforced — what is held at each later date stays held
    /// (TRF-010, TRF-012, TRF-030) — and each transfer out takes the cost it moves; a
    /// refusal leaves the account as it was. Returns the parts as placed.
    pub fn place_transfer_parts(
        &mut self,
        transfer_id: &str,
        asset_id: &str,
        parts: Vec<Transaction>,
    ) -> Result<Vec<Transaction>> {
        Self::ensure_tradable(asset_id)?;
        let before = self.transactions.clone();
        let previous: Vec<String> = self
            .transfer_parts(transfer_id)
            .iter()
            .map(|t| t.id.clone())
            .collect();
        // TRF-010 / TRF-012 — what a transfer out and its fee take is held just before
        // them, the transfer itself left out.
        let taken: i64 = parts
            .iter()
            .filter(|t| {
                matches!(
                    t.transaction_type,
                    TransactionType::TransferOut | TransactionType::WriteOff
                )
            })
            .map(|t| t.quantity)
            .sum();
        if let Some(date) = parts.first().map(|t| t.date.clone()) {
            if taken > 0 {
                let others: Vec<Transaction> = self
                    .transactions
                    .iter()
                    .filter(|t| t.transfer_id.as_deref() != Some(transfer_id))
                    .cloned()
                    .collect();
                let held = Self::quantity_held_as_of(&others, asset_id, &date);
                Self::ensure_held(held, taken)?;
            }
        }
        let unheld_dividends = self.dividends_before_holding(asset_id);
        self.transactions
            .retain(|t| t.transfer_id.as_deref() != Some(transfer_id));
        self.transactions.extend(parts);
        // DIV-045 — a transfer in moved after a dividend of its asset is refused.
        if let Err(e) = self.ensure_dividends_follow_holding(asset_id, &unheld_dividends) {
            self.transactions = before;
            return Err(e.into());
        }
        let pair_txs: Vec<&Transaction> = self
            .transactions
            .iter()
            .filter(|t| t.asset_id == asset_id)
            .collect();
        let (holding, pnl_map, mut carried) =
            match self.replay_holding_with_lots(asset_id, &pair_txs, Invariants::Enforced) {
                Ok(result) => result,
                Err(e) => {
                    self.transactions = before;
                    return Err(e);
                }
            };
        let mut placed = Vec::new();
        for tx in self
            .transactions
            .iter_mut()
            .filter(|t| t.transfer_id.as_deref() == Some(transfer_id))
        {
            match tx.transaction_type {
                TransactionType::TransferOut => {
                    let cost = pnl_map.get(&tx.id).copied().unwrap_or(0);
                    tx.total_amount = cost;
                    tx.unit_price = Transaction::unit_cost(cost, tx.quantity);
                    tx.carried_lots = carried.remove(&tx.id).unwrap_or_default();
                }
                TransactionType::WriteOff => tx.realized_pnl = pnl_map.get(&tx.id).copied(),
                _ => {}
            }
            placed.push(tx.clone());
        }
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
        self.refresh_leaving(asset_id, &pnl_map, transfer_id);
        self.pending_changes
            .push(AccountChange::HoldingUpserted(holding.clone()));
        self.upsert_holding_in_memory(holding);
        Ok(placed)
    }

    /// TRF-040 / TRF-075 — removes the parts of the transfer `transfer_id` this account holds
    /// and replays the holding — for a cash transfer, the cash — with the invariants
    /// enforced: a later sale, write-off, management fee, transfer out or debit left short
    /// refuses it, the account left as it was.
    pub fn remove_transfer_parts(&mut self, transfer_id: &str) -> Result<()> {
        let Some(asset_id) = self
            .transfer_parts(transfer_id)
            .first()
            .map(|t| t.asset_id.clone())
        else {
            return Ok(());
        };
        let before = self.transactions.clone();
        let removed: Vec<String> = self
            .transfer_parts(transfer_id)
            .iter()
            .map(|t| t.id.clone())
            .collect();
        // TRF-075 — a cash transfer's side leaves the cash line: the cash is replayed under
        // the guard, and a later debit left short refuses the removal (TRF-073).
        if crate::core::cash::is_cash_asset(&asset_id) {
            self.transactions
                .retain(|t| t.transfer_id.as_deref() != Some(transfer_id));
            if let Err(refusal) = self.replay_cash_holding() {
                self.transactions = before;
                return Err(refusal.into());
            }
            for id in removed {
                self.pending_changes
                    .push(AccountChange::TransactionDeleted(id));
            }
            return Ok(());
        }
        let unheld_dividends = self.dividends_before_holding(&asset_id);
        self.transactions
            .retain(|t| t.transfer_id.as_deref() != Some(transfer_id));
        // DIV-045 — removing the transfer in that first brought the asset in is refused
        // while a dividend of it is dated after.
        if let Err(e) = self.ensure_dividends_follow_holding(&asset_id, &unheld_dividends) {
            self.transactions = before;
            return Err(e.into());
        }
        let pair_txs: Vec<&Transaction> = self
            .transactions
            .iter()
            .filter(|t| t.asset_id == asset_id)
            .collect();
        if pair_txs.is_empty() {
            self.holdings
                .retain(|h| !(h.account_id == self.id && h.asset_id == asset_id));
            self.pending_changes.push(AccountChange::HoldingDeleted {
                account_id: self.id.clone(),
                asset_id: asset_id.clone(),
            });
        } else {
            let (holding, pnl_map) = match self.recalculate_holding(&asset_id, &pair_txs) {
                Ok(result) => result,
                Err(e) => {
                    self.transactions = before;
                    return Err(e);
                }
            };
            self.refresh_leaving(&asset_id, &pnl_map, transfer_id);
            self.pending_changes
                .push(AccountChange::HoldingUpserted(holding.clone()));
            self.upsert_holding_in_memory(holding);
        }
        for id in removed {
            self.pending_changes
                .push(AccountChange::TransactionDeleted(id));
        }
        Ok(())
    }

    /// CBM-030 — the account on `method`: every holding replayed under it and every sale's
    /// and write-off's realized P&L refreshed; the transfers out are re-costed by
    /// `restate_transfers_out`, which the caller follows (TRF-025). The replay tolerates a
    /// ledger a merge left inconsistent (CFR-042): the quantities do not move (CBM-026).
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

    /// TRF-025 / CBM-024 (e) — gives every transfer out of this account the cost and the lots
    /// the replay now moves: a write that changed the average price, or the lots taken, before
    /// one re-costs it. Returns the transfers that moved, with their cost and lots, for their
    /// transfers in to follow.
    pub fn restate_transfers_out(&mut self) -> Vec<(String, i64, Vec<CarriedLot>)> {
        // TRF-070 — a cash transfer moves no cost: its transfer out is never re-costed.
        let assets: std::collections::BTreeSet<String> = self
            .transactions
            .iter()
            .filter(|t| {
                t.transaction_type == TransactionType::TransferOut && !t.is_cash_transfer_side()
            })
            .map(|t| t.asset_id.clone())
            .collect();
        let mut moved = Vec::new();
        for asset_id in assets {
            let pair_txs: Vec<&Transaction> = self
                .transactions
                .iter()
                .filter(|t| t.asset_id == asset_id)
                .collect();
            let Ok(mut replayed) = Self::replay_pair(&pair_txs, self.cost_basis_method, false)
            else {
                continue;
            };
            for tx in self.transactions.iter_mut().filter(|t| {
                t.asset_id == asset_id && t.transaction_type == TransactionType::TransferOut
            }) {
                let cost = replayed.pnl_map.get(&tx.id).copied().unwrap_or(0);
                let lots = replayed.carried.remove(&tx.id).unwrap_or_default();
                if tx.total_amount != cost || tx.carried_lots != lots {
                    tx.total_amount = cost;
                    tx.unit_price = Transaction::unit_cost(cost, tx.quantity);
                    tx.carried_lots = lots.clone();
                    self.pending_changes
                        .push(AccountChange::TransactionUpdated(tx.clone()));
                    if let Some(transfer_id) = &tx.transfer_id {
                        moved.push((transfer_id.clone(), cost, lots));
                    }
                }
            }
        }
        moved
    }

    /// TRF-025 / CBM-024 — gives the transfer in of `transfer_id` the cost and the lots its
    /// transfer out now moves, converted at its recorded rate (TRF-022), and replays the
    /// receiving holding. What does not move them leaves the account as it was; `false` when
    /// it has none here.
    pub fn recost_transfer_in(
        &mut self,
        transfer_id: &str,
        sending_cost: i64,
        sending_lots: &[CarriedLot],
    ) -> Result<bool> {
        let Some(tx) = self.transactions.iter_mut().find(|t| {
            t.transfer_id.as_deref() == Some(transfer_id)
                && t.transaction_type == TransactionType::TransferIn
        }) else {
            return Ok(false);
        };
        let cost = converted_cost(sending_cost, tx.exchange_rate);
        let lots = received_lots(sending_lots, tx.exchange_rate, cost);
        if tx.total_amount == cost && tx.carried_lots == lots {
            return Ok(true);
        }
        tx.total_amount = cost;
        tx.unit_price = Transaction::unit_cost(cost, tx.quantity);
        tx.carried_lots = lots;
        let asset_id = tx.asset_id.clone();
        self.pending_changes
            .push(AccountChange::TransactionUpdated(tx.clone()));
        let pair_txs: Vec<&Transaction> = self
            .transactions
            .iter()
            .filter(|t| t.asset_id == asset_id)
            .collect();
        let (holding, pnl_map) = self.recalculate_holding(&asset_id, &pair_txs)?;
        self.refresh_leaving(&asset_id, &pnl_map, transfer_id);
        self.pending_changes
            .push(AccountChange::HoldingUpserted(holding.clone()));
        self.upsert_holding_in_memory(holding);
        Ok(true)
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
    /// Enforced, the holding is validated like any local write; tolerated (a synced
    /// ledger, CFR-042), an overdrawn balance is kept as the arithmetic says.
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

    /// `recalculate_holding` with the holding invariants either enforced (every local write)
    /// or tolerated (a synced ledger, CFR-042): tolerated, a sell beyond the position drives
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

        // TRX-024C — a holding past what storage holds is refused; a merged ledger stands at it.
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
            // CFR-042 — a negative quantity is the inconsistency itself, kept as it stands.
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

    /// One (account, asset) pair replayed in chronological order (SEL-024: date, then the
    /// moment entered, TRX-036) under `method` (CBM): its quantity, average price, realized
    /// P&L and last sale date, and for each sale and write-off its realized P&L and for each
    /// transfer out the cost it moved, by id (TRF-020/023). `enforced`, a sale, a fee or a
    /// transfer beyond the position, a split on a closed position or one that collapses it
    /// is refused (SEL-030/031, FEE-027, SPL-012/021); otherwise the arithmetic stands
    /// (CFR-042).
    fn replay_pair(
        transactions: &[&Transaction],
        method: CostBasisMethod,
        enforced: bool,
    ) -> Result<ReplayedPair> {
        let mut txs_by_date: Vec<&Transaction> = transactions.to_vec();
        txs_by_date.sort_by(|a, b| {
            a.date
                .cmp(&b.date)
                .then_with(|| a.created_at.cmp(&b.created_at))
        });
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
                    basis.shrink(t.quantity);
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
        // read it reports 0 for a balance a merged ledger left negative (CFR-042).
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
    /// none under the weighted average. Read over a history a merge may have left
    /// inconsistent (CFR-042): nothing is refused.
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
    /// oldest first; none under the weighted average. Read over a history a merge may have
    /// left inconsistent (CFR-042): nothing is refused.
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
        // TRX-020 — no larger than every device reads (SYN-034).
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
        // SYN-034 — refused as recording refuses a split whose average passes the limit.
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
        // Held at i64's end, never wrapped, so a P&L past the limit is refused (SYN-034).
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
    /// PFL-060 — removes a profile, on `conn`; never the default one. A no-op when absent.
    async fn remove_profile(&self, conn: &mut SqliteConnection, id: &str) -> Result<()>;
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
mod tests {
    use super::*;
    use crate::shared::domain::quantity::from_surface;

    // SYN-038 / ACC-041 — an account change written before data format version 4 carries no
    // country and no wrapper: it is read with neither.
    #[test]
    fn syn_038_an_account_written_before_version_4_reads_with_no_country_or_wrapper() {
        let account: Account = serde_json::from_str(
            r#"{"id":"a1","name":"PEA","bank_name":"","currency":"EUR",
                "update_frequency":"ManualMonth","management_fees_enabled":false}"#,
        )
        .expect("a version 3 account change");
        assert_eq!((account.country, account.wrapper), (None, None));
    }

    // SYN-038 / ACC-004 — an account change written before data format version 8 carries an
    // update frequency: it is read, the frequency ignored.
    #[test]
    fn syn_038_an_account_written_before_version_8_reads_without_its_update_frequency() {
        let account: Account = serde_json::from_str(
            r#"{"id":"a1","name":"PEA","bank_name":"","currency":"EUR",
                "update_frequency":"ManualYear","management_fees_enabled":true,
                "country":"FR","wrapper":"PEA"}"#,
        )
        .expect("a version 7 account change");
        assert_eq!(account.name, "PEA");
        assert!(account.management_fees_enabled);
        assert!(!serde_json::to_string(&account)
            .expect("serialised")
            .contains("update_frequency"));
    }

    fn micro(v: i64) -> i64 {
        v * 1_000_000
    }

    fn base_account() -> Account {
        Account::restore_with_positions(
            "acc-1".to_string(),
            "Test".to_string(),
            String::new(),
            "EUR".to_string(),
            true,
            Vec::new(),
            Vec::new(),
        )
    }

    /// Returns a base account pre-seeded with a large cash balance so existing buy/sell
    /// tests don't trip CSH-041 (Insufficient cash on Purchase).
    fn cash_seeded_account() -> Account {
        let mut acc = base_account();
        acc.record_deposit("2020-01-01".to_string(), 1_000_000_000_000, None)
            .unwrap();
        // Drain pending_changes so tests that count emitted changes start clean.
        acc.pending_changes.clear();
        acc
    }

    // R1 — trim at creation
    #[test]
    fn new_trims_leading_trailing_spaces() {
        let account = Account::new(
            "  My Account  ".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .unwrap();
        assert_eq!(account.name, "My Account");
    }

    // R1, R2 — spaces-only name is invalid after trim
    #[test]
    fn new_rejects_whitespace_only_name() {
        let result = Account::new("   ".to_string(), String::new(), "EUR".to_string(), false);
        assert!(result.is_err());
    }

    // currency — invalid ISO code rejected
    #[test]
    fn new_rejects_invalid_currency() {
        let result = Account::new(
            "My Account".to_string(),
            String::new(),
            "INVALID".to_string(),
            false,
        );
        assert!(result.is_err());
    }

    // R1, R2 — with_id trims and validates
    #[test]
    fn with_id_trims_name() {
        let account = Account::with_id(
            "some-id".to_string(),
            "  Trimmed  ".to_string(),
            String::new(),
            "USD".to_string(),
            false,
        )
        .unwrap();
        assert_eq!(account.name, "Trimmed");
    }

    // ACC-026 — bank name is trimmed by both validating factories; empty stays empty
    #[test]
    fn new_and_with_id_trim_bank_name() {
        let created = Account::new(
            "My Account".to_string(),
            "  Maple Bank  ".to_string(),
            "EUR".to_string(),
            false,
        )
        .unwrap();
        assert_eq!(created.bank_name, "Maple Bank");

        let updated = Account::with_id(
            "some-id".to_string(),
            "My Account".to_string(),
            "   ".to_string(),
            "EUR".to_string(),
            false,
        )
        .unwrap();
        assert_eq!(updated.bank_name, "");
    }

    // FEE-075 — the creation flag is carried as-is; the "new accounts default to
    // disabled" rule is enforced by the creation DTO/form default upstream.
    #[test]
    fn new_account_carries_management_fees_flag() {
        let disabled =
            Account::new("Fresh".to_string(), String::new(), "EUR".to_string(), false).unwrap();
        assert!(!disabled.management_fees_enabled);

        let enabled =
            Account::new("Funds".to_string(), String::new(), "EUR".to_string(), true).unwrap();
        assert!(enabled.management_fees_enabled);
    }

    // FEE-077 — the guard passes when enabled and rejects when disabled
    #[test]
    fn ensure_management_fees_enabled_guards_the_flag() {
        let enabled = Account::with_id(
            "id-1".to_string(),
            "Enabled".to_string(),
            String::new(),
            "EUR".to_string(),
            true,
        )
        .unwrap();
        assert!(enabled.ensure_management_fees_enabled().is_ok());

        let disabled = Account::with_id(
            "id-2".to_string(),
            "Disabled".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .unwrap();
        assert!(matches!(
            disabled.ensure_management_fees_enabled().unwrap_err(),
            AccountError::ManagementFeesDisabled
        ));
    }

    // R1, R2 — with_id rejects empty name after trim
    #[test]
    fn with_id_rejects_empty_name_after_trim() {
        let result = Account::with_id(
            "some-id".to_string(),
            "  ".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        );
        assert!(result.is_err());
    }

    // TRX-026 / TRX-030 — buy_holding updates VWAP correctly (2 purchases)
    #[test]
    fn buy_holding_updates_vwap() {
        let mut acc = cash_seeded_account();
        // Buy 2 units @ 100.00 → total = 200.00
        acc.buy_holding(
            "asset-1".to_string(),
            "2024-01-01".to_string(),
            from_surface(micro(2)),
            micro(100),
            micro(1),
            0,
            None,
            None,
        )
        .unwrap();
        // Buy 2 units @ 200.00 → total = 400.00; VWAP = 600/4 = 150.00
        acc.buy_holding(
            "asset-1".to_string(),
            "2024-02-01".to_string(),
            from_surface(micro(2)),
            micro(200),
            micro(1),
            0,
            None,
            None,
        )
        .unwrap();

        let h = acc
            .holdings
            .iter()
            .find(|h| h.asset_id == "asset-1")
            .unwrap();
        assert_eq!(
            h.quantity,
            crate::shared::domain::quantity::from_surface(micro(4))
        );
        assert_eq!(h.average_price, micro(150));
    }

    // CSH-062 — a purchase or a sale of the account's cash line is rejected, and
    // nothing is recorded
    #[test]
    fn buy_and_sell_holding_reject_the_cash_line() {
        let mut acc = cash_seeded_account();
        let cash = crate::core::cash::system_cash_asset_id(&acc.currency);
        let before = acc.transactions.len();

        let bought = acc
            .buy_holding(
                cash.clone(),
                "2024-01-01".to_string(),
                micro(1),
                micro(1),
                micro(1),
                0,
                None,
                None,
            )
            .unwrap_err();
        let sold = acc
            .sell_holding(
                cash,
                "2024-01-01".to_string(),
                micro(1),
                micro(1),
                micro(1),
                0,
                None,
                None,
            )
            .unwrap_err();

        for err in [bought, sold] {
            assert!(
                matches!(
                    err.downcast_ref::<AccountError>(),
                    Some(AccountError::TradeOnCashAsset)
                ),
                "expected TradeOnCashAsset, got: {err}"
            );
        }
        assert_eq!(acc.transactions.len(), before);
    }

    /// An account whose withdrawal (2500) exceeds its deposit (1000): a sale brought the
    /// rest in. Cash stands at 500. Returns the account, the deposit and the withdrawal.
    fn account_withdrawing_sale_proceeds() -> (Account, Transaction, Transaction) {
        let mut acc = base_account();
        let deposit = acc
            .record_deposit("2024-01-01".to_string(), micro(1000), None)
            .unwrap();
        acc.buy_holding(
            "asset-1".to_string(),
            "2024-01-02".to_string(),
            from_surface(micro(10)),
            micro(100),
            micro(1),
            0,
            None,
            None,
        )
        .unwrap();
        acc.sell_holding(
            "asset-1".to_string(),
            "2024-01-03".to_string(),
            from_surface(micro(10)),
            micro(300),
            micro(1),
            0,
            None,
            None,
        )
        .unwrap();
        let withdrawal = acc
            .record_withdrawal("2024-01-04".to_string(), micro(2500), None)
            .unwrap();
        (acc, deposit, withdrawal)
    }

    // CSH-023 — a corrected deposit is judged on every transaction that moves cash: the
    // withdrawal exceeds the deposits, a sale paid for it, and the correction is accepted
    #[test]
    fn correcting_a_deposit_counts_the_cash_a_sale_brought_in() {
        let (mut acc, deposit, _) = account_withdrawing_sale_proceeds();

        acc.correct_transaction(
            &deposit.id,
            "2024-01-01".to_string(),
            micro(1200),
            micro(1),
            micro(1),
            0,
            None,
            None,
        )
        .expect("the balance never goes below zero");

        assert_eq!(acc.holding_quantity(&acc.cash_asset_id()), micro(700));
    }

    // CSH-033 — a corrected withdrawal is judged the same way, and still refused when the
    // whole balance cannot pay for it (CSH-080)
    #[test]
    fn correcting_a_withdrawal_counts_the_cash_a_sale_brought_in() {
        let (mut acc, _, withdrawal) = account_withdrawing_sale_proceeds();
        let mut correct = |amount: i64| {
            acc.correct_transaction(
                &withdrawal.id,
                "2024-01-04".to_string(),
                amount,
                micro(1),
                micro(1),
                0,
                None,
                None,
            )
            .map(|tx| tx.total_amount)
        };

        assert_eq!(
            correct(micro(3000)).expect("3000 is in the account"),
            micro(3000)
        );
        let refused = correct(micro(3001)).unwrap_err();
        assert!(
            matches!(
                refused.downcast_ref::<AccountError>(),
                Some(AccountError::InsufficientCash { current_balance_micros, .. })
                    if *current_balance_micros == micro(3000)
            ),
            "expected InsufficientCash at 3000, got: {refused}"
        );
        assert_eq!(acc.holding_quantity(&acc.cash_asset_id()), 0);
    }

    // SEL-012 — sell_holding on a zero-qty position is rejected
    #[test]
    fn sell_holding_rejects_closed_position() {
        let mut acc = cash_seeded_account();
        let err = acc
            .sell_holding(
                "asset-1".to_string(),
                "2024-01-01".to_string(),
                from_surface(micro(1)),
                micro(100),
                micro(1),
                0,
                None,
                None,
            )
            .unwrap_err();
        assert!(
            err.downcast_ref::<AccountError>()
                .map(|e| matches!(e, AccountError::ClosedPosition))
                .unwrap_or(false),
            "expected ClosedPosition, got: {err}"
        );
    }

    // SEL-021 — sell_holding rejects quantity exceeding available
    #[test]
    fn sell_holding_rejects_oversell() {
        let mut acc = cash_seeded_account();
        acc.buy_holding(
            "asset-1".to_string(),
            "2024-01-01".to_string(),
            from_surface(micro(1)),
            micro(100),
            micro(1),
            0,
            None,
            None,
        )
        .unwrap();
        let err = acc
            .sell_holding(
                "asset-1".to_string(),
                "2024-06-01".to_string(),
                from_surface(micro(2)),
                micro(100),
                micro(1),
                0,
                None,
                None,
            )
            .unwrap_err();
        assert!(
            err.downcast_ref::<AccountError>()
                .map(|e| matches!(e, AccountError::Oversell { .. }))
                .unwrap_or(false),
            "expected Oversell, got: {err}"
        );
    }

    // SEL-024 — sell_holding computes P&L: sell 1 unit @ 150 after buying @ 100 → P&L = +50
    #[test]
    fn sell_holding_computes_realized_pnl() {
        let mut acc = cash_seeded_account();
        acc.buy_holding(
            "asset-1".to_string(),
            "2024-01-01".to_string(),
            from_surface(micro(1)),
            micro(100),
            micro(1),
            0,
            None,
            None,
        )
        .unwrap();
        let tx = acc
            .sell_holding(
                "asset-1".to_string(),
                "2024-06-01".to_string(),
                from_surface(micro(1)),
                micro(150),
                micro(1),
                0,
                None,
                None,
            )
            .unwrap();
        assert_eq!(tx.realized_pnl, Some(micro(50)));
    }

    // TRX-060 — the typed total is stored verbatim even when quantity × derived
    // unit price would not round-trip to it under the TRX-026 formula
    #[test]
    fn buy_holding_with_total_stores_typed_total_exactly() {
        let mut acc = cash_seeded_account();
        let typed_total = 1_000_000_001; // 1000.000001 in account currency
        let tx = acc
            .buy_holding(
                "asset-1".to_string(),
                "2024-01-01".to_string(),
                from_surface(micro(3)),
                0,
                micro(1),
                0,
                Some(typed_total),
                None,
            )
            .unwrap();
        assert_eq!(tx.total_amount, typed_total);
        assert_eq!(tx.unit_price, 333_333_334);
        // The TRX-026 formula applied to the stored decomposition yields
        // 1_000_000_002 — proof the stored total is the typed one, not recomputed.
    }

    // TRX-060 — fees are deducted before derivation; the stored total keeps them
    #[test]
    fn buy_holding_with_total_deducts_fees_before_deriving_unit_price() {
        let mut acc = cash_seeded_account();
        let tx = acc
            .buy_holding(
                "asset-1".to_string(),
                "2024-01-01".to_string(),
                from_surface(micro(2)),
                0,
                micro(1),
                micro(10),
                Some(micro(210)),
                None,
            )
            .unwrap();
        assert_eq!(tx.unit_price, micro(100));
        assert_eq!(tx.total_amount, micro(210));
        let holding = acc
            .holdings
            .iter()
            .find(|holding| holding.asset_id == "asset-1")
            .unwrap();
        assert_eq!(holding.average_price, micro(105));
    }

    // SEL-050 — fees are added back before derivation; the stored total is net of them
    #[test]
    fn sell_holding_with_total_adds_fees_before_deriving_unit_price() {
        let mut acc = cash_seeded_account();
        acc.buy_holding(
            "asset-1".to_string(),
            "2024-01-01".to_string(),
            from_surface(micro(2)),
            micro(100),
            micro(1),
            0,
            None,
            None,
        )
        .unwrap();
        let tx = acc
            .sell_holding(
                "asset-1".to_string(),
                "2024-06-01".to_string(),
                from_surface(micro(1)),
                0,
                micro(1),
                micro(10),
                Some(micro(140)),
                None,
            )
            .unwrap();
        assert_eq!(tx.unit_price, micro(150));
        assert_eq!(tx.total_amount, micro(140));
        // SEL-024 consumes the stored total: 140 − VWAP cost basis 100 = +40
        assert_eq!(tx.realized_pnl, Some(micro(40)));
    }

    // SYN-034 — a converted cost and a realized P&L past i64 are held at its end, never
    // wrapped into a figure that would pass the limit.
    #[test]
    fn a_converted_cost_and_a_realized_pnl_never_wrap() {
        let units = 2 * crate::shared::domain::quantity::QUANTITY_UNIT as i64;
        assert_eq!(converted_cost(i64::MAX, 2_000_000), i64::MAX);
        assert_eq!(
            Account::compute_realized_pnl(i64::MIN + 1, i64::MAX, units),
            i64::MIN
        );
    }

    // TRX-020 / TRX-060 — a unit price a small quantity gives a typed total, past what every
    // device reads, is refused as the price it is; a purchase total past i64 does not wrap
    // into a figure that would pass.
    #[test]
    fn a_derived_price_or_total_past_the_limit_is_refused_not_wrapped() {
        use crate::shared::domain::amount::LARGEST_AMOUNT;
        // A million in total over half a millionth of a unit: a price of 2·10¹² units, which
        // fits an i64 but passes the limit.
        let err = Account::derive_unit_price_from_total(micro(1_000_000) as i128, 50, micro(1))
            .unwrap_err();
        assert!(matches!(err, AccountError::UnitPriceOutOfRange), "{err:?}");
        let total = Account::compute_purchase_total(
            from_surface(micro(1_000_000_000)),
            LARGEST_AMOUNT,
            LARGEST_AMOUNT,
            0,
        );
        assert!(total > LARGEST_AMOUNT, "saturated, not wrapped: {total}");
    }

    // TRX-020 — an opening balance's unit price and a corrected dividend's total, past
    // i64, are held at its end and so refused, never wrapped into a figure that would pass.
    #[test]
    fn an_opening_balance_price_and_a_dividend_total_never_wrap() {
        use crate::shared::domain::amount::LARGEST_AMOUNT;
        let (unit_price, _) =
            Account::derive_opening_balance_from_total(LARGEST_AMOUNT, 1).expect("derived");
        assert!(
            unit_price > LARGEST_AMOUNT,
            "saturated, not wrapped: {unit_price}"
        );
        let total = Account::dividend_total(LARGEST_AMOUNT, LARGEST_AMOUNT);
        assert!(total > LARGEST_AMOUNT, "saturated, not wrapped: {total}");
    }

    // TRX-020 — the opening balance draft refuses a unit price past the limit, as
    // recording it would.
    #[test]
    fn the_opening_balance_draft_refuses_a_price_past_the_limit() {
        let err = Account::preview_opening_balance(
            "asset-1",
            "2024-01-01",
            1,
            crate::shared::domain::amount::LARGEST_AMOUNT,
        )
        .unwrap_err();
        assert!(matches!(err, AccountError::AmountOutOfRange), "{err:?}");
    }

    // TRX-060 / SEL-050 — an exact .5 fraction rounds up
    #[test]
    fn derive_unit_price_from_total_rounds_half_up() {
        let derived =
            Account::derive_unit_price_from_total(3, from_surface(micro(2)), micro(1)).unwrap();
        assert_eq!(derived, 2);
    }

    // TRX-060 — a zero typed total is rejected
    #[test]
    fn buy_holding_with_total_rejects_non_positive_total() {
        let mut acc = cash_seeded_account();
        let err = acc
            .buy_holding(
                "asset-1".to_string(),
                "2024-01-01".to_string(),
                from_surface(micro(1)),
                0,
                micro(1),
                0,
                Some(0),
                None,
            )
            .unwrap_err();
        assert!(
            err.downcast_ref::<AccountError>()
                .map(|e| matches!(e, AccountError::TotalAmountNotPositive))
                .unwrap_or(false),
            "expected TotalAmountNotPositive, got: {err}"
        );
    }

    // TRX-060 — a typed total below the fees would make the securities part negative
    #[test]
    fn buy_holding_with_total_rejects_total_below_fees() {
        let mut acc = cash_seeded_account();
        let err = acc
            .buy_holding(
                "asset-1".to_string(),
                "2024-01-01".to_string(),
                from_surface(micro(1)),
                0,
                micro(1),
                micro(10),
                Some(micro(5)),
                None,
            )
            .unwrap_err();
        assert!(
            err.downcast_ref::<AccountError>()
                .map(|e| matches!(e, AccountError::TotalAmountBelowFees))
                .unwrap_or(false),
            "expected TotalAmountBelowFees, got: {err}"
        );
    }

    // SEL-050 — a negative typed total is rejected
    #[test]
    fn sell_holding_with_total_rejects_non_positive_total() {
        let mut acc = cash_seeded_account();
        acc.buy_holding(
            "asset-1".to_string(),
            "2024-01-01".to_string(),
            from_surface(micro(1)),
            micro(100),
            micro(1),
            0,
            None,
            None,
        )
        .unwrap();
        let err = acc
            .sell_holding(
                "asset-1".to_string(),
                "2024-06-01".to_string(),
                from_surface(micro(1)),
                0,
                micro(1),
                0,
                Some(-1),
                None,
            )
            .unwrap_err();
        assert!(
            err.downcast_ref::<AccountError>()
                .map(|e| matches!(e, AccountError::TotalAmountNotPositive))
                .unwrap_or(false),
            "expected TotalAmountNotPositive, got: {err}"
        );
    }

    // TRX-060 — a derived unit price beyond i64 range is rejected, nothing persisted
    #[test]
    fn buy_holding_with_total_rejects_out_of_range_derived_unit_price() {
        let mut acc = cash_seeded_account();
        let err = acc
            .buy_holding(
                "asset-1".to_string(),
                "2024-01-01".to_string(),
                from_surface(1), // 0.000001 units
                0,
                1, // exchange rate 0.000001
                0,
                Some(i64::MAX - 1),
                None,
            )
            .unwrap_err();
        assert!(
            err.downcast_ref::<AccountError>()
                .map(|e| matches!(e, AccountError::UnitPriceOutOfRange))
                .unwrap_or(false),
            "expected UnitPriceOutOfRange, got: {err}"
        );
        assert!(acc.pending_changes().is_empty());
        assert!(acc.transactions.iter().all(|t| t.asset_id != "asset-1"));
    }

    // TRX-060 — the derivation guard rejects a non-positive quantity before division
    #[test]
    fn buy_holding_with_total_rejects_non_positive_quantity() {
        let mut acc = cash_seeded_account();
        let err = acc
            .buy_holding(
                "asset-1".to_string(),
                "2024-01-01".to_string(),
                0,
                0,
                micro(1),
                0,
                Some(micro(100)),
                None,
            )
            .unwrap_err();
        assert!(
            err.downcast_ref::<AccountError>()
                .map(|e| matches!(e, AccountError::QuantityNotPositive))
                .unwrap_or(false),
            "expected QuantityNotPositive, got: {err}"
        );
    }

    // SEL-050 — the derivation guard rejects a non-positive exchange rate before division
    #[test]
    fn sell_holding_with_total_rejects_non_positive_exchange_rate() {
        let mut acc = cash_seeded_account();
        acc.buy_holding(
            "asset-1".to_string(),
            "2024-01-01".to_string(),
            from_surface(micro(1)),
            micro(100),
            micro(1),
            0,
            None,
            None,
        )
        .unwrap();
        let err = acc
            .sell_holding(
                "asset-1".to_string(),
                "2024-06-01".to_string(),
                from_surface(micro(1)),
                0,
                0,
                0,
                Some(micro(100)),
                None,
            )
            .unwrap_err();
        assert!(
            err.downcast_ref::<AccountError>()
                .map(|e| matches!(e, AccountError::ExchangeRateNotPositive))
                .unwrap_or(false),
            "expected ExchangeRateNotPositive, got: {err}"
        );
    }

    // TRX-060 + SEL-024 — a sell from a total-entered purchase uses the stored
    // total through VWAP and realized P&L unchanged
    #[test]
    fn sell_from_total_entered_purchase_computes_realized_pnl_from_stored_total() {
        let mut acc = cash_seeded_account();
        acc.buy_holding(
            "asset-1".to_string(),
            "2024-01-01".to_string(),
            from_surface(micro(2)),
            0,
            micro(1),
            micro(10),
            Some(micro(210)),
            None,
        )
        .unwrap();
        let tx = acc
            .sell_holding(
                "asset-1".to_string(),
                "2024-06-01".to_string(),
                from_surface(micro(1)),
                micro(150),
                micro(1),
                0,
                None,
                None,
            )
            .unwrap();
        // VWAP from the typed total: 210 / 2 = 105; P&L = 150 − 105 = +45
        assert_eq!(tx.realized_pnl, Some(micro(45)));
    }

    // TRX-031 — correct_transaction recalculates holding
    #[test]
    fn correct_transaction_recalculates_holding() {
        let mut acc = cash_seeded_account();
        let tx = acc
            .buy_holding(
                "asset-1".to_string(),
                "2024-01-01".to_string(),
                from_surface(micro(2)),
                micro(100),
                micro(1),
                0,
                None,
                None,
            )
            .unwrap()
            .clone();

        // Correct: change unit_price to 200 → total = 400, VWAP = 200
        acc.correct_transaction(
            &tx.id,
            "2024-01-01".to_string(),
            from_surface(micro(2)),
            micro(200),
            micro(1),
            0,
            None, // total_amount (typed-total mode unused here)
            None,
        )
        .unwrap();

        let h = acc
            .holdings
            .iter()
            .find(|h| h.asset_id == "asset-1")
            .unwrap();
        assert_eq!(h.average_price, micro(200));
    }

    // TRX-061 — a typed purchase total is stored verbatim; the unit price is
    // derived from it and the caller-supplied unit price is ignored.
    #[test]
    fn trx_061_correct_purchase_with_typed_total_derives_unit_price() {
        let mut acc = cash_seeded_account();
        let tx = acc
            .buy_holding(
                "asset-1".to_string(),
                "2024-01-01".to_string(),
                from_surface(micro(2)),
                micro(100),
                micro(1),
                0,
                None,
                None,
            )
            .unwrap()
            .clone();

        // 110 all-in over 2 units, no fees → 55/unit; caller unit_price (999) ignored.
        let corrected = acc
            .correct_transaction(
                &tx.id,
                "2024-01-01".to_string(),
                from_surface(micro(2)),
                micro(999),
                micro(1),
                0,
                Some(micro(110)),
                None,
            )
            .unwrap()
            .clone();

        assert_eq!(corrected.total_amount, micro(110));
        assert_eq!(corrected.unit_price, micro(55));
    }

    // SEL-051 — a typed sell total is net proceeds: stored verbatim, the unit
    // price is derived from the total with fees added back.
    #[test]
    fn sel_051_correct_sell_with_typed_total_derives_unit_price_from_net_plus_fees() {
        let mut acc = cash_seeded_account();
        acc.buy_holding(
            "asset-1".to_string(),
            "2024-01-01".to_string(),
            from_surface(micro(5)),
            micro(100),
            micro(1),
            0,
            None,
            None,
        )
        .unwrap();
        let sell = acc
            .sell_holding(
                "asset-1".to_string(),
                "2024-02-01".to_string(),
                from_surface(micro(2)),
                micro(150),
                micro(1),
                micro(10),
                None,
                None,
            )
            .unwrap()
            .clone();

        // (290 net + 10 fees) over 2 units → 150/unit; total stored verbatim.
        let corrected = acc
            .correct_transaction(
                &sell.id,
                "2024-02-01".to_string(),
                from_surface(micro(2)),
                micro(999),
                micro(1),
                micro(10),
                Some(micro(290)),
                None,
            )
            .unwrap()
            .clone();

        assert_eq!(corrected.total_amount, micro(290));
        assert_eq!(corrected.unit_price, micro(150));
    }

    // TRX-061 — the correction path enforces the same total validation as TRX-060
    // (independent inline copy, so it needs its own coverage).
    #[test]
    fn trx_061_correct_purchase_rejects_non_positive_total() {
        let mut acc = cash_seeded_account();
        let tx = acc
            .buy_holding(
                "asset-1".to_string(),
                "2024-01-01".to_string(),
                from_surface(micro(2)),
                micro(100),
                micro(1),
                0,
                None,
                None,
            )
            .unwrap()
            .clone();
        let err = acc
            .correct_transaction(
                &tx.id,
                "2024-01-01".to_string(),
                from_surface(micro(2)),
                micro(100),
                micro(1),
                0,
                Some(0),
                None,
            )
            .unwrap_err();
        assert!(
            err.downcast_ref::<AccountError>()
                .map(|e| matches!(e, AccountError::TotalAmountNotPositive))
                .unwrap_or(false),
            "expected TotalAmountNotPositive, got: {err}"
        );
    }

    // TRX-061 — a typed total below the fees it includes is rejected on correction.
    #[test]
    fn trx_061_correct_purchase_rejects_total_below_fees() {
        let mut acc = cash_seeded_account();
        let tx = acc
            .buy_holding(
                "asset-1".to_string(),
                "2024-01-01".to_string(),
                from_surface(micro(2)),
                micro(100),
                micro(1),
                0,
                None,
                None,
            )
            .unwrap()
            .clone();
        let err = acc
            .correct_transaction(
                &tx.id,
                "2024-01-01".to_string(),
                from_surface(micro(2)),
                micro(100),
                micro(1),
                micro(50),
                Some(micro(10)),
                None,
            )
            .unwrap_err();
        assert!(
            err.downcast_ref::<AccountError>()
                .map(|e| matches!(e, AccountError::TotalAmountBelowFees))
                .unwrap_or(false),
            "expected TotalAmountBelowFees, got: {err}"
        );
    }

    // SEL-051 — the sell correction path rejects a non-positive typed total.
    #[test]
    fn sel_051_correct_sell_rejects_non_positive_total() {
        let mut acc = cash_seeded_account();
        acc.buy_holding(
            "asset-1".to_string(),
            "2024-01-01".to_string(),
            from_surface(micro(5)),
            micro(100),
            micro(1),
            0,
            None,
            None,
        )
        .unwrap();
        let sell = acc
            .sell_holding(
                "asset-1".to_string(),
                "2024-02-01".to_string(),
                from_surface(micro(2)),
                micro(150),
                micro(1),
                0,
                None,
                None,
            )
            .unwrap()
            .clone();
        let err = acc
            .correct_transaction(
                &sell.id,
                "2024-02-01".to_string(),
                from_surface(micro(2)),
                micro(150),
                micro(1),
                0,
                Some(0),
                None,
            )
            .unwrap_err();
        assert!(
            err.downcast_ref::<AccountError>()
                .map(|e| matches!(e, AccountError::TotalAmountNotPositive))
                .unwrap_or(false),
            "expected TotalAmountNotPositive, got: {err}"
        );
    }

    // SEL-024 / SEL-030 — recalculation replays in chronological order regardless of the
    // physical order of the input slice. A sell stored physically before its buy (as happens
    // after a DB reload, which orders by date) must still validate against the holding as it
    // stands at the sell's date, not its storage position.
    #[test]
    fn recalculate_holding_is_order_independent() {
        let acc = base_account();
        let buy = Transaction::restore(
            "buy-1".to_string(),
            acc.id.clone(),
            "asset-1".to_string(),
            TransactionType::Purchase,
            "2024-06-01".to_string(),
            from_surface(micro(2)),
            micro(100),
            micro(1),
            0,
            micro(200),
            None,
            None,
            "2024-06-01T00:00:00.000001Z".to_string(),
        );
        let sell = Transaction::restore(
            "sell-1".to_string(),
            acc.id.clone(),
            "asset-1".to_string(),
            TransactionType::Sell,
            "2024-07-01".to_string(),
            from_surface(micro(1)),
            micro(150),
            micro(1),
            0,
            micro(150),
            None,
            None,
            "2024-07-01T00:00:00.000002Z".to_string(),
        );

        // Physical order [sell, buy] — chronologically valid (buy precedes sell by date).
        let (holding, _pnl) = acc
            .recalculate_holding("asset-1", &[&sell, &buy])
            .expect("chronologically valid history must not oversell regardless of storage order");
        assert_eq!(
            holding.quantity,
            crate::shared::domain::quantity::from_surface(micro(1))
        );
    }

    // TDI-010 — holding_snapshot_as_of: as-of-date quantity + VWAP reconstruction.
    fn snap_tx(
        id: &str,
        asset: &str,
        tx_type: TransactionType,
        date: &str,
        qty_units: i64,
        total_units: i64,
    ) -> Transaction {
        Transaction::restore(
            id.to_string(),
            "acc-1".to_string(),
            asset.to_string(),
            tx_type,
            date.to_string(),
            from_surface(micro(qty_units)),
            0,
            micro(1),
            0,
            micro(total_units),
            None,
            None,
            format!("{date}T00:00:00.000001Z"),
        )
    }

    #[test]
    fn holding_snapshot_as_of_includes_only_txs_on_or_before_the_date() {
        let txs = vec![
            snap_tx(
                "buy-1",
                "asset-1",
                TransactionType::Purchase,
                "2024-06-01",
                2,
                200,
            ),
            snap_tx(
                "buy-2",
                "asset-1",
                TransactionType::Purchase,
                "2024-08-01",
                2,
                400,
            ),
        ];
        // As of 2024-07-01 — only the first buy is in scope.
        let snap = Account::holding_snapshot_as_of(
            &txs,
            "asset-1",
            "2024-07-01",
            CostBasisMethod::WeightedAverage,
        );
        assert_eq!(
            snap.quantity,
            crate::shared::domain::quantity::from_surface(micro(2))
        );
        assert_eq!(snap.average_price, micro(100));
        // As of 2024-08-01 — both buys: VWAP = 600 / 4 = 150.
        let snap = Account::holding_snapshot_as_of(
            &txs,
            "asset-1",
            "2024-08-01",
            CostBasisMethod::WeightedAverage,
        );
        assert_eq!(
            snap.quantity,
            crate::shared::domain::quantity::from_surface(micro(4))
        );
        assert_eq!(snap.average_price, micro(150));
    }

    #[test]
    fn holding_snapshot_as_of_is_empty_when_nothing_held() {
        let snap = Account::holding_snapshot_as_of(
            &[],
            "asset-1",
            "2024-07-01",
            CostBasisMethod::WeightedAverage,
        );
        assert_eq!(snap.quantity, 0);
        assert_eq!(snap.average_price, 0);
    }

    #[test]
    fn holding_snapshot_as_of_preserves_vwap_after_a_sell() {
        let txs = vec![
            snap_tx(
                "buy-1",
                "asset-1",
                TransactionType::Purchase,
                "2024-06-01",
                2,
                200,
            ),
            snap_tx(
                "sell-1",
                "asset-1",
                TransactionType::Sell,
                "2024-07-01",
                1,
                150,
            ),
        ];
        let snap = Account::holding_snapshot_as_of(
            &txs,
            "asset-1",
            "2024-07-15",
            CostBasisMethod::WeightedAverage,
        );
        assert_eq!(
            snap.quantity,
            crate::shared::domain::quantity::from_surface(micro(1))
        ); // 1 unit remains
        assert_eq!(snap.average_price, micro(100)); // VWAP preserved across the sell (SEL-026)
    }

    #[test]
    fn holding_snapshot_as_of_includes_a_tx_dated_exactly_on_the_cutoff() {
        let txs = vec![snap_tx(
            "buy-1",
            "asset-1",
            TransactionType::Purchase,
            "2024-06-01",
            2,
            200,
        )];
        // TDI-011 — inclusive cut-off.
        let snap = Account::holding_snapshot_as_of(
            &txs,
            "asset-1",
            "2024-06-01",
            CostBasisMethod::WeightedAverage,
        );
        assert_eq!(
            snap.quantity,
            crate::shared::domain::quantity::from_surface(micro(2))
        );
    }

    #[test]
    fn holding_snapshot_as_of_ignores_other_assets() {
        let txs = vec![
            snap_tx(
                "buy-1",
                "asset-1",
                TransactionType::Purchase,
                "2024-06-01",
                2,
                200,
            ),
            snap_tx(
                "buy-2",
                "asset-2",
                TransactionType::Purchase,
                "2024-06-01",
                5,
                500,
            ),
        ];
        let snap = Account::holding_snapshot_as_of(
            &txs,
            "asset-1",
            "2024-07-01",
            CostBasisMethod::WeightedAverage,
        );
        assert_eq!(
            snap.quantity,
            crate::shared::domain::quantity::from_surface(micro(2))
        );
        // only asset-1's transactions
    }

    #[test]
    fn holding_snapshot_as_of_dilutes_vwap_with_free_shares() {
        // Buy 2 @ cost 200 (avg 100), then receive 2 free shares at zero cost.
        let txs = vec![
            snap_tx(
                "buy-1",
                "asset-1",
                TransactionType::Purchase,
                "2024-06-01",
                2,
                200,
            ),
            snap_tx(
                "fsd-1",
                "asset-1",
                TransactionType::FreeShares,
                "2024-06-15",
                2,
                0,
            ),
        ];
        let snap = Account::holding_snapshot_as_of(
            &txs,
            "asset-1",
            "2024-07-01",
            CostBasisMethod::WeightedAverage,
        );
        assert_eq!(
            snap.quantity,
            crate::shared::domain::quantity::from_surface(micro(4))
        );
        assert_eq!(snap.average_price, micro(50)); // FSD-023 — VWAP dilutes to 200/4
    }

    #[test]
    fn holding_snapshot_as_of_dilutes_vwap_with_interest() {
        // Buy 2 @ cost 200 (avg 100), then receive 2 interest units at zero cost.
        let txs = vec![
            snap_tx(
                "buy-1",
                "asset-1",
                TransactionType::Purchase,
                "2024-06-01",
                2,
                200,
            ),
            snap_tx(
                "int-1",
                "asset-1",
                TransactionType::Interest,
                "2024-06-15",
                2,
                0,
            ),
        ];
        let snap = Account::holding_snapshot_as_of(
            &txs,
            "asset-1",
            "2024-07-01",
            CostBasisMethod::WeightedAverage,
        );
        assert_eq!(
            snap.quantity,
            crate::shared::domain::quantity::from_surface(micro(4))
        );
        assert_eq!(snap.average_price, micro(50)); // INT-024 — VWAP dilutes to 200/4
    }

    // The cash line as of a date is read by the one cash computation: a purchase
    // paid from it counts, and a transaction after the date does not.
    #[test]
    fn holding_snapshot_as_of_reads_the_cash_line_through_the_cash_balance() {
        let cash = crate::core::cash::system_cash_asset_id("EUR");
        let txs = vec![
            snap_tx(
                "dep-1",
                &cash,
                TransactionType::Deposit,
                "2024-06-01",
                100,
                100,
            ),
            snap_tx(
                "buy-1",
                "asset-1",
                TransactionType::Purchase,
                "2024-06-05",
                4,
                40,
            ),
            snap_tx(
                "wd-1",
                &cash,
                TransactionType::Withdrawal,
                "2024-06-10",
                30,
                30,
            ),
            snap_tx(
                "dep-2",
                &cash,
                TransactionType::Deposit,
                "2024-08-01",
                500,
                500,
            ),
        ];

        let snap = Account::holding_snapshot_as_of(
            &txs,
            &cash,
            "2024-07-01",
            CostBasisMethod::WeightedAverage,
        );

        assert_eq!(snap.quantity, micro(30));
        assert_eq!(snap.average_price, micro(1));
        assert_eq!(
            Account::quantity_held_as_of(&txs, &cash, "2024-07-01"),
            0,
            "the non-cash reconstruction holds no cash arithmetic"
        );
    }

    // SEL-024 / SEL-030 — correcting a sell to a date that precedes its buy is rejected:
    // the holding is empty at the sell's new chronological position, so it oversells.
    // Guards the trap where moving a sell before its buy was silently accepted (the in-memory
    // slice happened to list the buy first) and only blocked after a reload flipped the order.
    #[test]
    fn correct_transaction_rejects_moving_sell_before_its_buy() {
        let mut acc = cash_seeded_account();
        acc.buy_holding(
            "asset-1".to_string(),
            "2024-06-01".to_string(),
            from_surface(micro(2)),
            micro(100),
            micro(1),
            0,
            None,
            None,
        )
        .unwrap();
        let sell = acc
            .sell_holding(
                "asset-1".to_string(),
                "2024-07-01".to_string(),
                from_surface(micro(1)),
                micro(150),
                micro(1),
                0,
                None,
                None,
            )
            .unwrap()
            .clone();

        let err = acc
            .correct_transaction(
                &sell.id,
                "2024-05-01".to_string(),
                from_surface(micro(1)),
                micro(150),
                micro(1),
                0,
                None, // total_amount (typed-total mode unused here)
                None,
            )
            .unwrap_err();
        let op_err = err
            .downcast_ref::<AccountError>()
            .unwrap_or_else(|| panic!("expected AccountError, got: {err}"));
        // SEL-030 — nothing held before the buy: refused as its recording would be.
        assert!(
            matches!(op_err, AccountError::ClosedPosition),
            "expected ClosedPosition when moving a sell before its buy, got: {op_err}"
        );
    }

    // A failed correction must leave the history untouched: the original
    // transaction stays in `transactions`, not the spliced-in replacement.
    #[test]
    fn correct_transaction_restores_original_on_recalculation_failure() {
        let mut acc = cash_seeded_account();
        acc.buy_holding(
            "asset-1".to_string(),
            "2024-06-01".to_string(),
            from_surface(micro(2)),
            micro(100),
            micro(1),
            0,
            None,
            None,
        )
        .unwrap();
        let sell = acc
            .sell_holding(
                "asset-1".to_string(),
                "2024-07-01".to_string(),
                from_surface(micro(1)),
                micro(150),
                micro(1),
                0,
                None,
                None,
            )
            .unwrap()
            .clone();

        // Moving the sell before its buy fails the cascading oversell check
        acc.correct_transaction(
            &sell.id,
            "2024-05-01".to_string(),
            from_surface(micro(1)),
            micro(150),
            micro(1),
            0,
            None,
            None,
        )
        .unwrap_err();

        let stored = acc
            .transactions
            .iter()
            .find(|t| t.id == sell.id)
            .expect("sell must remain in history after a failed correction");
        assert_eq!(
            stored.date, sell.date,
            "failed correction must restore the original date, not keep the spliced one"
        );
        assert_eq!(stored.quantity, sell.quantity);
        assert_eq!(stored.unit_price, sell.unit_price);
        assert_eq!(stored.total_amount, sell.total_amount);
    }

    // TRX-034 — cancel_transaction removes holding when it was the last transaction
    #[test]
    fn cancel_transaction_removes_holding_when_last() {
        let mut acc = cash_seeded_account();
        let tx = acc
            .buy_holding(
                "asset-1".to_string(),
                "2024-01-01".to_string(),
                from_surface(micro(1)),
                micro(100),
                micro(1),
                0,
                None,
                None,
            )
            .unwrap()
            .clone();

        acc.cancel_transaction(&tx.id).unwrap();

        assert!(
            acc.holdings.iter().all(|h| h.asset_id != "asset-1"),
            "asset-1 holding should be removed"
        );
        assert!(
            acc.transactions.iter().all(|t| t.id != tx.id),
            "purchase transaction should be removed"
        );
    }

    // -------------------------------------------------------------------------
    // Opening balance tests (TRX-042 through TRX-051)
    // -------------------------------------------------------------------------

    // TRX-044 — open_holding rejects quantity ≤ 0
    // AccountError::QuantityNotPositive is checked via error message;
    // the exact variant will be confirmed by the downcast once the impl imports it.
    #[test]
    fn open_holding_rejects_zero_quantity() {
        let mut acc = cash_seeded_account();
        let err = acc
            .open_holding(
                "asset-1".to_string(),
                "2024-01-01".to_string(),
                0,
                micro(100),
            )
            .unwrap_err();
        // Check via error message — AccountError::QuantityNotPositive message:
        // "Quantity must be strictly positive"
        assert!(
            err.to_string().contains("positive"),
            "expected QuantityNotPositive error, got: {err}"
        );
    }

    // TRX-044 — open_holding rejects negative quantity
    #[test]
    fn open_holding_rejects_negative_quantity() {
        let mut acc = cash_seeded_account();
        let err = acc
            .open_holding(
                "asset-1".to_string(),
                "2024-01-01".to_string(),
                from_surface(-micro(1)),
                micro(100),
            )
            .unwrap_err();
        assert!(
            err.to_string().contains("positive"),
            "expected QuantityNotPositive error, got: {err}"
        );
    }

    // TRX-045 — open_holding accepts a zero total_cost (mined / gifted / airdropped
    // position); unit_price and cost basis are 0.
    #[test]
    fn open_holding_allows_zero_total_cost() {
        let mut acc = cash_seeded_account();
        let tx = acc
            .open_holding(
                "asset-1".to_string(),
                "2024-01-01".to_string(),
                from_surface(micro(1)),
                0,
            )
            .expect("zero-cost opening balance is valid");
        assert_eq!(tx.total_amount, 0, "zero-cost position has total_amount 0");
        assert_eq!(tx.unit_price, 0, "zero-cost position has unit_price 0");
    }

    // TRX-045 — open_holding rejects negative total_cost
    #[test]
    fn open_holding_rejects_negative_total_cost() {
        let mut acc = cash_seeded_account();
        let err = acc
            .open_holding(
                "asset-1".to_string(),
                "2024-01-01".to_string(),
                from_surface(micro(1)),
                -micro(1),
            )
            .unwrap_err();
        // AccountError is in scope via `use super::*` once implemented
        assert!(
            err.downcast_ref::<AccountError>()
                .map(|e| matches!(e, AccountError::InvalidTotalCost))
                .unwrap_or(false),
            "expected InvalidTotalCost, got: {err}"
        );
    }

    // CSH-061 — an opening balance cannot target the cash line.
    #[test]
    fn open_holding_rejects_cash_line() {
        let mut acc = cash_seeded_account();
        let cash_asset_id = acc.cash_asset_id();
        let err = acc
            .open_holding(
                cash_asset_id,
                "2024-01-01".to_string(),
                micro(1),
                micro(100),
            )
            .unwrap_err();
        assert!(
            err.downcast_ref::<AccountError>()
                .map(|e| matches!(e, AccountError::OpeningBalanceOnCashAsset))
                .unwrap_or(false),
            "expected OpeningBalanceOnCashAsset, got: {err}"
        );
    }

    // TRX-046 — open_holding rejects future date
    #[test]
    fn open_holding_rejects_future_date() {
        let mut acc = cash_seeded_account();
        let err = acc
            .open_holding(
                "asset-1".to_string(),
                "2099-12-31".to_string(),
                from_surface(micro(1)),
                micro(100),
            )
            .unwrap_err();
        // AccountError::DateInFuture message: "Transaction date cannot be in the future"
        assert!(
            err.to_string().contains("future"),
            "expected DateInFuture error, got: {err}"
        );
    }

    // TRX-046 — open_holding rejects date before 1900-01-01
    #[test]
    fn open_holding_rejects_date_too_old() {
        let mut acc = cash_seeded_account();
        let err = acc
            .open_holding(
                "asset-1".to_string(),
                "1899-12-31".to_string(),
                from_surface(micro(1)),
                micro(100),
            )
            .unwrap_err();
        // AccountError::DateTooOld message: "Transaction date cannot be before 1900-01-01"
        assert!(
            err.to_string().contains("1900-01-01"),
            "expected DateTooOld error, got: {err}"
        );
    }

    // TRX-047 — open_holding stores total_amount = total_cost directly
    #[test]
    fn open_holding_sets_total_amount_equal_to_total_cost() {
        let mut acc = cash_seeded_account();
        let total_cost = micro(500); // 500.000000 in account currency
        let tx = acc
            .open_holding(
                "asset-1".to_string(),
                "2024-01-01".to_string(),
                from_surface(micro(2)),
                total_cost,
            )
            .unwrap();
        assert_eq!(
            tx.total_amount, total_cost,
            "total_amount must equal total_cost"
        );
    }

    // TRX-047 — open_holding sets fees = 0
    #[test]
    fn open_holding_sets_fees_to_zero() {
        let mut acc = cash_seeded_account();
        let tx = acc
            .open_holding(
                "asset-1".to_string(),
                "2024-01-01".to_string(),
                from_surface(micro(2)),
                micro(500),
            )
            .unwrap();
        assert_eq!(tx.fees, 0, "fees must be 0 for OpeningBalance");
    }

    // TRX-047 — open_holding sets exchange_rate = 1_000_000
    #[test]
    fn open_holding_sets_exchange_rate_to_one() {
        let mut acc = cash_seeded_account();
        let tx = acc
            .open_holding(
                "asset-1".to_string(),
                "2024-01-01".to_string(),
                from_surface(micro(2)),
                micro(500),
            )
            .unwrap();
        assert_eq!(
            tx.exchange_rate, 1_000_000,
            "exchange_rate must be 1.0 (1_000_000 micro)"
        );
    }

    // TRX-047 — open_holding computes unit_price = floor(total_cost * MICRO / quantity)
    #[test]
    fn open_holding_computes_unit_price_as_floor_of_cost_over_qty() {
        let mut acc = cash_seeded_account();
        // quantity = 3_000_000 (3.0), total_cost = 10_000_000 (10.0)
        // unit_price = floor(10_000_000 * 1_000_000 / 3_000_000) = floor(3_333_333.33) = 3_333_333
        let quantity = 3 * 1_000_000i64;
        let total_cost = 10 * 1_000_000i64;
        let tx = acc
            .open_holding(
                "asset-1".to_string(),
                "2024-01-01".to_string(),
                from_surface(quantity),
                total_cost,
            )
            .unwrap();
        let expected_unit_price = (total_cost as i128 * 1_000_000 / quantity as i128) as i64;
        assert_eq!(
            tx.unit_price, expected_unit_price,
            "unit_price must be floor(total_cost*QUANTITY_UNIT/qty)"
        );
    }

    // TRX-047 — open_holding sets transaction_type = OpeningBalance
    #[test]
    fn open_holding_sets_transaction_type_to_opening_balance() {
        let mut acc = cash_seeded_account();
        let tx = acc
            .open_holding(
                "asset-1".to_string(),
                "2024-01-01".to_string(),
                from_surface(micro(1)),
                micro(100),
            )
            .unwrap();
        assert_eq!(tx.transaction_type, TransactionType::OpeningBalance);
    }

    // TRX-048 — OpeningBalance participates in VWAP identically to Purchase
    // 1 OpeningBalance of 2 units @ total 200 + 1 Purchase of 2 units @ 200
    // VWAP = (200 + 200) / 4 = 100
    #[test]
    fn open_holding_participates_in_vwap_identically_to_purchase() {
        let mut acc = cash_seeded_account();
        // OpeningBalance: 2 units, total_cost = 200
        acc.open_holding(
            "asset-1".to_string(),
            "2024-01-01".to_string(),
            from_surface(micro(2)),
            micro(200),
        )
        .unwrap();
        // Purchase: 2 units @ 100 each → total = 200
        acc.buy_holding(
            "asset-1".to_string(),
            "2024-02-01".to_string(),
            from_surface(micro(2)),
            micro(100),
            micro(1),
            0,
            None,
            None,
        )
        .unwrap();

        let h = acc
            .holdings
            .iter()
            .find(|h| h.asset_id == "asset-1")
            .unwrap();
        // VWAP = (200 + 200) / (2 + 2) = 100
        assert_eq!(
            h.quantity,
            crate::shared::domain::quantity::from_surface(micro(4)),
            "total quantity must accumulate"
        );
        assert_eq!(
            h.average_price,
            micro(100),
            "VWAP must include OpeningBalance"
        );
    }

    // TRX-049 — multiple OpeningBalance entries allowed for same (account, asset) pair
    #[test]
    fn open_holding_allows_multiple_for_same_pair() {
        let mut acc = cash_seeded_account();
        let r1 = acc
            .open_holding(
                "asset-1".to_string(),
                "2023-01-01".to_string(),
                from_surface(micro(1)),
                micro(100),
            )
            .cloned();
        let r2 = acc
            .open_holding(
                "asset-1".to_string(),
                "2023-06-01".to_string(),
                from_surface(micro(2)),
                micro(200),
            )
            .cloned();
        assert!(r1.is_ok(), "first open_holding must succeed");
        assert!(r2.is_ok(), "second open_holding must succeed for same pair");
        let h = acc
            .holdings
            .iter()
            .find(|h| h.asset_id == "asset-1")
            .unwrap();
        assert_eq!(
            h.quantity,
            crate::shared::domain::quantity::from_surface(micro(3)),
            "quantities must accumulate across multiple openings"
        );
    }

    // TRX-051 (backend) — correct_transaction on an OpeningBalance row recomputes
    // total_amount = quantity * unit_price / QUANTITY_UNIT (not TRX-026 purchase formula)
    // TRX-051 / DEBT-033 — an opening balance corrected with its typed total cost stores
    // that total verbatim and derives the unit price by the TRX-047 rule.
    #[test]
    fn trx_051_opening_balance_correction_keeps_the_typed_total_and_derives_the_unit_price() {
        let mut acc = cash_seeded_account();
        let tx = acc
            .open_holding(
                "asset-1".to_string(),
                "2024-01-01".to_string(),
                from_surface(micro(2)),
                micro(200),
            )
            .unwrap()
            .clone();

        let corrected = acc
            .correct_transaction(
                &tx.id,
                "2024-01-01".to_string(),
                from_surface(micro(3)),
                0,
                1_000_000,
                0,
                Some(micro(100)),
                None,
            )
            .unwrap();

        assert_eq!(corrected.total_amount, micro(100));
        assert_eq!(corrected.unit_price, 33_333_333, "floor(100 / 3) in micros");
    }

    // TRX-045 / DEBT-033 — a corrected opening balance rejects a negative total cost.
    #[test]
    fn trx_051_opening_balance_correction_rejects_a_negative_total() {
        let mut acc = cash_seeded_account();
        let tx = acc
            .open_holding(
                "asset-1".to_string(),
                "2024-01-01".to_string(),
                from_surface(micro(2)),
                micro(200),
            )
            .unwrap()
            .clone();

        let negative = acc.correct_transaction(
            &tx.id,
            "2024-01-01".to_string(),
            from_surface(micro(2)),
            0,
            1_000_000,
            0,
            Some(-1),
            None,
        );
        assert!(negative.is_err());

        let zero_quantity = acc.correct_transaction(
            &tx.id,
            "2024-01-01".to_string(),
            0,
            0,
            1_000_000,
            0,
            Some(micro(100)),
            None,
        );
        assert!(
            zero_quantity.is_err(),
            "a zero quantity is refused, not divided by"
        );
    }

    #[test]
    fn correct_transaction_on_opening_balance_recomputes_total_from_qty_and_price() {
        let mut acc = cash_seeded_account();
        // Create an opening balance: 2 units, total_cost = 200 → unit_price = 100_000_000
        let tx = acc
            .open_holding(
                "asset-1".to_string(),
                "2024-01-01".to_string(),
                from_surface(micro(2)),
                micro(200),
            )
            .unwrap()
            .clone();

        // Correct it: change quantity to 3, keep unit_price from original (100_000_000 micro = 100)
        // For OpeningBalance correction: total_amount = floor(3_000_000 * 100_000_000 / 1_000_000)
        //   = 300_000_000 (300.0)
        // NOT the TRX-026 purchase formula with exchange_rate
        let corrected = acc
            .correct_transaction(
                &tx.id,
                "2024-01-01".to_string(),
                from_surface(micro(3)), // new quantity
                tx.unit_price,          // keep same unit_price
                1_000_000,              // exchange_rate (must be 1 for OpeningBalance)
                0,                      // fees (must be 0 for OpeningBalance)
                None,                   // total_amount (typed-total mode unused here)
                None,
            )
            .unwrap();

        // total_amount should be floor(qty * unit_price / QUANTITY_UNIT) — not using exchange_rate
        let expected = (micro(3) as i128 * tx.unit_price as i128 / 1_000_000) as i64;
        assert_eq!(
            corrected.total_amount, expected,
            "corrected OpeningBalance total_amount must use qty*unit_price/QUANTITY_UNIT formula"
        );
    }

    // TRX-047 — open_holding does NOT apply TRX-026 formula (no exchange_rate factor)
    #[test]
    fn open_holding_total_amount_ignores_exchange_rate() {
        let mut acc = cash_seeded_account();
        // total_cost = 1_000_000 (1.0 unit), quantity = 1_000_000 (1.0)
        // TRX-026 would multiply by exchange_rate — but open_holding must not
        let tx = acc
            .open_holding(
                "asset-1".to_string(),
                "2024-01-01".to_string(),
                from_surface(micro(1)),
                micro(1),
            )
            .unwrap();
        // total_amount must be exactly total_cost — regardless of any implied exchange_rate
        assert_eq!(tx.total_amount, micro(1));
        // exchange_rate is always 1_000_000 (1.0) per TRX-047
        assert_eq!(tx.exchange_rate, 1_000_000);
    }

    // SEL-026 — cancel_transaction retains holding at qty=0 when other transactions remain
    #[test]
    fn cancel_transaction_retains_holding_when_transactions_remain() {
        let mut acc = cash_seeded_account();
        acc.buy_holding(
            "asset-1".to_string(),
            "2024-01-01".to_string(),
            from_surface(micro(2)),
            micro(100),
            micro(1),
            0,
            None,
            None,
        )
        .unwrap();
        let sell_tx = acc
            .sell_holding(
                "asset-1".to_string(),
                "2024-06-01".to_string(),
                from_surface(micro(2)),
                micro(150),
                micro(1),
                0,
                None,
                None,
            )
            .unwrap()
            .clone();

        // Cancel the sell → holding should remain at qty=2 with VWAP=100
        acc.cancel_transaction(&sell_tx.id).unwrap();

        let h = acc
            .holdings
            .iter()
            .find(|h| h.asset_id == "asset-1")
            .unwrap();
        assert_eq!(
            h.quantity,
            crate::shared::domain::quantity::from_surface(micro(2))
        );
        assert_eq!(h.average_price, micro(100));
    }

    // -------------------------------------------------------------------------
    // CSH spec coverage — dedicated assertions for the rules listed in
    // docs/spec/cash-tracking.md. See docs/todo.md "(backend) Cash spec backend
    // test coverage gaps" for the spec-checker run that surfaced them.
    // -------------------------------------------------------------------------

    // CSH-012 — Cash Holding lazy creation: a fresh account has no Cash Holding;
    // the first Deposit creates it and sets quantity = deposited amount.
    #[test]
    fn csh_012_first_deposit_lazily_creates_cash_holding() {
        let mut acc = base_account();
        assert!(
            acc.holdings.is_empty(),
            "fresh account must have no holdings"
        );
        assert_eq!(acc.cash_holding_quantity(), 0);

        acc.record_deposit("2020-01-01".to_string(), 500_000_000, None)
            .unwrap();

        assert_eq!(acc.cash_holding_quantity(), 500_000_000);
        let cash = acc
            .holdings
            .iter()
            .find(|h| h.asset_id == acc.cash_asset_id())
            .expect("cash holding must exist after first deposit");
        assert_eq!(cash.quantity, 500_000_000);
        assert_eq!(cash.average_price, 1_000_000, "cash VWAP is constant 1.0");
    }

    // CSH-013 — the Cash Holding persists for the account's lifetime: cancelling the
    // last deposit leaves it at quantity 0, never deleted.
    #[test]
    fn csh_013_cash_holding_persists_at_zero_when_last_deposit_cancelled() {
        let mut acc = base_account();
        let dep = acc
            .record_deposit("2020-01-01".to_string(), 500_000_000, None)
            .unwrap()
            .clone();
        assert!(acc.cash_holding_quantity() > 0);

        acc.cancel_transaction(&dep.id).unwrap();

        let cash = acc
            .holdings
            .iter()
            .find(|h| h.asset_id == acc.cash_asset_id())
            .expect("cash holding must persist after the last deposit is cancelled");
        assert_eq!(cash.quantity, 0, "cash holding stays at zero, not deleted");
        assert!(
            !acc.pending_changes.iter().any(|c| matches!(
                c,
                AccountChange::HoldingDeleted { asset_id, .. }
                    if asset_id == &acc.cash_asset_id()
            )),
            "no HoldingDeleted change may be queued for the cash asset (CSH-013)"
        );
        assert!(
            acc.pending_changes.iter().any(|c| matches!(
                c,
                AccountChange::HoldingUpserted(h)
                    if h.asset_id == acc.cash_asset_id() && h.quantity == 0
            )),
            "cash holding must be upserted at zero"
        );
    }

    // IMP-035 — a refused purchase leaves the account as it was: its transaction, its queued
    // changes and the holding its replay had already upserted all gone.
    #[test]
    fn attempt_leaves_the_account_as_it_was_when_refused() {
        let mut acc = base_account();
        acc.seed_cash_holding();
        let (transactions, pending, holdings) = (
            acc.transactions.len(),
            acc.pending_changes.len(),
            acc.holdings.len(),
        );
        let refused = acc.attempt(|account| {
            account
                .buy_holding(
                    "asset-1".to_string(),
                    "2024-01-02".to_string(),
                    from_surface(1_000_000),
                    1_000_000,
                    1_000_000,
                    0,
                    None,
                    None,
                )
                .map(|_| ())
                .map_err(|_| AccountError::DatabaseError)
        });
        assert!(refused.is_err());
        assert_eq!(acc.transactions.len(), transactions);
        assert_eq!(acc.pending_changes.len(), pending);
        assert_eq!(acc.holdings.len(), holdings);
    }

    // IMP-035A — a day tried with the cash guard set aside takes a debit the cash does not
    // cover, names it short, and leaves the account as it was once refused.
    #[test]
    fn imp_035a_a_day_tried_with_the_cash_aside_is_undone_when_refused() {
        let mut acc = cash_seeded_account();
        let transactions = acc.transactions.len();
        let before = acc.cash_holding_quantity();
        let withdrawal = Transaction::new_withdrawal(
            acc.id.clone(),
            acc.cash_asset_id(),
            "2024-01-02".to_string(),
            before + 1_000_000,
            None,
        )
        .expect("withdrawal");

        let tried: StdResult<(), bool> = acc.attempt_cash_aside(|account| {
            let taken = account.apply_withdrawal(withdrawal).is_ok();
            let short = account.cash_shortfall(&[]).is_some();
            let covered = account
                .cash_shortfall(&[account.transactions[transactions].id.clone()])
                .is_none();
            Err(taken && short && covered)
        });

        assert_eq!(tried, Err(true));
        assert_eq!(acc.cash_holding_quantity(), before);
        assert_eq!(acc.transactions.len(), transactions);
    }

    /// Withdrawals of `amounts` on 2024-03-01 put in `acc` with the cash guard set aside;
    /// each as the day's cash judges it, with a deposit allowed or not.
    fn day_debits(acc: &mut Account, amounts: &[(i64, bool)]) -> Vec<DayDebit> {
        let tried: StdResult<Vec<DayDebit>, ()> = acc.attempt_cash_aside(|account| {
            Ok(amounts
                .iter()
                .map(|(amount, fundable)| {
                    let withdrawal = Transaction::new_withdrawal(
                        account.id.clone(),
                        account.cash_asset_id(),
                        "2024-03-01".to_string(),
                        *amount,
                        None,
                    )
                    .unwrap();
                    let taken = account.apply_withdrawal(withdrawal).unwrap();
                    DayDebit {
                        id: taken.id,
                        amount: *amount,
                        fundable: *fundable,
                    }
                })
                .collect())
        });
        tried.unwrap()
    }

    // IMP-038 — each debit of a day takes the smallest deposit that covers it, counting
    // the debits before it and the deposits added for them; one the cash covers takes none.
    #[test]
    fn imp_038_each_debit_takes_the_smallest_deposit_that_covers_it() {
        let mut acc = base_account();
        acc.record_deposit("2024-03-01".to_string(), micro(100), None)
            .unwrap();
        let debits = day_debits(
            &mut acc,
            &[(micro(60), true), (micro(70) + 1, true), (micro(5), true)],
        );

        let rulings = acc.rule_day_debits("2024-03-01", &debits);

        assert!(
            matches!(
                rulings.as_slice(),
                [
                    None,
                    Some(CashRuling::Funded(30_000_001)),
                    Some(CashRuling::Funded(5_000_000)),
                ]
            ),
            "{rulings:?}"
        );
    }

    // IMP-035A / CSH-080 — a debit that takes no deposit is refused with the cash before
    // it, and the debits after it are judged without it.
    #[test]
    fn imp_035a_a_debit_refused_leaves_its_cash_to_the_next() {
        let mut acc = base_account();
        acc.record_deposit("2024-03-01".to_string(), micro(100), None)
            .unwrap();
        let debits = day_debits(
            &mut acc,
            &[(micro(60), false), (micro(70), false), (micro(40), false)],
        );

        let rulings = acc.rule_day_debits("2024-03-01", &debits);

        assert!(
            matches!(
                rulings.as_slice(),
                [
                    None,
                    Some(CashRuling::Refused(AccountError::InsufficientCash {
                        current_balance_micros: 40_000_000,
                        ..
                    })),
                    None,
                ]
            ),
            "{rulings:?}"
        );
    }

    // CSH-012 — eager seed: a fresh account gains a 0-balance cash holding and an
    // upsert change; calling twice is idempotent.
    #[test]
    fn csh_012_seed_cash_holding_creates_zero_balance_holding() {
        let mut acc = base_account();
        assert!(
            !acc.holdings
                .iter()
                .any(|h| h.asset_id == acc.cash_asset_id()),
            "fresh account has no cash holding before seeding"
        );

        acc.seed_cash_holding();

        let cash = acc
            .holdings
            .iter()
            .find(|h| h.asset_id == acc.cash_asset_id())
            .expect("seed_cash_holding must create the cash holding");
        assert_eq!(cash.quantity, 0);
        assert_eq!(cash.average_price, 1_000_000, "cash VWAP is constant 1.0");
        assert!(
            acc.pending_changes.iter().any(|c| matches!(
                c,
                AccountChange::HoldingUpserted(h)
                    if h.asset_id == acc.cash_asset_id() && h.quantity == 0
            )),
            "HoldingUpserted must be queued for the seeded cash holding"
        );

        // Idempotent — a second call does not add a duplicate.
        acc.seed_cash_holding();
        assert_eq!(
            acc.holdings
                .iter()
                .filter(|h| h.asset_id == acc.cash_asset_id())
                .count(),
            1
        );
    }

    // CSH-022 — Deposit creation: cash quantity rises by amount; AccountChanges
    // include TransactionInserted (the deposit) + HoldingUpserted (cash).
    #[test]
    fn csh_022_deposit_emits_transaction_and_holding_changes() {
        let mut acc = base_account();
        let tx = acc
            .record_deposit("2020-01-01".to_string(), 750_000_000, None)
            .unwrap()
            .clone();

        assert_eq!(acc.cash_holding_quantity(), 750_000_000);
        assert_eq!(tx.transaction_type, TransactionType::Deposit);
        assert_eq!(tx.total_amount, 750_000_000);
        assert!(
            acc.pending_changes.iter().any(|c| matches!(
                c,
                AccountChange::TransactionInserted(t) if t.id == tx.id
            )),
            "TransactionInserted must be queued for the deposit"
        );
        assert!(
            acc.pending_changes.iter().any(|c| matches!(
                c,
                AccountChange::HoldingUpserted(h)
                    if h.asset_id == acc.cash_asset_id() && h.quantity == 750_000_000
            )),
            "HoldingUpserted must reflect the new cash balance"
        );
    }

    // CSH-023 — Deposit edit re-applies chronological replay; the cash holding
    // reflects the new amount.
    #[test]
    fn csh_023_deposit_edit_replays_cash_holding() {
        let mut acc = base_account();
        let dep = acc
            .record_deposit("2020-01-01".to_string(), 500_000_000, None)
            .unwrap()
            .clone();

        acc.correct_transaction(
            &dep.id,
            "2020-01-01".to_string(),
            from_surface(900_000_000),
            1_000_000,
            1_000_000,
            0,
            None, // total_amount (typed-total mode unused here)
            None,
        )
        .unwrap();

        assert_eq!(
            acc.cash_holding_quantity(),
            crate::shared::domain::quantity::from_surface(900_000_000),
            "edited deposit must drive the new cash balance"
        );
    }

    // CSH-024 — Deposit delete is rejected when the chronological replay would
    // leave a remaining Withdrawal in violation of CSH-080.
    #[test]
    fn csh_024_deposit_delete_rejected_when_replay_would_overdraw() {
        let mut acc = base_account();
        let dep = acc
            .record_deposit("2020-01-01".to_string(), 1_000_000_000, None)
            .unwrap()
            .clone();
        acc.record_withdrawal("2020-02-01".to_string(), 800_000_000, None)
            .unwrap();

        let err = acc.cancel_transaction(&dep.id).unwrap_err();
        assert!(
            matches!(
                err.downcast_ref::<AccountError>(),
                Some(AccountError::InsufficientCash { .. })
            ),
            "expected InsufficientCash, got: {err}"
        );
    }

    // CSH-032 — Withdrawal creation: cash quantity decreases by amount; queues
    // both TransactionInserted and HoldingUpserted changes.
    #[test]
    fn csh_032_withdrawal_emits_transaction_and_holding_changes() {
        let mut acc = cash_seeded_account();
        let opening = acc.cash_holding_quantity();
        let wtx = acc
            .record_withdrawal("2020-02-01".to_string(), 250_000_000, None)
            .unwrap()
            .clone();

        assert_eq!(acc.cash_holding_quantity(), opening - 250_000_000);
        assert_eq!(wtx.transaction_type, TransactionType::Withdrawal);
        assert!(
            acc.pending_changes.iter().any(|c| matches!(
                c,
                AccountChange::TransactionInserted(t) if t.id == wtx.id
            )),
            "TransactionInserted must be queued for the withdrawal"
        );
        assert!(
            acc.pending_changes.iter().any(|c| matches!(
                c,
                AccountChange::HoldingUpserted(h) if h.asset_id == acc.cash_asset_id()
            )),
            "HoldingUpserted must be queued reflecting the new balance"
        );
    }

    // CSH-033 — Withdrawal edit re-applies replay; updated amount is reflected
    // in the cash balance.
    #[test]
    fn csh_033_withdrawal_edit_replays_cash_holding() {
        let mut acc = cash_seeded_account();
        let opening = acc.cash_holding_quantity();
        let wtx = acc
            .record_withdrawal("2020-02-01".to_string(), 200_000_000, None)
            .unwrap()
            .clone();
        acc.correct_transaction(
            &wtx.id,
            "2020-02-01".to_string(),
            500_000_000,
            1_000_000,
            1_000_000,
            0,
            None, // total_amount (typed-total mode unused here)
            None,
        )
        .unwrap();
        assert_eq!(acc.cash_holding_quantity(), opening - 500_000_000);
    }

    // CSH-034 — Withdrawal delete only ever raises the running balance, so it
    // never produces an InsufficientCash rejection.
    #[test]
    fn csh_034_withdrawal_delete_never_raises_insufficient_cash() {
        let mut acc = cash_seeded_account();
        let opening = acc.cash_holding_quantity();
        let wtx = acc
            .record_withdrawal("2020-02-01".to_string(), 400_000_000, None)
            .unwrap()
            .clone();
        acc.cancel_transaction(&wtx.id)
            .expect("deleting a withdrawal must succeed — it can only raise the cash balance");
        assert_eq!(acc.cash_holding_quantity(), opening);
    }

    // CSH-040 — Purchase debits cash by total_amount alongside its asset-side effect.
    #[test]
    fn csh_040_purchase_debits_cash_by_total_amount() {
        let mut acc = cash_seeded_account();
        let opening = acc.cash_holding_quantity();
        // 2 units × 100 = 200 base; × exchange_rate 1.0 + fees 0 → total = 200.
        acc.buy_holding(
            "asset-1".to_string(),
            "2024-01-01".to_string(),
            from_surface(micro(2)),
            micro(100),
            micro(1),
            0,
            None,
            None,
        )
        .unwrap();
        assert_eq!(
            acc.cash_holding_quantity(),
            opening - micro(200),
            "purchase must debit cash by total_amount (qty×price)"
        );
    }

    // CSH-041 — Purchase eligibility: rejected with InsufficientCash when no
    // Cash Holding exists or its balance < total_amount.
    #[test]
    fn csh_041_purchase_rejected_with_insufficient_cash() {
        let mut acc = base_account(); // no cash deposit at all
        let err = acc
            .buy_holding(
                "asset-1".to_string(),
                "2024-01-01".to_string(),
                from_surface(micro(1)),
                micro(100),
                micro(1),
                0,
                None,
                None,
            )
            .unwrap_err();
        assert!(
            matches!(
                err.downcast_ref::<AccountError>(),
                Some(AccountError::InsufficientCash { .. })
            ),
            "expected InsufficientCash, got: {err}"
        );
    }

    // CSH-042 — Purchase edit re-runs the chronological replay; an edit that
    // would leave a later cash-debit in violation is rejected.
    #[test]
    fn csh_042_purchase_edit_rejected_when_replay_would_overdraw() {
        // Start with a tight cash budget so the edit pushes us over.
        let mut acc = base_account();
        acc.record_deposit("2020-01-01".to_string(), micro(300), None)
            .unwrap();
        let buy_tx = acc
            .buy_holding(
                "asset-1".to_string(),
                "2024-01-01".to_string(),
                from_surface(micro(1)),
                micro(100),
                micro(1),
                0,
                None,
                None,
            )
            .unwrap()
            .clone();
        // Re-edit to require 500 EUR — only 300 is available.
        let err = acc
            .correct_transaction(
                &buy_tx.id,
                "2024-01-01".to_string(),
                from_surface(micro(5)),
                micro(100),
                micro(1),
                0,
                None, // total_amount (typed-total mode unused here)
                None,
            )
            .unwrap_err();
        assert!(
            matches!(
                err.downcast_ref::<AccountError>(),
                Some(AccountError::InsufficientCash { .. })
            ),
            "expected InsufficientCash on overspending edit, got: {err}"
        );
    }

    // CSH-043 — Purchase delete returns cash; never violates CSH-080.
    #[test]
    fn csh_043_purchase_delete_returns_cash() {
        let mut acc = cash_seeded_account();
        let pre = acc.cash_holding_quantity();
        let buy_tx = acc
            .buy_holding(
                "asset-1".to_string(),
                "2024-01-01".to_string(),
                from_surface(micro(2)),
                micro(100),
                micro(1),
                0,
                None,
                None,
            )
            .unwrap()
            .clone();
        assert_eq!(acc.cash_holding_quantity(), pre - micro(200));
        acc.cancel_transaction(&buy_tx.id).unwrap();
        assert_eq!(
            acc.cash_holding_quantity(),
            pre,
            "deleting the buy must restore cash to its pre-buy balance"
        );
    }

    // CSH-050 — Sell credits cash and lazy-creates the Cash Holding when this
    // is the first cash-affecting transaction (no prior Deposit).
    #[test]
    fn csh_050_sell_credits_cash_and_lazy_creates_holding() {
        // Seed a holding directly via open_holding so we can sell without the
        // CSH-041 cash-prerequisite of a Deposit.
        let mut acc = base_account();
        acc.open_holding(
            "asset-1".to_string(),
            "2024-01-01".to_string(),
            from_surface(micro(10)),
            micro(1_000),
        )
        .unwrap();
        assert_eq!(acc.cash_holding_quantity(), 0, "no cash before the sell");

        acc.sell_holding(
            "asset-1".to_string(),
            "2024-06-01".to_string(),
            from_surface(micro(2)),
            micro(150),
            micro(1),
            0,
            None,
            None,
        )
        .unwrap();

        // Sell of 2 × 150 = 300 credits cash by total_amount.
        assert_eq!(
            acc.cash_holding_quantity(),
            micro(300),
            "sell must credit cash by total_amount and lazy-create the holding"
        );
    }

    // CSH-080 — InsufficientCash payload's current_balance_micros equals the
    // cash holding's balance immediately before the rejected mutation would have
    // applied (so the FE can render it without a follow-up fetch).
    #[test]
    fn csh_080_insufficient_cash_payload_carries_pre_mutation_balance() {
        let mut acc = base_account();
        acc.record_deposit("2020-01-01".to_string(), 300_000_000, None)
            .unwrap();
        // Withdrawal of 500 against a balance of 300 → reject with current=300.
        let err = acc
            .record_withdrawal("2020-02-01".to_string(), 500_000_000, None)
            .unwrap_err();
        match err {
            AccountError::InsufficientCash {
                current_balance_micros,
                currency,
            } => {
                assert_eq!(current_balance_micros, 300_000_000);
                assert_eq!(currency, "EUR");
            }
            other => panic!("expected InsufficientCash{{300_000_000, EUR}}, got: {other:?}"),
        }
    }

    /// A purchase of one unit of `asset` at `price` on `date`.
    fn buy_one(acc: &mut Account, asset: &str, date: &str, price: i64) {
        acc.buy_holding(
            asset.to_string(),
            date.to_string(),
            from_surface(micro(1)),
            price,
            micro(1),
            0,
            None,
            None,
        )
        .unwrap();
    }

    // CSH-082 — within a day every credit comes before every debit, whichever was entered
    // first: a deposit entered after a purchase of its day funds it once the earlier
    // deposit is removed.
    #[test]
    fn csh_082_a_days_deposit_entered_after_a_purchase_funds_it() {
        let mut acc = base_account();
        let first = acc
            .record_deposit("2024-03-01".to_string(), micro(100), None)
            .unwrap();
        buy_one(&mut acc, "asset-1", "2024-03-01", micro(100));
        acc.record_deposit("2024-03-01".to_string(), micro(100), None)
            .unwrap();

        acc.cancel_transaction(&first.id)
            .expect("the day's later deposit funds the purchase");

        assert_eq!(acc.cash_holding_quantity(), 0);
    }

    // CSH-082 — a sale's proceeds are a credit of their day: they fund a purchase entered
    // before the sale.
    #[test]
    fn csh_082_a_days_sale_funds_a_purchase_entered_before_it() {
        let mut acc = base_account();
        acc.open_holding(
            "asset-1".to_string(),
            "2024-01-01".to_string(),
            from_surface(micro(10)),
            micro(1_000),
        )
        .unwrap();
        let deposit = acc
            .record_deposit("2024-03-01".to_string(), micro(100), None)
            .unwrap();
        buy_one(&mut acc, "asset-2", "2024-03-01", micro(100));
        acc.sell_holding(
            "asset-1".to_string(),
            "2024-03-01".to_string(),
            from_surface(micro(2)),
            micro(150),
            micro(1),
            0,
            None,
            None,
        )
        .unwrap();

        acc.cancel_transaction(&deposit.id)
            .expect("the day's sale funds the purchase");

        assert_eq!(acc.cash_holding_quantity(), micro(200));
    }

    // CSH-080 / CSH-082 — the cash is short only when a day would end below zero; the
    // refusal names the cash before the debit that cannot be covered, the day's credits in.
    #[test]
    fn csh_082_a_day_that_would_end_below_zero_is_refused() {
        let mut acc = base_account();
        let before = acc
            .record_deposit("2024-03-01".to_string(), micro(200), None)
            .unwrap();
        acc.record_withdrawal("2024-03-02".to_string(), micro(120), None)
            .unwrap();
        acc.record_deposit("2024-03-02".to_string(), micro(50), None)
            .unwrap();

        let refused = acc.cancel_transaction(&before.id).unwrap_err();

        assert!(
            matches!(
                refused.downcast_ref::<AccountError>(),
                Some(AccountError::InsufficientCash {
                    current_balance_micros: 50_000_000,
                    ..
                })
            ),
            "{refused:?}"
        );
        assert_eq!(acc.cash_holding_quantity(), micro(130));
    }

    // CSH-031 — a withdrawal is judged on its date: the cash a later deposit brings does
    // not cover it.
    #[test]
    fn csh_031_a_withdrawal_dated_before_the_deposit_is_refused() {
        let mut acc = base_account();
        acc.record_deposit("2024-03-10".to_string(), micro(100), None)
            .unwrap();

        let refused = acc
            .record_withdrawal("2024-03-05".to_string(), micro(50), None)
            .unwrap_err();

        assert!(
            matches!(
                refused,
                AccountError::InsufficientCash {
                    current_balance_micros: 0,
                    ..
                }
            ),
            "{refused:?}"
        );
        assert_eq!(acc.cash_holding_quantity(), micro(100));
    }

    // CSH-031 / CSH-080 — a withdrawal dated back that leaves a later day short is refused,
    // with the cash before that day's debit.
    #[test]
    fn csh_031_a_withdrawal_dated_back_cannot_leave_a_later_day_short() {
        let mut acc = base_account();
        acc.record_deposit("2024-03-01".to_string(), micro(100), None)
            .unwrap();
        acc.record_withdrawal("2024-03-10".to_string(), micro(80), None)
            .unwrap();

        let refused = acc
            .record_withdrawal("2024-03-05".to_string(), micro(50), None)
            .unwrap_err();

        assert!(
            matches!(
                refused,
                AccountError::InsufficientCash {
                    current_balance_micros: 50_000_000,
                    ..
                }
            ),
            "{refused:?}"
        );
        assert_eq!(acc.cash_holding_quantity(), micro(20));
    }

    // CSH-082A — a debit is judged with what is recorded: a purchase only a deposit of its
    // day not yet recorded would fund is refused, and taken once the deposit is recorded.
    #[test]
    fn csh_082a_a_purchase_waits_for_the_deposit_of_its_day() {
        let mut unfunded = base_account();
        unfunded.seed_cash_holding();
        let refused = unfunded.buy_holding(
            "asset-1".to_string(),
            "2024-03-01".to_string(),
            from_surface(micro(1)),
            micro(100),
            micro(1),
            0,
            None,
            None,
        );
        assert!(refused.is_err());

        let mut acc = base_account();
        acc.record_deposit("2024-03-01".to_string(), micro(100), None)
            .unwrap();
        buy_one(&mut acc, "asset-1", "2024-03-01", micro(100));

        assert_eq!(acc.cash_holding_quantity(), 0);
    }

    // CSH-051 — Sell delete triggers replay across both the sold-asset holding
    // and the Cash Holding; cash returns to its pre-sell balance.
    #[test]
    fn csh_051_sell_delete_replays_cash_holding() {
        let mut acc = base_account();
        acc.open_holding(
            "asset-1".to_string(),
            "2024-01-01".to_string(),
            from_surface(micro(10)),
            micro(1_000),
        )
        .unwrap();
        let sell_tx = acc
            .sell_holding(
                "asset-1".to_string(),
                "2024-06-01".to_string(),
                from_surface(micro(2)),
                micro(150),
                micro(1),
                0,
                None,
                None,
            )
            .unwrap()
            .clone();
        assert_eq!(acc.cash_holding_quantity(), micro(300));

        acc.cancel_transaction(&sell_tx.id).unwrap();

        // After the sell is gone, no cash-affecting tx remains → cash holding
        // cleared per CSH-013.
        assert_eq!(
            acc.cash_holding_quantity(),
            0,
            "deleting the only cash-affecting tx must reset cash to 0"
        );
    }

    // --- apply_deposit / apply_withdrawal aggregate-method tests ---
    // These cover the new aggregate-level entry points directly. CSH-021/CSH-031
    // (AmountNotPositive) cases stay in the record_* wrapper tests since that
    // framing lives in the wrapper, not in apply_*.

    // CSH-022 — apply_deposit pushes to history, queues TransactionInserted,
    // and replays the cash holding (lazy-creates per CSH-012).
    #[test]
    fn apply_deposit_pushes_tx_and_replays_cash_holding() {
        let mut acc = base_account();
        let tx = Transaction::new_deposit(
            acc.id.clone(),
            acc.cash_asset_id(),
            "2020-01-01".to_string(),
            micro(500),
            None,
        )
        .unwrap();
        let returned = acc.apply_deposit(tx.clone()).unwrap();
        assert_eq!(returned.id, tx.id);
        assert_eq!(acc.transactions.len(), 1);
        assert_eq!(acc.cash_holding_quantity(), micro(500));
        assert!(acc
            .pending_changes
            .iter()
            .any(|c| matches!(c, AccountChange::TransactionInserted(_))));
    }

    // CSH-080 — apply_withdrawal rejects when current cash balance is below the
    // requested amount, and the rejected transaction is NOT left in
    // self.transactions (eligibility runs before any mutation).
    #[test]
    fn apply_withdrawal_rejects_when_insufficient_cash() {
        let mut acc = base_account();
        // No deposit → cash balance is 0.
        let tx = Transaction::new_withdrawal(
            acc.id.clone(),
            acc.cash_asset_id(),
            "2020-01-01".to_string(),
            micro(100),
            None,
        )
        .unwrap();
        let err = acc.apply_withdrawal(tx).unwrap_err();
        assert!(
            matches!(
                err,
                AccountError::InsufficientCash {
                    current_balance_micros: 0,
                    ..
                }
            ),
            "expected InsufficientCash{{0,…}}, got: {err:?}"
        );
        assert!(acc.transactions.is_empty(), "rejected tx must not be kept");
    }

    // CSH-080 — apply_withdrawal succeeds when balance >= requested amount and
    // the new running balance is reflected by the cash holding.
    #[test]
    fn apply_withdrawal_succeeds_when_balance_sufficient() {
        let mut acc = cash_seeded_account();
        let before = acc.cash_holding_quantity();
        let tx = Transaction::new_withdrawal(
            acc.id.clone(),
            acc.cash_asset_id(),
            "2020-02-01".to_string(),
            micro(200),
            None,
        )
        .unwrap();
        acc.apply_withdrawal(tx).unwrap();
        assert_eq!(acc.cash_holding_quantity(), before - micro(200));
    }

    // -------------------------------------------------------------------------
    // DIV-023 / DIV-024 — apply_dividend aggregate-root method
    // -------------------------------------------------------------------------

    // DIV-023 — apply_dividend credits the cash holding by total_amount and
    // lazy-creates the Cash Holding when absent (first cash event, CSH-012).
    #[test]
    fn div_023_apply_dividend_credits_cash_and_lazy_creates_holding() {
        let mut acc = base_account();
        // Open a non-cash position so the paying asset has a holding.
        acc.open_holding(
            "asset-aapl".to_string(),
            "2024-01-01".to_string(),
            from_surface(micro(10)),
            micro(1_000),
        )
        .unwrap();
        assert_eq!(
            acc.cash_holding_quantity(),
            0,
            "no cash before the dividend"
        );

        let tx = Transaction::new_dividend(
            acc.id.clone(),
            "asset-aapl".to_string(),
            "2024-06-15".to_string(),
            micro(200), // 200 in asset ccy, rate=1 → 200 account ccy
            1_000_000,
            None,
        )
        .unwrap();
        acc.apply_dividend(tx.clone()).unwrap();

        assert_eq!(
            acc.cash_holding_quantity(),
            micro(200),
            "dividend must credit cash by total_amount"
        );
    }

    // DIV-024 — apply_dividend does NOT change the paying asset's holding
    // quantity, average_price, or total_realized_pnl.
    #[test]
    fn div_024_apply_dividend_leaves_paying_asset_holding_unchanged() {
        let mut acc = base_account();
        acc.open_holding(
            "asset-aapl".to_string(),
            "2024-01-01".to_string(),
            from_surface(micro(10)),
            micro(1_000),
        )
        .unwrap();
        let holding_before = acc
            .holdings
            .iter()
            .find(|h| h.asset_id == "asset-aapl")
            .unwrap()
            .clone();

        let tx = Transaction::new_dividend(
            acc.id.clone(),
            "asset-aapl".to_string(),
            "2024-06-15".to_string(),
            micro(200),
            1_000_000,
            None,
        )
        .unwrap();
        acc.apply_dividend(tx).unwrap();

        let holding_after = acc
            .holdings
            .iter()
            .find(|h| h.asset_id == "asset-aapl")
            .unwrap();
        assert_eq!(
            holding_after.quantity, holding_before.quantity,
            "dividend must not change paying asset quantity"
        );
        assert_eq!(
            holding_after.average_price, holding_before.average_price,
            "dividend must not change paying asset average_price"
        );
        assert_eq!(
            holding_after.total_realized_pnl, holding_before.total_realized_pnl,
            "dividend must not change paying asset realized_pnl"
        );
    }

    // DIV-023 — apply_dividend queues TransactionInserted and HoldingUpserted
    // (for the cash holding) in pending_changes — no change for paying asset.
    #[test]
    fn div_023_apply_dividend_queues_correct_pending_changes() {
        let mut acc = base_account();
        acc.open_holding(
            "asset-aapl".to_string(),
            "2024-01-01".to_string(),
            from_surface(micro(10)),
            micro(1_000),
        )
        .unwrap();
        acc.pending_changes.clear(); // isolate from open_holding changes

        let tx = Transaction::new_dividend(
            acc.id.clone(),
            "asset-aapl".to_string(),
            "2024-06-15".to_string(),
            micro(200),
            1_000_000,
            None,
        )
        .unwrap();
        let tx_id = tx.id.clone();
        acc.apply_dividend(tx).unwrap();

        assert!(
            acc.pending_changes.iter().any(|c| matches!(
                c,
                AccountChange::TransactionInserted(t) if t.id == tx_id
            )),
            "TransactionInserted must be queued for the dividend"
        );
        assert!(
            acc.pending_changes.iter().any(|c| matches!(
                c,
                AccountChange::HoldingUpserted(h) if h.asset_id == acc.cash_asset_id()
            )),
            "HoldingUpserted must be queued for the cash holding"
        );
        // No HoldingUpserted for the paying asset
        assert!(
            !acc.pending_changes.iter().any(|c| matches!(
                c,
                AccountChange::HoldingUpserted(h) if h.asset_id == "asset-aapl"
            )),
            "paying asset holding must NOT be updated by a dividend"
        );
    }

    // DIV-023 — replay across mixed transactions: Deposit → Dividend → Withdrawal.
    // Cash after: deposit(500) + dividend(200) - withdrawal(300) = 400.
    #[test]
    fn div_023_replay_with_mixed_transactions_including_dividend() {
        let mut acc = base_account();
        acc.open_holding(
            "asset-aapl".to_string(),
            "2024-01-01".to_string(),
            from_surface(micro(10)),
            micro(1_000),
        )
        .unwrap();
        acc.record_deposit("2024-03-01".to_string(), micro(500), None)
            .unwrap();

        let div_tx = Transaction::new_dividend(
            acc.id.clone(),
            "asset-aapl".to_string(),
            "2024-06-01".to_string(),
            micro(200),
            1_000_000,
            None,
        )
        .unwrap();
        acc.apply_dividend(div_tx).unwrap();
        assert_eq!(
            acc.cash_holding_quantity(),
            micro(700),
            "deposit(500) + dividend(200) = 700"
        );

        acc.record_withdrawal("2024-09-01".to_string(), micro(300), None)
            .unwrap();
        assert_eq!(
            acc.cash_holding_quantity(),
            micro(400),
            "deposit(500) + dividend(200) - withdrawal(300) = 400"
        );
    }

    // DIV-041 — deleting a dividend removes its cash credit; if the running
    // balance would go strictly negative for a later debit, InsufficientCash
    // is returned. (cancel_transaction must handle Dividend type in replay.)
    #[test]
    fn div_041_cancel_dividend_rejects_when_replay_would_overdraw() {
        let mut acc = base_account();
        acc.open_holding(
            "asset-aapl".to_string(),
            "2024-01-01".to_string(),
            from_surface(micro(10)),
            micro(1_000),
        )
        .unwrap();
        // Deposit 100, dividend 50 → cash = 150; then withdraw 120.
        acc.record_deposit("2024-03-01".to_string(), micro(100), None)
            .unwrap();
        let div_tx = Transaction::new_dividend(
            acc.id.clone(),
            "asset-aapl".to_string(),
            "2024-04-01".to_string(),
            micro(50),
            1_000_000,
            None,
        )
        .unwrap();
        let div_id = div_tx.id.clone();
        acc.apply_dividend(div_tx).unwrap();
        acc.record_withdrawal("2024-06-01".to_string(), micro(120), None)
            .unwrap();
        // Cash = 100 + 50 - 120 = 30. Cancelling the dividend would replay as
        // 100 - 120 = -20 → InsufficientCash.
        let err = acc.cancel_transaction(&div_id).unwrap_err();
        assert!(
            matches!(
                err.downcast_ref::<AccountError>(),
                Some(AccountError::InsufficientCash { .. })
            ),
            "expected InsufficientCash when cancelling dividend would overdraw, got: {err}"
        );
    }

    // DIV-040 / DIV-045B (#774) — a dividend already dated before its asset was first held
    // (a change from another computer) is judged on its new date when it is corrected;
    // another one left so does not refuse a change to another transaction.
    #[test]
    fn div_040_a_dividend_already_before_any_holding_is_judged_on_its_new_date() {
        let mut acc = base_account();
        let opening = acc
            .open_holding(
                "asset-aapl".to_string(),
                "2024-03-01".to_string(),
                from_surface(micro(10)),
                micro(1_000),
            )
            .unwrap()
            .id
            .clone();
        let mut early = Vec::new();
        for date in ["2024-01-10", "2024-01-20"] {
            let dividend = Transaction::new_dividend(
                acc.id.clone(),
                "asset-aapl".to_string(),
                date.to_string(),
                micro(5),
                1_000_000,
                None,
            )
            .unwrap();
            early.push(dividend.id.clone());
            acc.apply_dividend(dividend).unwrap();
        }
        let move_to = |acc: &mut Account, id: &str, date: &str, quantity: i64, price: i64| {
            acc.correct_transaction(
                id,
                date.to_string(),
                quantity,
                price,
                1_000_000,
                0,
                None,
                None,
            )
            .map(|_| ())
        };

        let refused = move_to(&mut acc, &early[0], "2024-02-01", micro(5), 0).unwrap_err();
        assert!(
            matches!(
                refused.downcast_ref::<AccountError>(),
                Some(AccountError::DividendBeforeHolding)
            ),
            "{refused}"
        );
        move_to(&mut acc, &early[0], "2024-04-01", micro(5), 0).expect("after the first holding");
        // DIV-045B — the second dividend, still before any holding, refuses nothing.
        move_to(
            &mut acc,
            &opening,
            "2024-03-15",
            from_surface(micro(10)),
            micro(100),
        )
        .expect("another transaction's change");
    }

    // DIV-040 — correcting a dividend recomputes total_amount from the new
    // amount (held in `dividend_amount`) and exchange_rate; the cash holding then
    // reflects the corrected account-currency credit on replay.
    #[test]
    fn div_040_correct_dividend_recomputes_total_and_cash() {
        let mut acc = base_account();
        acc.open_holding(
            "asset-aapl".to_string(),
            "2024-01-01".to_string(),
            from_surface(micro(10)),
            micro(1_000),
        )
        .unwrap();
        let div_tx = Transaction::new_dividend(
            acc.id.clone(),
            "asset-aapl".to_string(),
            "2024-06-15".to_string(),
            micro(200), // 200 asset ccy at rate 1 → 200 account ccy
            1_000_000,
            None,
        )
        .unwrap();
        let div_id = div_tx.id.clone();
        acc.apply_dividend(div_tx).unwrap();
        assert_eq!(
            acc.cash_holding_quantity(),
            micro(200),
            "cash credited 200 before correction"
        );

        // Correct to 300 in asset ccy at rate 2 → 600 account ccy.
        acc.correct_transaction(
            &div_id,
            "2024-06-15".to_string(),
            micro(300),
            0,
            2_000_000,
            0,
            None, // total_amount (typed-total mode unused here)
            None,
        )
        .unwrap();

        let corrected = acc.transactions.iter().find(|t| t.id == div_id).unwrap();
        assert_eq!(
            corrected.total_amount,
            micro(600),
            "DIV-040: dividend total_amount = amount(300) × rate(2)"
        );
        assert_eq!(
            acc.cash_holding_quantity(),
            micro(600),
            "cash holding reflects the corrected dividend credit on replay"
        );
    }

    // DIV-022 (#465) — a correction to an amount that, converted, floors to nothing is
    // refused, and the dividend stays as it was.
    #[test]
    fn div_022_a_correction_to_an_amount_that_converts_to_nothing_is_refused() {
        let mut acc = base_account();
        acc.open_holding(
            "asset-aapl".to_string(),
            "2024-01-01".to_string(),
            from_surface(micro(10)),
            micro(1_000),
        )
        .unwrap();
        let div_tx = Transaction::new_dividend(
            acc.id.clone(),
            "asset-aapl".to_string(),
            "2024-06-15".to_string(),
            micro(200),
            1_000_000,
            None,
        )
        .unwrap();
        let div_id = div_tx.id.clone();
        acc.apply_dividend(div_tx).unwrap();

        // One micro at a rate of 0.5 floors to nothing in the account's currency.
        let refused = acc.correct_transaction(
            &div_id,
            "2024-06-15".to_string(),
            1,
            0,
            500_000,
            0,
            None,
            None,
        );

        assert!(
            matches!(
                refused.map_err(|e| e.downcast::<AccountError>()),
                Err(Ok(AccountError::TotalAmountNotPositive))
            ),
            "refused as converting to nothing"
        );
        assert_eq!(acc.cash_holding_quantity(), micro(200), "nothing changed");
    }

    // -------------------------------------------------------------------------
    // FSD-022/023/024/027/028/040/041 — apply_free_shares aggregate-root method
    // -------------------------------------------------------------------------

    // FSD-022a/023 — apply_free_shares increases holding quantity by distributed
    // amount; cost basis is unchanged so the average price (VWAP) dilutes.
    // Setup: buy 10 units at 100 each → cost_basis = 1000, VWAP = 100.
    // Record 5 free shares → quantity = 15, cost_basis still = 1000, VWAP = 1000/15 ≈ 66.67.
    #[test]
    fn fsd_022_apply_free_shares_increases_quantity_and_dilutes_vwap() {
        // FSD-022 — holding.quantity += distributed_quantity
        // FSD-023 — cost basis unchanged; VWAP = cost_basis / new_quantity
        let mut acc = cash_seeded_account();
        // Buy 10 units @ 100 → total = 1_000, VWAP = 100
        acc.buy_holding(
            "asset-xyz".to_string(),
            "2024-01-01".to_string(),
            from_surface(micro(10)),
            micro(100),
            micro(1),
            0,
            None,
            None,
        )
        .unwrap();
        let holding_before = acc
            .holdings
            .iter()
            .find(|h| h.asset_id == "asset-xyz")
            .unwrap()
            .clone();
        let cost_basis_before =
            holding_before.quantity as i128 * holding_before.average_price as i128 / 100_000_000;

        // Record 5 free shares at zero cost (FSD-022a, FSD-023)
        let tx = Transaction::free_shares(
            acc.id.clone(),
            "asset-xyz".to_string(),
            "2024-06-15".to_string(),
            from_surface(micro(5)),
            None,
        )
        .unwrap();
        acc.apply_free_shares(tx).unwrap();

        let holding_after = acc
            .holdings
            .iter()
            .find(|h| h.asset_id == "asset-xyz")
            .unwrap();

        // FSD-022a — quantity must increase by the distributed amount
        assert_eq!(
            holding_after.quantity,
            crate::shared::domain::quantity::from_surface(micro(15)),
            "quantity must increase from 10 to 15 after free-share distribution"
        );

        // FSD-023 — underlying cost unchanged → VWAP dilutes to the exact floored
        // value (TRX-026 floor convention; the derived display cost may round down
        // by < 1 micro-unit per share).
        let expected_diluted_vwap =
            (cost_basis_before * 100_000_000 / holding_after.quantity as i128) as i64;
        assert_eq!(
            holding_after.average_price, expected_diluted_vwap,
            "average price must equal floor(cost_basis / new_quantity) after free-share distribution"
        );
        // VWAP = cost_basis_before / new_quantity; must be strictly less than before
        assert!(
            holding_after.average_price < holding_before.average_price,
            "average price must dilute after free-share distribution"
        );
    }

    // FSD-022d — apply_free_shares does NOT touch the Cash Holding.
    #[test]
    fn fsd_022d_apply_free_shares_leaves_cash_holding_unchanged() {
        // FSD-022d — a free-share distribution has no cash leg
        let mut acc = cash_seeded_account();
        acc.buy_holding(
            "asset-xyz".to_string(),
            "2024-01-01".to_string(),
            from_surface(micro(10)),
            micro(100),
            micro(1),
            0,
            None,
            None,
        )
        .unwrap();
        let cash_before = acc.cash_holding_quantity();

        let tx = Transaction::free_shares(
            acc.id.clone(),
            "asset-xyz".to_string(),
            "2024-06-15".to_string(),
            from_surface(micro(5)),
            None,
        )
        .unwrap();
        acc.apply_free_shares(tx).unwrap();

        assert_eq!(
            acc.cash_holding_quantity(),
            cash_before,
            "cash holding must be unchanged after free-share distribution (FSD-022d)"
        );
    }

    // FSD-022 — apply_free_shares queues TransactionInserted and HoldingUpserted
    // for the distributing asset; no HoldingUpserted for the cash asset.
    #[test]
    fn fsd_022_apply_free_shares_queues_correct_pending_changes() {
        // FSD-022c — TransactionInserted must be queued for the distributing asset
        // FSD-022d — no cash change emitted
        let mut acc = cash_seeded_account();
        acc.buy_holding(
            "asset-xyz".to_string(),
            "2024-01-01".to_string(),
            from_surface(micro(10)),
            micro(100),
            micro(1),
            0,
            None,
            None,
        )
        .unwrap();
        acc.pending_changes.clear(); // isolate from buy changes

        let tx = Transaction::free_shares(
            acc.id.clone(),
            "asset-xyz".to_string(),
            "2024-06-15".to_string(),
            from_surface(micro(5)),
            None,
        )
        .unwrap();
        let tx_id = tx.id.clone();
        acc.apply_free_shares(tx).unwrap();

        assert!(
            acc.pending_changes.iter().any(|c| matches!(
                c,
                AccountChange::TransactionInserted(t) if t.id == tx_id
            )),
            "TransactionInserted must be queued for the free-shares transaction"
        );
        assert!(
            acc.pending_changes.iter().any(|c| matches!(
                c,
                AccountChange::HoldingUpserted(h) if h.asset_id == "asset-xyz"
            )),
            "HoldingUpserted must be queued for the distributing asset"
        );
        // FSD-022d — no holding change for the Cash Asset
        assert!(
            !acc.pending_changes.iter().any(|c| matches!(
                c,
                AccountChange::HoldingUpserted(h) if h.asset_id == acc.cash_asset_id()
            )),
            "cash holding must NOT be updated by a free-share distribution (FSD-022d)"
        );
    }

    // SPL-020 — apply_split rescales quantity by the factor and preserves the
    // cost basis: the VWAP numerator is untouched, so the average rescales.
    #[test]
    fn spl_020_split_rescales_quantity_and_preserves_cost_basis() {
        let mut acc = cash_seeded_account();
        acc.buy_holding(
            "asset-xyz".to_string(),
            "2024-01-01".to_string(),
            from_surface(micro(10)),
            micro(100),
            micro(1),
            0,
            None,
            None,
        )
        .unwrap();

        // 20-for-1 split: 10 units @ 100 → 200 units @ 5, basis 1 000 unchanged.
        let tx = Transaction::split(
            acc.id.clone(),
            "asset-xyz".to_string(),
            "2024-06-15".to_string(),
            micro(20),
            None,
        )
        .unwrap();
        acc.apply_split(tx).unwrap();

        let h = acc
            .holdings
            .iter()
            .find(|h| h.asset_id == "asset-xyz")
            .unwrap();
        assert_eq!(
            h.quantity,
            crate::shared::domain::quantity::from_surface(micro(200))
        );
        assert_eq!(h.average_price, micro(5));
        assert_eq!(
            h.quantity as i128 * h.average_price as i128 / 100_000_000,
            1_000_000_000
        );
    }

    // SPL-020 — a reverse split concentrates the average by the same mechanics.
    #[test]
    fn spl_020_reverse_split_concentrates_average() {
        let mut acc = cash_seeded_account();
        acc.buy_holding(
            "asset-xyz".to_string(),
            "2024-01-01".to_string(),
            from_surface(micro(10)),
            micro(100),
            micro(1),
            0,
            None,
            None,
        )
        .unwrap();

        // 1-for-10 reverse split (factor ×0.1): 10 units @ 100 → 1 unit @ 1 000.
        let tx = Transaction::split(
            acc.id.clone(),
            "asset-xyz".to_string(),
            "2024-06-15".to_string(),
            100_000,
            None,
        )
        .unwrap();
        acc.apply_split(tx).unwrap();

        let h = acc
            .holdings
            .iter()
            .find(|h| h.asset_id == "asset-xyz")
            .unwrap();
        assert_eq!(
            h.quantity,
            crate::shared::domain::quantity::from_surface(micro(1))
        );
        assert_eq!(h.average_price, micro(1000));
    }

    // SPL-020 — a sell after the split consumes the rescaled average price.
    #[test]
    fn spl_020_sell_after_split_realizes_pnl_on_rescaled_average() {
        let mut acc = cash_seeded_account();
        acc.buy_holding(
            "asset-xyz".to_string(),
            "2024-01-01".to_string(),
            from_surface(micro(10)),
            micro(100),
            micro(1),
            0,
            None,
            None,
        )
        .unwrap();
        let tx = Transaction::split(
            acc.id.clone(),
            "asset-xyz".to_string(),
            "2024-02-01".to_string(),
            micro(2),
            None,
        )
        .unwrap();
        acc.apply_split(tx).unwrap();

        // 20 units @ avg 50; sell 10 @ 60 → pnl = 600 − 500 = 100.
        let sell = acc
            .sell_holding(
                "asset-xyz".to_string(),
                "2024-03-01".to_string(),
                from_surface(micro(10)),
                micro(60),
                micro(1),
                0,
                None,
                None,
            )
            .unwrap()
            .clone();
        assert_eq!(sell.realized_pnl, Some(micro(100)));
    }

    // SPL-012 — a split on a fully sold (closed) position is rejected.
    #[test]
    fn spl_012_split_on_closed_position_is_rejected() {
        let mut acc = cash_seeded_account();
        acc.buy_holding(
            "asset-xyz".to_string(),
            "2024-01-01".to_string(),
            from_surface(micro(5)),
            micro(100),
            micro(1),
            0,
            None,
            None,
        )
        .unwrap();
        acc.sell_holding(
            "asset-xyz".to_string(),
            "2024-02-01".to_string(),
            from_surface(micro(5)),
            micro(110),
            micro(1),
            0,
            None,
            None,
        )
        .unwrap();

        let tx = Transaction::split(
            acc.id.clone(),
            "asset-xyz".to_string(),
            "2024-03-01".to_string(),
            micro(2),
            None,
        )
        .unwrap();
        let err = acc.apply_split(tx).unwrap_err();
        assert!(
            err.downcast_ref::<AccountError>()
                .map(|e| matches!(e, AccountError::ClosedPosition))
                .unwrap_or(false),
            "expected ClosedPosition, got: {err}"
        );
    }

    // SPL-012 — the cash line cannot be split.
    #[test]
    fn spl_012_split_on_cash_line_is_rejected() {
        let mut acc = cash_seeded_account();
        let tx = Transaction::split(
            acc.id.clone(),
            acc.cash_asset_id(),
            "2024-03-01".to_string(),
            micro(2),
            None,
        )
        .unwrap();
        let err = acc.apply_split(tx).unwrap_err();
        assert!(
            err.downcast_ref::<AccountError>()
                .map(|e| matches!(e, AccountError::SplitOnCashAsset))
                .unwrap_or(false),
            "expected SplitOnCashAsset, got: {err}"
        );
    }

    // SPL-021 — a reverse split that floors an open position to zero is rejected.
    #[test]
    fn spl_021_collapsing_reverse_split_is_rejected() {
        let mut acc = cash_seeded_account();
        // Hold 0.005 units; a ×0.000001 reverse split would floor to 0.
        acc.buy_holding(
            "asset-xyz".to_string(),
            "2024-01-01".to_string(),
            500_000,
            micro(100),
            micro(1),
            0,
            None,
            None,
        )
        .unwrap();
        let tx = Transaction::split(
            acc.id.clone(),
            "asset-xyz".to_string(),
            "2024-02-01".to_string(),
            1,
            None,
        )
        .unwrap();
        let err = acc.apply_split(tx).unwrap_err();
        assert!(
            err.downcast_ref::<AccountError>()
                .map(|e| matches!(e, AccountError::SplitCollapsesPosition))
                .unwrap_or(false),
            "expected SplitCollapsesPosition, got: {err}"
        );
    }

    // SPL-062 — the preview of a split is what recording it leaves: same quantity, same
    // average price, on figures that do not divide evenly.
    #[test]
    fn spl_062_a_split_preview_equals_the_position_recording_leaves() {
        let mut acc = cash_seeded_account();
        acc.buy_holding(
            "asset-xyz".to_string(),
            "2024-01-01".to_string(),
            from_surface(micro(7)),
            33_333_333,
            micro(1),
            micro(1),
            None,
            None,
        )
        .unwrap();
        let before = acc
            .holdings
            .iter()
            .find(|h| h.asset_id == "asset-xyz")
            .map(|h| (h.quantity, h.average_price))
            .unwrap();

        let pending_before = (acc.pending_changes.len(), acc.transactions.len());

        // 3 for 2.
        let preview = acc
            .preview_split("asset-xyz", "2024-06-15", 1_500_000)
            .expect("a held position can be split");
        assert_eq!(
            (acc.pending_changes.len(), acc.transactions.len()),
            pending_before,
            "a preview changes nothing"
        );
        assert_eq!((preview.old_quantity, preview.old_average_price), before);

        let tx = Transaction::split(
            acc.id.clone(),
            "asset-xyz".to_string(),
            "2024-06-15".to_string(),
            1_500_000,
            None,
        )
        .unwrap();
        acc.apply_split(tx).unwrap();
        let after = acc
            .holdings
            .iter()
            .find(|h| h.asset_id == "asset-xyz")
            .map(|h| (h.quantity, h.average_price))
            .unwrap();
        assert_eq!((preview.new_quantity, preview.new_average_price), after);
        assert_eq!(
            preview.new_quantity,
            crate::shared::domain::quantity::from_surface(10_500_000)
        );
    }

    // SPL-062 — a split is previewed on the position of its date: one dated before a later
    // purchase rescales what was held then.
    #[test]
    fn spl_062_a_back_dated_split_preview_uses_the_position_of_its_date() {
        let mut acc = cash_seeded_account();
        for (date, quantity) in [("2024-01-01", 4), ("2024-09-01", 6)] {
            acc.buy_holding(
                "asset-xyz".to_string(),
                date.to_string(),
                from_surface(micro(quantity)),
                micro(10),
                micro(1),
                0,
                None,
                None,
            )
            .unwrap();
        }
        let preview = acc
            .preview_split("asset-xyz", "2024-06-15", micro(2))
            .unwrap();
        assert_eq!(
            (preview.old_quantity, preview.new_quantity),
            (from_surface(micro(4)), from_surface(micro(8)))
        );
        assert_eq!(
            (preview.old_average_price, preview.new_average_price),
            (micro(10), micro(5))
        );
    }

    // SPL-062 — the preview refuses what recording refuses: nothing held on that date
    // or a cash line (SPL-012), a rescale that leaves nothing (SPL-021), a factor of 1 or
    // none (SPL-011), a date that cannot be one.
    #[test]
    fn spl_062_a_split_preview_refuses_what_recording_refuses() {
        let mut acc = cash_seeded_account();
        acc.buy_holding(
            "asset-xyz".to_string(),
            "2024-03-01".to_string(),
            500_000,
            micro(100),
            micro(1),
            0,
            None,
            None,
        )
        .unwrap();
        let refusal = |asset_id: &str, date: &str, factor: i64| {
            acc.preview_split(asset_id, date, factor)
                .err()
                .and_then(|error| error.downcast::<AccountError>().ok())
        };
        assert!(matches!(
            refusal("asset-xyz", "2024-01-15", micro(2)),
            Some(AccountError::ClosedPosition)
        ));
        assert!(matches!(
            refusal("asset-xyz", "2024-06-15", 1),
            Some(AccountError::SplitCollapsesPosition)
        ));
        assert!(matches!(
            refusal("asset-xyz", "2024-06-15", micro(1)),
            Some(AccountError::SplitFactorIsOne)
        ));
        assert!(matches!(
            refusal("asset-xyz", "2024-06-15", 0),
            Some(AccountError::SplitFactorNotPositive)
        ));
        assert!(matches!(
            refusal("asset-xyz", "not-a-date", micro(2)),
            Some(AccountError::InvalidDate)
        ));
        assert!(matches!(
            refusal("system-cash-eur", "2024-06-15", micro(2)),
            Some(AccountError::SplitOnCashAsset)
        ));
        assert!(acc
            .preview_split("asset-xyz", "2024-06-15", micro(2))
            .is_ok());
    }

    // SPL-062 — a split dated before a later sale is replayed with it, as recording does:
    // a reverse split that leaves less than was sold afterwards is refused.
    #[test]
    fn spl_062_a_split_preview_replays_what_came_after_its_date() {
        let mut acc = cash_seeded_account();
        acc.buy_holding(
            "asset-xyz".to_string(),
            "2024-01-01".to_string(),
            from_surface(micro(10)),
            micro(10),
            micro(1),
            0,
            None,
            None,
        )
        .unwrap();
        acc.sell_holding(
            "asset-xyz".to_string(),
            "2024-09-01".to_string(),
            from_surface(micro(6)),
            micro(10),
            micro(1),
            0,
            None,
            None,
        )
        .unwrap();
        // 1 for 2 on a date before the sale: 5 held, 6 sold afterwards.
        let refused = acc.preview_split("asset-xyz", "2024-06-15", 500_000);
        assert!(
            refused.is_err(),
            "recording refuses it, so does the preview"
        );
        let mut recorded = acc.clone();
        let split = Transaction::split(
            acc.id.clone(),
            "asset-xyz".to_string(),
            "2024-06-15".to_string(),
            500_000,
            None,
        )
        .unwrap();
        assert_eq!(
            refused.unwrap_err().to_string(),
            recorded.apply_split(split).unwrap_err().to_string()
        );
    }

    // SPL-030 — correcting a split's factor replays the rescale.
    #[test]
    fn spl_030_correct_split_factor_replays_the_rescale() {
        let mut acc = cash_seeded_account();
        acc.buy_holding(
            "asset-xyz".to_string(),
            "2024-01-01".to_string(),
            from_surface(micro(10)),
            micro(100),
            micro(1),
            0,
            None,
            None,
        )
        .unwrap();
        let tx = Transaction::split(
            acc.id.clone(),
            "asset-xyz".to_string(),
            "2024-02-01".to_string(),
            micro(2),
            None,
        )
        .unwrap();
        let split_id = acc.apply_split(tx).unwrap().id.clone();

        acc.correct_transaction(
            &split_id,
            "2024-02-01".to_string(),
            micro(4), // new factor ×4
            0,
            micro(1),
            0,
            None, // total_amount (typed-total mode unused here)
            None,
        )
        .unwrap();

        let h = acc
            .holdings
            .iter()
            .find(|h| h.asset_id == "asset-xyz")
            .unwrap();
        assert_eq!(
            h.quantity,
            crate::shared::domain::quantity::from_surface(micro(40))
        );
        assert_eq!(h.average_price, micro(25));
    }

    // SPL-022 — moving a sell before the split re-validates against the
    // pre-split quantity and cascades an oversell.
    #[test]
    fn spl_022_moving_sell_before_split_is_above_what_was_held() {
        let mut acc = cash_seeded_account();
        acc.buy_holding(
            "asset-xyz".to_string(),
            "2024-01-01".to_string(),
            from_surface(micro(10)),
            micro(100),
            micro(1),
            0,
            None,
            None,
        )
        .unwrap();
        let tx = Transaction::split(
            acc.id.clone(),
            "asset-xyz".to_string(),
            "2024-02-01".to_string(),
            micro(2),
            None,
        )
        .unwrap();
        acc.apply_split(tx).unwrap();
        // 20 units post-split; selling 15 is fine after the split…
        let sell = acc
            .sell_holding(
                "asset-xyz".to_string(),
                "2024-03-01".to_string(),
                from_surface(micro(15)),
                micro(60),
                micro(1),
                0,
                None,
                None,
            )
            .unwrap()
            .clone();
        // …but moving that sell before the split (only 10 held) is above what was held then.
        let err = acc
            .correct_transaction(
                &sell.id,
                "2024-01-15".to_string(),
                from_surface(micro(15)),
                micro(60),
                micro(1),
                0,
                None, // total_amount (typed-total mode unused here)
                None,
            )
            .unwrap_err();
        assert!(
            err.downcast_ref::<AccountError>()
                .map(|e| matches!(
                    e,
                    AccountError::Oversell {
                        available: 1_000_000_000,
                        requested: 1_500_000_000
                    }
                ))
                .unwrap_or(false),
            "expected Oversell of the 10 held, got: {err}"
        );
    }

    // FSD-027 — chronological replay: a sell AFTER the distribution uses the
    // diluted VWAP to compute realized P&L; a sell BEFORE the distribution is unaffected.
    // Setup: buy 10 @ 100 (2024-01-01), record 5 free shares (2024-06-01),
    //        sell 5 @ 80 (2024-09-01) → realized P&L against diluted VWAP.
    #[test]
    fn fsd_027_sell_after_distribution_uses_diluted_vwap() {
        // FSD-027 — sells dated after distribution replay against diluted average price
        let mut acc = cash_seeded_account();
        // Step 1: buy 10 @ 100 → VWAP = 100, total cost = 1_000
        acc.buy_holding(
            "asset-xyz".to_string(),
            "2024-01-01".to_string(),
            from_surface(micro(10)),
            micro(100),
            micro(1),
            0,
            None,
            None,
        )
        .unwrap();

        // Step 2: record 5 free shares (date after the buy)
        let fs_tx = Transaction::free_shares(
            acc.id.clone(),
            "asset-xyz".to_string(),
            "2024-06-01".to_string(),
            from_surface(micro(5)),
            None,
        )
        .unwrap();
        acc.apply_free_shares(fs_tx).unwrap();
        // Post-distribution: quantity=15, cost_basis=1_000, VWAP=1_000/15 (micro)

        let diluted_vwap = acc
            .holdings
            .iter()
            .find(|h| h.asset_id == "asset-xyz")
            .unwrap()
            .average_price;

        // Step 3: correct_transaction is NOT used here; instead we record the
        // sell AFTER the free shares in time. Use buy/sell directly.
        // Sell 5 units after the distribution: sell proceeds = 5 × 80 = 400.
        // realized_pnl = proceeds - diluted_vwap × qty = 400 - diluted_vwap × 5
        let sell_tx = acc
            .sell_holding(
                "asset-xyz".to_string(),
                "2024-09-01".to_string(),
                from_surface(micro(5)),
                micro(80),
                micro(1),
                0,
                None,
                None,
            )
            .unwrap();

        let expected_pnl =
            micro(400) - (diluted_vwap as i128 * micro(5) as i128 / 1_000_000) as i64;
        assert_eq!(
            sell_tx.realized_pnl,
            Some(expected_pnl),
            "sell after distribution must compute P&L against diluted VWAP (FSD-027)"
        );
    }

    // FSD-027 — a sell BEFORE the free-share distribution date is unaffected
    // by the distribution when it is replayed chronologically.
    // Setup: buy 10 @ 100 (2024-01-01), sell 2 @ 120 (2024-03-01),
    //        then add 5 free shares (2024-06-01).
    // The sell's realized P&L (computed at record time) should not change.
    #[test]
    fn fsd_027_sell_before_distribution_is_unaffected() {
        // FSD-027 — sells dated before the distribution are unaffected
        let mut acc = cash_seeded_account();
        acc.buy_holding(
            "asset-xyz".to_string(),
            "2024-01-01".to_string(),
            from_surface(micro(10)),
            micro(100),
            micro(1),
            0,
            None,
            None,
        )
        .unwrap();
        // Sell 2 @ 120 before the distribution; P&L = 2 × (120 - 100) = 40
        let sell_tx = acc
            .sell_holding(
                "asset-xyz".to_string(),
                "2024-03-01".to_string(),
                from_surface(micro(2)),
                micro(120),
                micro(1),
                0,
                None,
                None,
            )
            .unwrap()
            .clone();

        let pnl_before_distribution = sell_tx.realized_pnl;

        // Record 5 free shares after the sell
        let fs_tx = Transaction::free_shares(
            acc.id.clone(),
            "asset-xyz".to_string(),
            "2024-06-01".to_string(),
            from_surface(micro(5)),
            None,
        )
        .unwrap();
        acc.apply_free_shares(fs_tx).unwrap();

        // The sell's P&L must not change (replay puts the free shares after the sell)
        let sell_after_replay = acc
            .transactions
            .iter()
            .find(|t| t.id == sell_tx.id)
            .unwrap();
        assert_eq!(
            sell_after_replay.realized_pnl, pnl_before_distribution,
            "sell before distribution must be unaffected by later free shares (FSD-027)"
        );
    }

    // FSD-028 — reversibility: record → delete → compare.
    // After cancel_transaction removes the free-shares row, the holding is
    // restored EXACTLY to its pre-distribution state (quantity, average_price,
    // cost_basis identical).
    #[test]
    fn fsd_028_cancel_free_shares_restores_holding_exactly() {
        // FSD-028 — deleting a distribution restores holding to pre-distribution state exactly
        let mut acc = cash_seeded_account();
        acc.buy_holding(
            "asset-xyz".to_string(),
            "2024-01-01".to_string(),
            from_surface(micro(10)),
            micro(100),
            micro(1),
            0,
            None,
            None,
        )
        .unwrap();

        let holding_before = acc
            .holdings
            .iter()
            .find(|h| h.asset_id == "asset-xyz")
            .unwrap()
            .clone();

        // Record free shares
        let fs_tx = Transaction::free_shares(
            acc.id.clone(),
            "asset-xyz".to_string(),
            "2024-06-15".to_string(),
            from_surface(micro(5)),
            None,
        )
        .unwrap();
        let fs_id = fs_tx.id.clone();
        acc.apply_free_shares(fs_tx).unwrap();

        // Verify distribution was applied
        let holding_mid = acc
            .holdings
            .iter()
            .find(|h| h.asset_id == "asset-xyz")
            .unwrap();
        assert_eq!(
            holding_mid.quantity,
            crate::shared::domain::quantity::from_surface(micro(15)),
            "sanity: distribution applied"
        );

        // Cancel the distribution
        acc.cancel_transaction(&fs_id).unwrap();

        let holding_after = acc
            .holdings
            .iter()
            .find(|h| h.asset_id == "asset-xyz")
            .unwrap();

        // FSD-028 — exact restoration
        assert_eq!(
            holding_after.quantity, holding_before.quantity,
            "quantity must be restored to pre-distribution value (FSD-028)"
        );
        assert_eq!(
            holding_after.average_price, holding_before.average_price,
            "average_price must be restored to pre-distribution value (FSD-028)"
        );
        // cost_basis = quantity × average_price / QUANTITY_UNIT
        let cost_after =
            holding_after.quantity as i128 * holding_after.average_price as i128 / 100_000_000;
        let cost_before =
            holding_before.quantity as i128 * holding_before.average_price as i128 / 100_000_000;
        assert_eq!(
            cost_after, cost_before,
            "cost basis must be restored exactly (FSD-028)"
        );
    }

    // FSD-041 — cancel_transaction on a free-share distribution is rejected with
    // CascadingOversell when a later sell would be left oversold without the free shares.
    // Setup: buy 5 (2024-01-01), record 5 free shares (2024-06-01), sell 8 (2024-09-01).
    // After the distribution there are 10 units; the sell of 8 is valid.
    // Cancelling the distribution would replay with 5 units → sell of 8 oversells → rejected.
    #[test]
    fn fsd_041_cancel_free_shares_rejected_when_later_sell_would_oversell() {
        // FSD-041 — removing free shares that a later sell depends on raises CascadingOversell
        let mut acc = cash_seeded_account();
        acc.buy_holding(
            "asset-xyz".to_string(),
            "2024-01-01".to_string(),
            from_surface(micro(5)),
            micro(100),
            micro(1),
            0,
            None,
            None,
        )
        .unwrap();

        let fs_tx = Transaction::free_shares(
            acc.id.clone(),
            "asset-xyz".to_string(),
            "2024-06-01".to_string(),
            from_surface(micro(5)),
            None,
        )
        .unwrap();
        let fs_id = fs_tx.id.clone();
        acc.apply_free_shares(fs_tx).unwrap();

        // Sell 8 (valid because 5 bought + 5 free = 10 available)
        acc.sell_holding(
            "asset-xyz".to_string(),
            "2024-09-01".to_string(),
            from_surface(micro(8)),
            micro(80),
            micro(1),
            0,
            None,
            None,
        )
        .unwrap();

        // Cancelling the free shares would leave only 5 - 8 = -3 → oversell
        let err = acc.cancel_transaction(&fs_id).unwrap_err();
        assert!(
            matches!(
                err.downcast_ref::<AccountError>(),
                Some(AccountError::CascadingOversell)
            ),
            "expected CascadingOversell when cancelling free shares that a later sell requires, got: {err}"
        );
    }

    // FEE-027 — a replay that reaches a management fee with fewer shares than it removes is
    // refused as a downstream oversell, whatever was changed before it: buy 100, a fee
    // removes 10, cancelling the purchase leaves the fee nothing to remove.
    #[test]
    fn fee_027_a_fee_left_without_its_shares_is_a_cascading_oversell() {
        let mut acc = cash_seeded_account();
        let purchase_id = acc
            .buy_holding(
                "asset-xyz".to_string(),
                "2024-01-01".to_string(),
                from_surface(micro(100)),
                micro(1),
                micro(1),
                0,
                None,
                None,
            )
            .unwrap()
            .id
            .clone();
        let fee = Transaction::management_fee(
            acc.id.clone(),
            "asset-xyz".to_string(),
            "2024-06-01".to_string(),
            from_surface(micro(10)),
            None,
        )
        .unwrap();
        acc.apply_management_fee(fee).unwrap();

        let err = acc.cancel_transaction(&purchase_id).unwrap_err();

        assert!(
            matches!(
                err.downcast_ref::<AccountError>(),
                Some(AccountError::CascadingOversell)
            ),
            "expected CascadingOversell, got: {err}"
        );
    }

    // FSD-040 — correct_transaction handles FreeShares type:
    // total_amount must remain 0 (no money moves) and the corrected quantity
    // must update the holding accordingly on replay.
    #[test]
    fn fsd_040_correct_free_shares_transaction_updates_holding() {
        // FSD-040 — editable fields: date, quantity, note; total_amount stays 0
        let mut acc = cash_seeded_account();
        acc.buy_holding(
            "asset-xyz".to_string(),
            "2024-01-01".to_string(),
            from_surface(micro(10)),
            micro(100),
            micro(1),
            0,
            None,
            None,
        )
        .unwrap();

        let fs_tx = Transaction::free_shares(
            acc.id.clone(),
            "asset-xyz".to_string(),
            "2024-06-01".to_string(),
            from_surface(micro(5)),
            None,
        )
        .unwrap();
        let fs_id = fs_tx.id.clone();
        acc.apply_free_shares(fs_tx).unwrap();
        // Post: quantity = 15

        // Correct the distribution: change quantity from 5 to 3
        let corrected = acc
            .correct_transaction(
                &fs_id,
                "2024-06-01".to_string(),
                from_surface(micro(3)), // new quantity
                0,                      // unit_price = 0 (free shares, no acquisition cost)
                1_000_000,              // exchange_rate = 1.0 (no FX leg)
                0,                      // fees = 0
                None,                   // total_amount (typed-total mode unused here)
                Some("Corrected note".to_string()),
            )
            .unwrap();

        // FSD-040 — total_amount must stay 0 (no money moved)
        assert_eq!(
            corrected.total_amount, 0,
            "corrected FreeShares total_amount must remain 0"
        );
        // Holding must now reflect 10 (buy) + 3 (corrected free) = 13
        let holding = acc
            .holdings
            .iter()
            .find(|h| h.asset_id == "asset-xyz")
            .unwrap();
        assert_eq!(
            holding.quantity,
            crate::shared::domain::quantity::from_surface(micro(13)),
            "holding quantity must reflect corrected free-shares count (FSD-040)"
        );
    }

    #[test]
    fn fee_023_correct_management_fee_transaction_updates_holding() {
        // FEE-023 — like FreeShares, a ManagementFee correction keeps total_amount = 0
        // by routing through the dedicated management_fee_with_id branch (not the
        // generic validator, which rejects total_amount = 0).
        let mut acc = cash_seeded_account();
        acc.buy_holding(
            "asset-xyz".to_string(),
            "2024-01-01".to_string(),
            from_surface(micro(10)),
            micro(100),
            micro(1),
            0,
            None,
            None,
        )
        .unwrap();

        let fee_tx = Transaction::management_fee(
            acc.id.clone(),
            "asset-xyz".to_string(),
            "2024-06-01".to_string(),
            from_surface(micro(2)),
            None,
        )
        .unwrap();
        let fee_id = fee_tx.id.clone();
        acc.apply_management_fee(fee_tx).unwrap();
        // Post: quantity = 8

        // Correct the deduction: change the removed quantity from 2 to 3.
        let corrected = acc
            .correct_transaction(
                &fee_id,
                "2024-06-01".to_string(),
                from_surface(micro(3)), // new removed quantity
                0,                      // unit_price = 0 (no acquisition cost)
                1_000_000,              // exchange_rate = 1.0 (no FX leg)
                0,                      // fees = 0
                None,                   // total_amount (typed-total mode unused here)
                Some("Corrected fee".to_string()),
            )
            .unwrap();

        assert_eq!(
            corrected.total_amount, 0,
            "corrected ManagementFee total_amount must remain 0"
        );
        let holding = acc
            .holdings
            .iter()
            .find(|h| h.asset_id == "asset-xyz")
            .expect("asset-xyz holding must exist after fee correction");
        assert_eq!(
            holding.quantity,
            crate::shared::domain::quantity::from_surface(micro(7)),
            "holding quantity must reflect the corrected fee deduction (FEE-023)"
        );
    }

    // -------------------------------------------------------------------------
    // INT-023/024/040 — apply_interest aggregate-root method
    // -------------------------------------------------------------------------

    // INT-024 — apply_interest on a non-cash asset increases holding quantity by
    // the credited amount; cost basis is unchanged so the average price dilutes
    // (the FSD-023 mechanics).
    #[test]
    fn int_024_apply_interest_increases_quantity_and_dilutes_vwap() {
        let mut acc = cash_seeded_account();
        // Buy 10 units @ 100 → total = 1_000, VWAP = 100
        acc.buy_holding(
            "asset-xyz".to_string(),
            "2024-01-01".to_string(),
            from_surface(micro(10)),
            micro(100),
            micro(1),
            0,
            None,
            None,
        )
        .unwrap();
        let holding_before = acc
            .holdings
            .iter()
            .find(|h| h.asset_id == "asset-xyz")
            .unwrap()
            .clone();
        let cost_basis_before =
            holding_before.quantity as i128 * holding_before.average_price as i128 / 100_000_000;

        let tx = Transaction::interest(
            acc.id.clone(),
            "asset-xyz".to_string(),
            "2024-06-15".to_string(),
            from_surface(micro(5)),
            None,
        )
        .unwrap();
        acc.apply_interest(tx).unwrap();

        let holding_after = acc
            .holdings
            .iter()
            .find(|h| h.asset_id == "asset-xyz")
            .unwrap();
        assert_eq!(
            holding_after.quantity,
            crate::shared::domain::quantity::from_surface(micro(15)),
            "quantity must increase from 10 to 15 after the interest credit"
        );
        let expected_diluted_vwap =
            (cost_basis_before * 100_000_000 / holding_after.quantity as i128) as i64;
        assert_eq!(
            holding_after.average_price, expected_diluted_vwap,
            "average price must equal floor(cost_basis / new_quantity) after the interest credit"
        );
    }

    // INT-023 — apply_interest on the account's Cash Asset credits the cash
    // balance by `quantity` on replay: deposit 1000, interest 50 dated later
    // → cash balance = 1050.
    #[test]
    fn int_023_apply_interest_on_cash_line_credits_balance() {
        let mut acc = base_account();
        acc.record_deposit("2024-01-01".to_string(), micro(1_000), None)
            .unwrap();

        let tx = Transaction::interest(
            acc.id.clone(),
            acc.cash_asset_id(),
            "2024-06-15".to_string(),
            micro(50),
            None,
        )
        .unwrap();
        let tx_id = tx.id.clone();
        acc.apply_interest(tx).unwrap();

        assert_eq!(
            acc.cash_holding_quantity(),
            micro(1_050),
            "cash replay must credit the interest quantity (INT-023)"
        );
        assert!(
            acc.pending_changes.iter().any(|c| matches!(
                c,
                AccountChange::TransactionInserted(t) if t.id == tx_id
            )),
            "TransactionInserted must be queued for the cash-line interest"
        );
    }

    // INT-040 — correct_transaction on an Interest row rebuilds through the
    // identity-preserving interest factory: total_amount stays 0 and the
    // corrected quantity drives the holding on replay.
    #[test]
    fn int_040_correct_interest_transaction_updates_holding() {
        let mut acc = cash_seeded_account();
        acc.buy_holding(
            "asset-xyz".to_string(),
            "2024-01-01".to_string(),
            from_surface(micro(10)),
            micro(100),
            micro(1),
            0,
            None,
            None,
        )
        .unwrap();

        let int_tx = Transaction::interest(
            acc.id.clone(),
            "asset-xyz".to_string(),
            "2024-06-01".to_string(),
            from_surface(micro(5)),
            None,
        )
        .unwrap();
        let int_id = int_tx.id.clone();
        acc.apply_interest(int_tx).unwrap();
        // Post: quantity = 15

        // Correct the credit: change quantity from 5 to 3.
        let corrected = acc
            .correct_transaction(
                &int_id,
                "2024-06-01".to_string(),
                from_surface(micro(3)), // new credited quantity
                0,                      // unit_price = 0 (no acquisition cost)
                1_000_000,              // exchange_rate = 1.0 (no FX leg)
                0,                      // fees = 0
                None,                   // total_amount (typed-total mode unused here)
                Some("Corrected interest".to_string()),
            )
            .unwrap();

        assert_eq!(
            corrected.total_amount, 0,
            "corrected Interest total_amount must remain 0"
        );
        let holding = acc
            .holdings
            .iter()
            .find(|h| h.asset_id == "asset-xyz")
            .unwrap();
        assert_eq!(
            holding.quantity,
            crate::shared::domain::quantity::from_surface(micro(13)),
            "holding quantity must reflect the corrected interest credit (INT-040)"
        );
    }

    // CSH-080 — apply_withdrawal rolls back the pushed tx + pending_change when
    // the chronological replay catches an interim shortfall the eager guard
    // cannot see (back-dated withdrawal between two deposits: current balance
    // covers it but the interim running balance at the back-dated date does not).
    #[test]
    fn apply_withdrawal_rolls_back_when_replay_overdraws_backdated() {
        let mut acc = base_account();
        acc.record_deposit("2026-01-01".to_string(), micro(100), None)
            .unwrap();
        acc.record_deposit("2026-03-01".to_string(), micro(200), None)
            .unwrap();
        // Current balance is 300 (>= 150) so the eager guard inside
        // apply_withdrawal passes; replay catches the back-dated shortfall
        // (100 < 150 at 2026-02-01, between the two deposits).
        let txs_before = acc.transactions.len();
        let changes_before = acc.pending_changes.len();
        let tx = Transaction::new_withdrawal(
            acc.id.clone(),
            acc.cash_asset_id(),
            "2026-02-01".to_string(),
            micro(150),
            None,
        )
        .unwrap();

        let err = acc.apply_withdrawal(tx).unwrap_err();

        assert!(
            matches!(
                err,
                AccountError::InsufficientCash {
                    current_balance_micros: 100_000_000,
                    ..
                }
            ),
            "expected InsufficientCash{{100_000_000,…}}, got: {err:?}"
        );
        assert_eq!(
            acc.transactions.len(),
            txs_before,
            "rejected tx must not be kept in self.transactions"
        );
        assert_eq!(
            acc.pending_changes.len(),
            changes_before,
            "rolled-back pending_change must not be kept"
        );
    }
}

/// An account holding two assets, a synced ledger, and the day an as-of read stops on:
/// what the tests of one asset in one account do not see.
#[cfg(test)]
mod two_asset_and_synced_ledger_tests {
    use super::*;
    use crate::shared::domain::quantity::from_surface;

    const A: &str = "asset-a";
    const B: &str = "asset-b";

    fn micro(v: i64) -> i64 {
        v * 1_000_000
    }

    fn account() -> Account {
        Account::restore_with_positions(
            "acc-1".to_string(),
            "Test".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
            vec![],
            vec![],
        )
    }

    // SYN-034 — a figure a write would store past what every device reads — a realized P&L,
    // a cost moved, a unit cost, a holding's average or realized total — is refused before
    // it is written; at the limit it stands.
    #[test]
    fn written_figures_within_limit_refuses_a_figure_past_the_limit() {
        use crate::shared::domain::amount::LARGEST_AMOUNT;
        let mut acc = account();
        acc.record_deposit("2020-01-01".to_string(), micro(10), None)
            .unwrap();
        let written = acc.transactions.first().cloned().expect("the deposit");
        let held = acc.holdings.first().cloned().expect("the cash");
        let refused = |change: AccountChange| {
            let mut acc = account();
            acc.pending_changes.push(change);
            acc.written_figures_within_limit()
                .err()
                .map(|refusal| format!("{refusal:?}"))
        };
        let past = LARGEST_AMOUNT + 1;
        let with = |edit: &dyn Fn(&mut Transaction)| {
            let mut tx = written.clone();
            edit(&mut tx);
            AccountChange::TransactionUpdated(tx)
        };
        assert_eq!(
            refused(with(&|tx| tx.realized_pnl = Some(-past))),
            Some("AmountOutOfRange".to_string())
        );
        assert_eq!(
            refused(with(&|tx| tx.total_amount = past)),
            Some("AmountOutOfRange".to_string())
        );
        assert_eq!(
            refused(with(&|tx| tx.unit_price = past)),
            Some("UnitPriceOutOfRange".to_string())
        );
        let mut dear = held.clone();
        dear.average_price = past;
        assert_eq!(
            refused(AccountChange::HoldingUpserted(dear)),
            Some("UnitPriceOutOfRange".to_string())
        );
        let mut rich = held;
        rich.total_realized_pnl = past;
        assert_eq!(
            refused(AccountChange::HoldingUpserted(rich)),
            Some("AmountOutOfRange".to_string())
        );
        assert_eq!(
            refused(with(&|tx| {
                tx.realized_pnl = Some(-LARGEST_AMOUNT);
                tx.total_amount = LARGEST_AMOUNT;
                tx.unit_price = LARGEST_AMOUNT;
            })),
            None
        );
    }

    // SYN-034 / SPL-062 — a reverse split that would push the average past what every device
    // reads is refused by the draft check as recording refuses it.
    #[test]
    fn a_split_draft_pushing_the_average_past_the_limit_is_refused() {
        let mut acc = account();
        acc.record_deposit("2020-01-01".to_string(), micro(100_000_000_000), None)
            .unwrap();
        buy(&mut acc, A, "2020-02-01", 1, 100_000_000_000);
        // 1 : 1,000,000 — the factor at its smallest micro.
        let err = acc.preview_split(A, "2020-03-01", 1).unwrap_err();
        assert!(
            matches!(
                err.downcast_ref::<AccountError>(),
                Some(AccountError::UnitPriceOutOfRange)
            ),
            "{err:?}"
        );
        assert!(acc.preview_split(A, "2020-03-01", 2_000_000).is_ok());
    }

    fn funded_account() -> Account {
        let mut acc = account();
        acc.record_deposit("2020-01-01".to_string(), micro(1_000_000), None)
            .unwrap();
        acc
    }

    fn buy(acc: &mut Account, asset: &str, date: &str, quantity: i64, price: i64) -> String {
        acc.buy_holding(
            asset.to_string(),
            date.to_string(),
            from_surface(micro(quantity)),
            micro(price),
            micro(1),
            0,
            None,
            None,
        )
        .unwrap()
        .id
        .clone()
    }

    fn sell(acc: &mut Account, asset: &str, date: &str, quantity: i64, price: i64) -> String {
        acc.sell_holding(
            asset.to_string(),
            date.to_string(),
            from_surface(micro(quantity)),
            micro(price),
            micro(1),
            0,
            None,
            None,
        )
        .unwrap()
        .id
        .clone()
    }

    /// A transaction as another device recorded it.
    fn synced(
        asset: &str,
        kind: TransactionType,
        date: &str,
        quantity: i64,
        price: i64,
    ) -> Transaction {
        Transaction::new(
            "acc-1".to_string(),
            asset.to_string(),
            kind,
            date.to_string(),
            from_surface(micro(quantity)),
            micro(price),
            micro(1),
            0,
            micro(quantity * price),
            None,
            None,
        )
        .unwrap()
    }

    fn holding<'a>(acc: &'a Account, asset: &str) -> Option<&'a Holding> {
        acc.holdings.iter().find(|h| h.asset_id == asset)
    }

    fn realized_pnl(acc: &Account, tx_id: &str) -> Option<i64> {
        acc.transactions
            .iter()
            .find(|t| t.id == tx_id)
            .and_then(|t| t.realized_pnl)
    }

    /// The transactions the pending changes report as updated, in order.
    fn updated(acc: &Account) -> Vec<String> {
        acc.pending_changes
            .iter()
            .filter_map(|change| match change {
                AccountChange::TransactionUpdated(tx) => Some(tx.id.clone()),
                _ => None,
            })
            .collect()
    }

    /// A: 10 bought at 100, 10 at 140, 5 sold at 150 (average 120, profit 150).
    /// B: 10 bought at 200, 5 sold at 300 (profit 500). Returns the ids
    /// (first purchase of A, second purchase of A, sale of A, sale of B).
    fn two_assets(acc: &mut Account) -> (String, String, String, String) {
        let first = buy(acc, A, "2024-01-01", 10, 100);
        let second = buy(acc, A, "2024-01-02", 10, 140);
        let sale_a = sell(acc, A, "2024-01-03", 5, 150);
        buy(acc, B, "2024-01-01", 10, 200);
        let sale_b = sell(acc, B, "2024-01-03", 5, 300);
        acc.pending_changes.clear();
        (first, second, sale_a, sale_b)
    }

    // TRX-031 / SEL-032 — correcting a purchase recalculates its own asset: its holding and
    // the profit of its sales; the other asset's holding and sales are left as they are
    #[test]
    fn correcting_a_purchase_recalculates_its_own_asset_only() {
        let mut acc = funded_account();
        let (first, _, sale_a, sale_b) = two_assets(&mut acc);

        acc.correct_transaction(
            &first,
            "2024-01-01".to_string(),
            from_surface(micro(10)),
            micro(60),
            micro(1),
            0,
            None,
            None,
        )
        .unwrap();

        let a = holding(&acc, A).unwrap();
        assert_eq!(
            (a.quantity, a.average_price),
            (from_surface(micro(15)), micro(100))
        );
        assert_eq!(realized_pnl(&acc, &sale_a), Some(micro(250)));
        let b = holding(&acc, B).unwrap();
        assert_eq!(
            (b.quantity, b.average_price),
            (from_surface(micro(5)), micro(200))
        );
        assert_eq!(realized_pnl(&acc, &sale_b), Some(micro(500)));
        assert_eq!(updated(&acc), vec![sale_a, first]);
    }

    // CSH-042 — a correction the cash cannot pay for is refused, and every transaction
    // stands as it was
    #[test]
    fn a_correction_the_cash_refuses_restores_every_transaction() {
        let mut acc = funded_account();
        let (first, ..) = two_assets(&mut acc);
        let figures = |acc: &Account| -> Vec<(String, i64, i64)> {
            acc.transactions
                .iter()
                .map(|t| (t.id.clone(), t.unit_price, t.total_amount))
                .collect()
        };
        let before = figures(&acc);

        let refused = acc
            .correct_transaction(
                &first,
                "2024-01-01".to_string(),
                from_surface(micro(10)),
                micro(1_000_000),
                micro(1),
                0,
                None,
                None,
            )
            .unwrap_err();

        assert!(
            matches!(
                refused.downcast_ref::<AccountError>(),
                Some(AccountError::InsufficientCash { .. })
            ),
            "expected InsufficientCash, got: {refused}"
        );
        assert_eq!(figures(&acc), before);
    }

    // SEL-032 — a correction that leaves a later sale without enough behind it is refused,
    // and every transaction stands as it was
    #[test]
    fn a_correction_a_later_sale_refuses_restores_every_transaction() {
        let mut acc = funded_account();
        let purchase = buy(&mut acc, A, "2024-01-01", 10, 100);
        sell(&mut acc, A, "2024-01-03", 8, 150);
        let figures = |acc: &Account| -> Vec<(String, i64, i64)> {
            acc.transactions
                .iter()
                .map(|t| (t.id.clone(), t.quantity, t.total_amount))
                .collect()
        };
        let before = figures(&acc);

        let refused = acc
            .correct_transaction(
                &purchase,
                "2024-01-01".to_string(),
                from_surface(micro(5)),
                micro(100),
                micro(1),
                0,
                None,
                None,
            )
            .unwrap_err();

        assert!(
            matches!(
                refused.downcast_ref::<AccountError>(),
                Some(AccountError::CascadingOversell)
            ),
            "expected CascadingOversell, got: {refused}"
        );
        assert_eq!(figures(&acc), before);
    }

    // TRX-034 — cancelling the only transaction of an asset removes that holding and no other
    #[test]
    fn cancelling_the_last_transaction_of_an_asset_keeps_the_other_holdings() {
        let mut acc = funded_account();
        let only = buy(&mut acc, A, "2024-01-01", 10, 100);
        buy(&mut acc, B, "2024-01-01", 10, 200);

        acc.cancel_transaction(&only).unwrap();

        assert!(holding(&acc, A).is_none());
        assert_eq!(
            holding(&acc, B).map(|h| h.quantity),
            Some(crate::shared::domain::quantity::from_surface(micro(10)))
        );
        assert!(holding(&acc, &acc.cash_asset_id()).is_some());
    }

    // SEL-033 — cancelling a purchase recalculates the profit of its asset's sales only
    #[test]
    fn cancelling_a_purchase_updates_the_sales_of_its_asset_only() {
        let mut acc = funded_account();
        let (_, second, sale_a, sale_b) = two_assets(&mut acc);

        acc.cancel_transaction(&second).unwrap();

        assert_eq!(realized_pnl(&acc, &sale_a), Some(micro(250)));
        assert_eq!(realized_pnl(&acc, &sale_b), Some(micro(500)));
        assert_eq!(updated(&acc), vec![sale_a]);
    }

    // CSH-012 — an account holding an asset and no cash yet is seeded once
    #[test]
    fn seeding_cash_looks_for_the_cash_holding_among_the_others() {
        let mut acc = account();
        acc.holdings.push(
            Holding::new(
                "acc-1".to_string(),
                A.to_string(),
                crate::shared::domain::quantity::from_surface(micro(1)),
                micro(1),
                0,
                None,
            )
            .unwrap(),
        );
        let cash = acc.cash_asset_id();
        let cash_holdings =
            |acc: &Account| acc.holdings.iter().filter(|h| h.asset_id == cash).count();

        acc.seed_cash_holding();
        assert_eq!(cash_holdings(&acc), 1);
        acc.seed_cash_holding();
        assert_eq!(cash_holdings(&acc), 1);
        assert_eq!(acc.pending_changes.len(), 1);
    }

    // SEL-024 / SEL-026 — a holding sums the profit of its sales, losses included, and
    // remembers the day of the last one
    #[test]
    fn a_holding_sums_its_sales_and_keeps_the_last_sale_date() {
        let mut acc = funded_account();
        buy(&mut acc, A, "2024-01-01", 10, 100);
        sell(&mut acc, A, "2024-01-02", 2, 150);
        sell(&mut acc, A, "2024-01-03", 3, 80);

        let a = holding(&acc, A).unwrap();
        assert_eq!(a.total_realized_pnl, micro(100 - 60));
        assert_eq!(a.last_sold_date.as_deref(), Some("2024-01-03"));
    }

    // A holding read as of the far future is the holding the account keeps: the
    // as-of reconstruction and the replay agree on quantity, average cost, realized profit
    // and last sale date, and the as-of cash balance is the cash holding.
    #[test]
    fn the_as_of_read_and_the_replay_agree_on_the_same_ledger() {
        let mut acc = funded_account();
        two_assets(&mut acc);
        sell(&mut acc, B, "2024-02-01", 5, 150);
        acc.record_withdrawal("2024-02-02".to_string(), micro(1_000), None)
            .unwrap();
        let interest = Transaction::interest(
            "acc-1".to_string(),
            A.to_string(),
            "2024-03-01".to_string(),
            from_surface(micro(2)),
            None,
        )
        .unwrap();
        acc.apply_interest(interest).unwrap();
        let cash_interest = Transaction::interest(
            "acc-1".to_string(),
            acc.cash_asset_id(),
            "2024-03-02".to_string(),
            micro(7),
            None,
        )
        .unwrap();
        acc.apply_interest(cash_interest).unwrap();
        let dividend = Transaction::new_dividend(
            "acc-1".to_string(),
            A.to_string(),
            "2024-03-03".to_string(),
            micro(12),
            micro(1),
            None,
        )
        .unwrap();
        acc.apply_dividend(dividend).unwrap();
        acc.correct_transaction(
            &acc.transactions
                .iter()
                .find(|t| t.asset_id == A && t.transaction_type == TransactionType::Sell)
                .map(|t| t.id.clone())
                .unwrap(),
            "2024-01-03".to_string(),
            from_surface(micro(6)),
            micro(155),
            micro(1),
            micro(2),
            None,
            None,
        )
        .unwrap();

        for asset in [A, B] {
            let kept = holding(&acc, asset).unwrap();
            let read = Account::reconstruct_holding_as_of(
                &acc.transactions,
                asset,
                "9999-12-31",
                CostBasisMethod::WeightedAverage,
            );
            assert_eq!(
                (
                    read.quantity,
                    read.average_price,
                    read.total_realized_pnl,
                    read.last_sold_date.as_deref(),
                ),
                (
                    kept.quantity,
                    kept.average_price,
                    kept.total_realized_pnl,
                    kept.last_sold_date.as_deref(),
                ),
                "{asset}"
            );
        }
        let cash = acc.cash_asset_id();
        assert_eq!(
            Account::cash_balance_as_of(&acc.transactions, "9999-12-31"),
            acc.holding_quantity(&cash)
        );
        assert_eq!(
            Account::holding_snapshot_as_of(
                &acc.transactions,
                &cash,
                "9999-12-31",
                CostBasisMethod::WeightedAverage
            )
            .quantity,
            acc.holding_quantity(&cash)
        );
    }

    // INT-023 — interest on an asset credits that asset, never the cash
    #[test]
    fn interest_on_an_asset_leaves_the_cash_as_it_was() {
        let mut acc = funded_account();
        buy(&mut acc, A, "2024-01-01", 10, 100);
        let cash = acc.cash_asset_id();
        let before = acc.holding_quantity(&cash);

        let interest = Transaction::interest(
            "acc-1".to_string(),
            A.to_string(),
            "2024-06-15".to_string(),
            from_surface(micro(5)),
            None,
        )
        .unwrap();
        acc.apply_interest(interest).unwrap();

        assert_eq!(acc.holding_quantity(&cash), before);
        assert_eq!(
            acc.holding_quantity(A),
            crate::shared::domain::quantity::from_surface(micro(15))
        );
    }

    // CFR-042 — an as-of read of a ledger whose sale has nothing behind it holds nothing;
    // the average cost of nothing is zero, so the whole proceeds are profit
    #[test]
    fn an_as_of_read_of_a_sale_with_nothing_behind_it_does_not_divide_by_zero() {
        let sale = synced(A, TransactionType::Sell, "2024-01-03", 5, 150);

        let read = Account::reconstruct_holding_as_of(
            &[sale],
            A,
            "2024-12-31",
            CostBasisMethod::WeightedAverage,
        );

        assert_eq!(read.quantity, 0);
        assert_eq!(read.total_realized_pnl, micro(750));
    }

    // PRF — the cash balance as of a day counts that day's transactions
    #[test]
    fn the_cash_balance_as_of_a_day_counts_that_day() {
        let deposit = |date: &str, amount: i64| {
            Transaction::new_deposit(
                "acc-1".to_string(),
                crate::core::cash::system_cash_asset_id("EUR"),
                date.to_string(),
                micro(amount),
                None,
            )
            .unwrap()
        };
        let ledger = [deposit("2024-01-01", 100), deposit("2024-01-02", 50)];

        assert_eq!(
            Account::cash_balance_as_of(&ledger, "2024-01-01"),
            micro(100)
        );
        assert_eq!(
            Account::cash_balance_as_of(&ledger, "2024-01-02"),
            micro(150)
        );
    }

    // TRX-060 — a typed total equal to its fees is not below them: the unit price is zero
    #[test]
    fn a_typed_total_equal_to_its_fees_is_accepted() {
        let derived = Account::derive_purchase_from_total(micro(3), micro(1), micro(1), micro(3))
            .expect("a total that covers its fees");
        assert_eq!(derived, (0, micro(3)));
    }
}

#[cfg(test)]
mod preview_trade_tests {
    use super::*;

    const M: i64 = 1_000_000;

    fn by_price(unit_price: i64, exchange_rate: i64, fees: i64) -> EnteredAmount {
        EnteredAmount::UnitPrice {
            unit_price,
            exchange_rate,
            fees,
        }
    }

    fn by_total(total: i64, exchange_rate: i64, fees: i64) -> EnteredAmount {
        EnteredAmount::Total {
            total,
            exchange_rate,
            fees,
        }
    }

    // TRX-024 — one hundred-millionth of a unit, a satoshi, is recorded, replayed and sold
    // without being lost to the old scale; the money it moves stays in millionths.
    #[test]
    fn trx_024c_a_holding_past_what_storage_holds_is_refused() {
        let mut account =
            Account::new("Account".into(), String::new(), "EUR".into(), false).expect("account");
        const A_BILLION: i64 = crate::shared::domain::quantity::LARGEST_QUANTITY;
        for _ in 0..92 {
            account
                .open_holding("asset".into(), "2026-01-02".into(), A_BILLION, M)
                .expect("ninety-two billion units fit");
        }
        let refused = account
            .open_holding("asset".into(), "2026-01-02".into(), A_BILLION, M)
            .expect_err("ninety-three billion do not");
        assert!(matches!(
            refused.downcast_ref::<AccountError>(),
            Some(AccountError::QuantityOutOfRange)
        ));
        assert_eq!(account.holding_quantity("asset"), 92 * A_BILLION);
    }

    #[test]
    fn trx_024_a_satoshi_survives_recording_replay_and_sale() {
        let mut account =
            Account::new("Account".into(), String::new(), "EUR".into(), false).expect("account");
        // Fifty thousand euros a unit: one satoshi is worth half a millionth of a thousand.
        account
            .open_holding("btc".into(), "2026-01-02".into(), 300, 150_000)
            .expect("three satoshis");
        assert_eq!(account.holding_quantity("btc"), 300);

        let synced = serde_json::to_string(account.transactions.first().expect("recorded"))
            .expect("written");
        let read: Transaction = serde_json::from_str(&synced).expect("read");
        assert_eq!(read.quantity, 300);

        account
            .sell_holding(
                "btc".into(),
                "2026-01-03".into(),
                1,
                50_000 * M,
                M,
                0,
                None,
                None,
            )
            .expect("one satoshi sold");
        assert_eq!(account.holding_quantity("btc"), 299);
        let sale = account.transactions.last().expect("recorded");
        assert_eq!(sale.total_amount, 500);
    }

    // TRX-024 — a fee's removal reaches a surface in millionths.
    #[test]
    fn trx_024b_a_removal_reads_as_decimal_text() {
        let read = serde_json::to_value(ManagementFeeRemoval {
            held_quantity: 2_500_000_001,
            removed_quantity: 50_000_000,
            percent_micros: 2_000_000,
        })
        .unwrap();
        assert_eq!(read["held_quantity"], "25.00000001");
        assert_eq!(read["removed_quantity"], "0.5");
        assert_eq!(read["percent_micros"], 2_000_000);
    }

    // TRX-024B — a refusal states every decimal of what is held, even below a millionth.
    #[test]
    fn trx_024b_an_oversell_reads_as_decimal_text() {
        let refusal = Account::ensure_held(1, 150_000_000).expect_err("oversell");
        let error = refusal
            .downcast_ref::<AccountError>()
            .expect("account error");
        let read = serde_json::to_value(error).unwrap();
        assert_eq!(read["available"], "0.00000001");
        assert_eq!(read["requested"], "1.5");
    }

    // TRX-062 / TRX-026 — a purchase by unit price: total = qty × price × rate + fees.
    #[test]
    fn trx_062_a_purchase_by_unit_price_previews_its_total() {
        let preview = Account::preview_trade(
            TransactionType::Purchase,
            "2026-01-02",
            crate::shared::domain::quantity::from_surface(2 * M),
            by_price(50 * M, M, 3 * M),
        );
        assert_eq!(preview.expect("valid"), (50 * M, 103 * M));
    }

    // TRX-062 / SEL-023 — a sale by unit price: total = qty × price × rate − fees.
    #[test]
    fn trx_062_a_sale_by_unit_price_previews_its_net_total() {
        let preview = Account::preview_trade(
            TransactionType::Sell,
            "2026-01-02",
            crate::shared::domain::quantity::from_surface(2 * M),
            by_price(50 * M, M, 3 * M),
        );
        assert_eq!(preview.expect("valid"), (50 * M, 97 * M));
    }

    // TRX-062 / TRX-060 — a purchase by total keeps the total and derives the unit price.
    #[test]
    fn trx_062_a_purchase_by_total_derives_the_unit_price() {
        let preview = Account::preview_trade(
            TransactionType::Purchase,
            "2026-01-02",
            crate::shared::domain::quantity::from_surface(2 * M),
            by_total(103 * M, M, 3 * M),
        );
        assert_eq!(preview.expect("valid"), (50 * M, 103 * M));
    }

    // TRX-062 — the rejections recording would meet, before anything is written.
    #[test]
    fn trx_062_the_recording_rejections_apply_to_a_draft() {
        let preview = |kind, date, quantity, entered| {
            Account::preview_trade(
                kind,
                date,
                crate::shared::domain::quantity::from_surface(quantity),
                entered,
            )
        };
        assert!(matches!(
            preview(
                TransactionType::Purchase,
                "2026-01-02",
                0,
                by_price(50 * M, M, 0)
            ),
            Err(AccountError::QuantityNotPositive)
        ));
        assert!(matches!(
            preview(
                TransactionType::Purchase,
                "2026-01-02",
                M,
                by_price(50 * M, 0, 0)
            ),
            Err(AccountError::ExchangeRateNotPositive)
        ));
        assert!(matches!(
            preview(
                TransactionType::Purchase,
                "2999-01-01",
                M,
                by_price(50 * M, M, 0)
            ),
            Err(AccountError::DateInFuture)
        ));
        assert!(matches!(
            preview(
                TransactionType::Purchase,
                "2026-01-02",
                M,
                by_total(2 * M, M, 3 * M)
            ),
            Err(AccountError::TotalAmountBelowFees)
        ));
        assert!(matches!(
            preview(TransactionType::Sell, "2026-01-02", M, by_total(0, M, 0)),
            Err(AccountError::TotalAmountNotPositive)
        ));
        // A sale whose fees eat the whole proceeds, negative fees, and a typed total
        // whose unit price cannot be stored.
        assert!(matches!(
            preview(TransactionType::Sell, "2026-01-02", M, by_price(M, M, M)),
            Err(AccountError::TotalAmountNotPositive)
        ));
        assert!(matches!(
            preview(
                TransactionType::Purchase,
                "2026-01-02",
                M,
                by_price(M, M, -1)
            ),
            Err(AccountError::FeesNegative)
        ));
        assert!(matches!(
            preview(
                TransactionType::Purchase,
                "2026-01-02",
                1,
                by_total(i64::MAX, 1, 0)
            ),
            Err(AccountError::UnitPriceOutOfRange)
        ));
    }

    // TRX-062 — the first problem follows one order: the date before the quantity,
    // the quantity before the fees, the fees before the exchange rate.
    #[test]
    fn trx_062_the_first_problem_follows_the_listed_order() {
        let first = |date, quantity, fees, rate| {
            Account::preview_trade(
                TransactionType::Purchase,
                date,
                crate::shared::domain::quantity::from_surface(quantity),
                by_price(M, rate, fees),
            )
        };
        assert!(matches!(
            first("not a date", 0, -1, 0),
            Err(AccountError::InvalidDate)
        ));
        assert!(matches!(
            first("2026-01-02", 0, -1, 0),
            Err(AccountError::QuantityNotPositive)
        ));
        assert!(matches!(
            first("2026-01-02", M, -1, 0),
            Err(AccountError::FeesNegative)
        ));
        assert!(matches!(
            first("2026-01-02", M, 0, 0),
            Err(AccountError::ExchangeRateNotPositive)
        ));
    }
}

#[cfg(test)]
mod write_off_tests {
    use super::*;
    use crate::shared::domain::quantity::from_surface;

    const COIN: &str = "asset-coin";

    fn micro(v: i64) -> i64 {
        v * 1_000_000
    }

    fn funded() -> Account {
        let mut acc = Account::restore_with_positions(
            "acc-1".to_string(),
            "Wallet".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
            vec![],
            vec![],
        );
        acc.record_deposit("2020-01-01".to_string(), micro(1_000_000), None)
            .unwrap();
        acc
    }

    fn buy(acc: &mut Account, date: &str, quantity: i64, price: i64) {
        acc.buy_holding(
            COIN.to_string(),
            date.to_string(),
            from_surface(micro(quantity)),
            micro(price),
            micro(1),
            0,
            None,
            None,
        )
        .unwrap();
    }

    fn write_off(
        acc: &mut Account,
        date: &str,
        quantity: i64,
        reason: WriteOffReason,
    ) -> Result<Transaction> {
        let tx = Transaction::write_off(
            acc.id.clone(),
            COIN.to_string(),
            date.to_string(),
            from_surface(quantity),
            reason,
            Some("to a hardware wallet".to_string()),
        )?;
        acc.apply_write_off(tx)
    }

    fn holding(acc: &Account) -> Holding {
        acc.holdings
            .iter()
            .find(|h| h.asset_id == COIN)
            .cloned()
            .expect("the coin is held")
    }

    fn error_of(result: Result<Transaction>) -> AccountError {
        result
            .unwrap_err()
            .downcast::<AccountError>()
            .expect("an account error")
    }

    // WOF-020/021 (#550) — 10 bought at 100: writing off 2 leaves 8 at an average of 100,
    // takes 200 out of the cost, moves no cash, and its realized P&L is −200.
    #[test]
    fn wof_020_a_write_off_leaves_at_its_cost_without_cash() {
        let mut acc = funded();
        buy(&mut acc, "2024-01-02", 10, 100);
        let cash_before = acc.holding_quantity(&acc.cash_asset_id());

        let tx = write_off(&mut acc, "2024-03-01", micro(2), WriteOffReason::NetworkFee).unwrap();

        assert_eq!(tx.transaction_type, TransactionType::WriteOff);
        assert_eq!(tx.write_off_reason, Some(WriteOffReason::NetworkFee));
        assert_eq!((tx.total_amount, tx.unit_price, tx.fees), (0, 0, 0));
        assert_eq!(tx.realized_pnl, Some(-micro(200)));
        let coin = holding(&acc);
        assert_eq!(
            coin.quantity,
            crate::shared::domain::quantity::from_surface(micro(8))
        );
        assert_eq!(coin.average_price, micro(100));
        assert_eq!(coin.total_realized_pnl, -micro(200));
        assert_eq!(acc.holding_quantity(&acc.cash_asset_id()), cash_before);
    }

    // WOF-021 — a holding at zero cost realizes nothing.
    #[test]
    fn wof_021_a_write_off_of_a_zero_cost_holding_realizes_nothing() {
        let mut acc = funded();
        acc.apply_free_shares(
            Transaction::free_shares(
                acc.id.clone(),
                COIN.into(),
                "2024-01-02".into(),
                from_surface(micro(5)),
                None,
            )
            .unwrap(),
        )
        .unwrap();
        let tx = write_off(&mut acc, "2024-03-01", micro(1), WriteOffReason::Dust).unwrap();
        assert_eq!(tx.realized_pnl, Some(0));
    }

    // WOF-010 — refused on the cash line, on a position not held on its date, and above
    // what is held then.
    #[test]
    fn wof_010_a_write_off_is_refused_where_nothing_or_too_little_is_held() {
        let mut acc = funded();
        let cash = Transaction::write_off(
            acc.id.clone(),
            acc.cash_asset_id(),
            "2024-03-01".into(),
            micro(1),
            WriteOffReason::Other,
            None,
        )
        .unwrap();
        assert!(matches!(
            acc.apply_write_off(cash)
                .unwrap_err()
                .downcast::<AccountError>(),
            Ok(AccountError::TradeOnCashAsset)
        ));
        buy(&mut acc, "2024-01-02", 10, 100);
        assert!(matches!(
            error_of(write_off(
                &mut acc,
                "2023-12-31",
                micro(1),
                WriteOffReason::Lost
            )),
            AccountError::ClosedPosition
        ));
        assert!(matches!(
            error_of(write_off(
                &mut acc,
                "2024-03-01",
                micro(11),
                WriteOffReason::Lost
            )),
            AccountError::Oversell { .. }
        ));
        assert_eq!(
            holding(&acc).quantity,
            crate::shared::domain::quantity::from_surface(micro(10)),
            "a refusal changes nothing"
        );
    }

    // WOF-012 — a backdated write-off that leaves a later sale oversold is refused.
    #[test]
    fn wof_012_a_backdated_write_off_that_oversells_a_later_sale_is_refused() {
        let mut acc = funded();
        buy(&mut acc, "2024-01-02", 10, 100);
        acc.sell_holding(
            COIN.into(),
            "2024-06-01".into(),
            from_surface(micro(8)),
            micro(120),
            micro(1),
            0,
            None,
            None,
        )
        .unwrap();
        assert!(matches!(
            error_of(write_off(
                &mut acc,
                "2024-03-01",
                micro(5),
                WriteOffReason::Lost
            )),
            AccountError::CascadingOversell
        ));
        assert_eq!(
            holding(&acc).quantity,
            crate::shared::domain::quantity::from_surface(micro(2))
        );
    }

    // WOF-032 — correcting or removing the purchase a later write-off draws on is refused
    // when the replay leaves that write-off above what is held at its date.
    #[test]
    fn wof_032_an_edit_that_oversells_a_later_write_off_is_refused() {
        let mut acc = funded();
        buy(&mut acc, "2024-01-02", 10, 100);
        write_off(&mut acc, "2024-03-01", micro(8), WriteOffReason::Lost).unwrap();
        let purchase = acc
            .transactions
            .iter()
            .find(|t| t.transaction_type == TransactionType::Purchase)
            .unwrap()
            .id
            .clone();
        let corrected = acc.correct_transaction(
            &purchase,
            "2024-01-02".into(),
            from_surface(micro(5)),
            micro(100),
            micro(1),
            0,
            None,
            None,
        );
        assert!(matches!(
            corrected.unwrap_err().downcast_ref::<AccountError>(),
            Some(AccountError::CascadingOversell)
        ));
        assert!(acc.cancel_transaction(&purchase).is_err());
        assert_eq!(
            holding(&acc).quantity,
            crate::shared::domain::quantity::from_surface(micro(2))
        );
    }

    // WOF-040 — removing a write-off restores the holding exactly.
    #[test]
    fn wof_040_removing_a_write_off_restores_the_holding() {
        let mut acc = funded();
        buy(&mut acc, "2024-01-02", 10, 100);
        let before = holding(&acc);
        let tx = write_off(&mut acc, "2024-03-01", micro(3), WriteOffReason::Lost).unwrap();
        acc.cancel_transaction(&tx.id).unwrap();
        let after = holding(&acc);
        assert_eq!(
            (
                after.quantity,
                after.average_price,
                after.total_realized_pnl
            ),
            (
                before.quantity,
                before.average_price,
                before.total_realized_pnl
            )
        );
    }

    // WOF-030 — a write-off's quantity and reason are corrected, the holding replayed.
    #[test]
    fn wof_030_a_write_off_is_corrected_reason_included() {
        let mut acc = funded();
        buy(&mut acc, "2024-01-02", 10, 100);
        let tx = write_off(&mut acc, "2024-03-01", micro(2), WriteOffReason::Lost).unwrap();
        let corrected = acc
            .correct_write_off(
                &tx.id,
                "2024-03-01".into(),
                from_surface(micro(3)),
                WriteOffReason::Dust,
                None,
            )
            .unwrap();
        assert_eq!(corrected.write_off_reason, Some(WriteOffReason::Dust));
        assert_eq!(corrected.realized_pnl, Some(-micro(300)));
        assert_eq!(
            holding(&acc).quantity,
            crate::shared::domain::quantity::from_surface(micro(7))
        );
        let recorded = acc
            .pending_changes
            .iter()
            .filter(
                |change| matches!(change, AccountChange::TransactionUpdated(t) if t.id == tx.id),
            )
            .count();
        assert_eq!(recorded, 1, "the corrected write-off is recorded once");
    }

    // WOF-033 — a stored write-off without a reason is refused when corrected without one,
    // never given one the user did not choose.
    #[test]
    fn wof_033_a_write_off_without_a_reason_is_never_given_one() {
        let mut acc = funded();
        buy(&mut acc, "2024-01-02", 10, 100);
        let tx = write_off(&mut acc, "2024-03-01", micro(2), WriteOffReason::Lost).unwrap();
        let stored = acc.transactions.iter_mut().find(|t| t.id == tx.id).unwrap();
        stored.write_off_reason = None;
        let refusal = acc
            .correct_transaction(
                &tx.id,
                "2024-03-01".into(),
                from_surface(micro(3)),
                0,
                micro(1),
                0,
                None,
                None,
            )
            .unwrap_err();
        assert!(matches!(
            refusal.downcast::<AccountError>(),
            Ok(AccountError::WriteOffWithoutReason)
        ));
        let kept = acc.transactions.iter().find(|t| t.id == tx.id).unwrap();
        assert_eq!(kept.write_off_reason, None);
        assert_eq!(
            kept.quantity,
            crate::shared::domain::quantity::from_surface(micro(2))
        );
    }

    // WOF-033 — a write-off without a reason takes the one its correction names, and can be
    // deleted.
    #[test]
    fn wof_033_a_write_off_without_a_reason_takes_the_one_named_or_is_deleted() {
        let mut acc = funded();
        buy(&mut acc, "2024-01-02", 10, 100);
        let unnamed = |acc: &mut Account| {
            let tx = write_off(acc, "2024-03-01", micro(1), WriteOffReason::Lost).unwrap();
            acc.transactions
                .iter_mut()
                .find(|t| t.id == tx.id)
                .unwrap()
                .write_off_reason = None;
            tx.id
        };
        let named = unnamed(&mut acc);
        let corrected = acc
            .correct_write_off(
                &named,
                "2024-03-01".into(),
                from_surface(micro(1)),
                WriteOffReason::Dust,
                None,
            )
            .unwrap();
        assert_eq!(corrected.write_off_reason, Some(WriteOffReason::Dust));
        let deleted = unnamed(&mut acc);
        acc.cancel_transaction(&deleted).unwrap();
        assert!(acc.transactions.iter().all(|t| t.id != deleted));
    }

    // WOF-030 / #607 — a write-off's correction is refused as its recording is: above what
    // was held on the corrected date, itself left out, with that figure; on a date with
    // nothing held; and leaving a later sale short. A refusal keeps the reason.
    #[test]
    fn wof_030_a_correction_is_refused_as_the_recording_is() {
        let mut acc = funded();
        buy(&mut acc, "2024-01-02", 10, 100);
        let tx = write_off(&mut acc, "2024-03-01", micro(2), WriteOffReason::Lost).unwrap();
        let correct = |acc: &mut Account, date: &str, quantity: i64| {
            error_of(acc.correct_write_off(
                &tx.id,
                date.into(),
                from_surface(quantity),
                WriteOffReason::Dust,
                None,
            ))
        };
        assert!(matches!(
            correct(&mut acc, "2024-03-01", micro(11)),
            AccountError::Oversell {
                available: 1_000_000_000,
                requested: 1_100_000_000
            }
        ));
        assert!(matches!(
            correct(&mut acc, "2023-12-31", micro(1)),
            AccountError::ClosedPosition
        ));
        acc.sell_holding(
            COIN.into(),
            "2024-06-01".into(),
            from_surface(micro(7)),
            micro(120),
            micro(1),
            0,
            None,
            None,
        )
        .unwrap();
        assert!(matches!(
            correct(&mut acc, "2024-03-01", micro(4)),
            AccountError::CascadingOversell
        ));
        let kept = acc.transactions.iter().find(|t| t.id == tx.id).unwrap();
        assert_eq!(kept.write_off_reason, Some(WriteOffReason::Lost));
        assert_eq!(
            kept.quantity,
            crate::shared::domain::quantity::from_surface(micro(2))
        );
    }

    // SEL-030 / #607 — a sale's correction is refused against what was held just before it,
    // itself left out, with that figure; a sale's recording against what was held on its
    // date (SEL-021), a backdated one leaving a later sale short as a cascade (SEL-032).
    #[test]
    fn sel_030_a_sale_is_refused_against_what_was_held_then() {
        let mut acc = funded();
        buy(&mut acc, "2024-01-02", 10, 100);
        buy(&mut acc, "2024-05-02", 10, 100);
        let sale = acc
            .sell_holding(
                COIN.into(),
                "2024-03-01".into(),
                from_surface(micro(4)),
                micro(120),
                micro(1),
                0,
                None,
                None,
            )
            .unwrap()
            .clone();
        let corrected = acc.correct_transaction(
            &sale.id,
            "2024-03-01".into(),
            from_surface(micro(12)),
            micro(120),
            micro(1),
            0,
            None,
            None,
        );
        assert!(matches!(
            error_of(corrected.cloned()),
            AccountError::Oversell {
                available: 1_000_000_000,
                requested: 1_200_000_000
            }
        ));
        // Sixteen held today, six on 2024-04-01: a backdated sale names the six.
        let backdated = acc.sell_holding(
            COIN.into(),
            "2024-04-01".into(),
            from_surface(micro(11)),
            micro(120),
            micro(1),
            0,
            None,
            None,
        );
        assert!(matches!(
            error_of(backdated.cloned()),
            AccountError::Oversell {
                available: 600_000_000,
                requested: 1_100_000_000
            }
        ));
    }
}

#[cfg(test)]
mod carried_lots_tests {
    use super::*;
    use crate::shared::domain::quantity::from_surface;

    fn units(n: i64) -> i64 {
        from_surface(n * 1_000_000)
    }

    fn row(id: &str, kind: TransactionType, date: &str, quantity: i64, total: i64) -> Transaction {
        Transaction::restore(
            id.into(),
            "acc".into(),
            "asset".into(),
            kind,
            date.into(),
            quantity,
            0,
            1_000_000,
            0,
            total,
            None,
            None,
            format!("{date}T00:00:00Z"),
        )
    }

    fn lot(date: &str, quantity: i64, cost: i64) -> CarriedLot {
        CarriedLot {
            acquired_on: date.into(),
            quantity,
            cost,
            free: false,
        }
    }

    // EXP-026A / CBM-024 — a sale after a transfer in takes the lots it carried, each named
    // by the date the sending account acquired it on; one carrying none is one lot dated
    // the transfer, as is one whose lots do not add up to it.
    #[test]
    fn exp_026a_a_lot_a_transfer_in_brought_keeps_its_date() {
        let carried = vec![
            lot("2024-02-01", units(10), 1_000),
            lot("2024-03-01", units(5), 1_000),
        ];
        let dates = |transfer_in: Transaction| {
            let sale = row(
                "sale",
                TransactionType::Sell,
                "2024-05-01",
                units(12),
                3_000,
            );
            Account::removal_lots_in(&[transfer_in, sale], CostBasisMethod::Fifo)
                .into_iter()
                .map(|l| (l.acquired_on, l.quantity, l.cost))
                .collect::<Vec<_>>()
        };
        let transfer_in = || {
            row(
                "in",
                TransactionType::TransferIn,
                "2024-04-01",
                units(15),
                2_000,
            )
        };
        assert_eq!(
            dates(transfer_in().with_carried_lots(carried.clone())),
            [
                ("2024-02-01".to_string(), units(10), 1_000),
                ("2024-03-01".to_string(), units(2), 400),
            ]
        );
        assert_eq!(
            dates(transfer_in()),
            [("2024-04-01".to_string(), units(12), 1_600)]
        );
        let short = vec![lot("2024-02-01", units(10), 1_000)];
        assert_eq!(
            dates(transfer_in().with_carried_lots(short)),
            [("2024-04-01".to_string(), units(12), 1_600)]
        );
    }

    // CBM-024 (f) / SYN-038 — a transaction change written before data format 19 has no
    // lots: it reads as carrying none.
    #[test]
    fn cbm_024_a_change_of_an_earlier_format_carries_no_lot() {
        let mut written = serde_json::to_value(
            row(
                "in",
                TransactionType::TransferIn,
                "2024-04-01",
                units(1),
                100,
            )
            .with_carried_lots(vec![lot("2024-02-01", units(1), 100)]),
        )
        .expect("written");
        written
            .as_object_mut()
            .expect("an object")
            .remove("carried_lots");
        let read: Transaction = serde_json::from_value(written).expect("read");
        assert!(read.carried_lots.is_empty());
        assert!(!read.carries_its_lots());
    }

    // CBM-024 (b) — converted lots add up to the converted cost, what the roundings leave
    // over going to the most recent lot.
    #[test]
    fn cbm_024_converted_lots_add_up_to_the_cost_received() {
        let lots = vec![
            lot("2024-01-01", 1, 1),
            lot("2024-02-01", 1, 1),
            lot("2024-03-01", 1, 1),
        ];
        let received = converted_cost(3, 1_500_000);
        let costs: Vec<i64> = received_lots(&lots, 1_500_000, received)
            .iter()
            .map(|l| l.cost)
            .collect();
        assert_eq!((received, costs), (4, vec![1, 1, 2]));
    }
}
