use super::CarriedLot;
use crate::context::account::error::AccountError;
use crate::shared::domain::quantity::{
    quantity_text, read_scaled, scaled_text, stored_quantity, FigureTextError, MONEY_DECIMALS,
    QUANTITY_UNIT,
};
use crate::shared::infrastructure::uow::UnitOfWork;
use anyhow::Result;
use async_trait::async_trait;
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::result::Result as StdResult;
use uuid::Uuid;

/// Type of financial transaction.
#[derive(
    Debug,
    Serialize,
    Deserialize,
    Clone,
    Copy,
    Type,
    PartialEq,
    Eq,
    Hash,
    Default,
    strum_macros::Display,
    strum_macros::EnumString,
    strum_macros::EnumIter,
)]
pub enum TransactionType {
    /// A purchase (acquisition) of an asset.
    #[default]
    Purchase,
    /// A sale of a previously purchased asset.
    Sell,
    /// Seeds a holding directly from a known quantity and total cost, without full transaction history (TRX-042).
    OpeningBalance,
    /// A cash inflow from outside the application's tracked world (CSH-022).
    Deposit,
    /// A cash outflow to outside the application's tracked world (CSH-032).
    Withdrawal,
    /// A cash dividend paid by a held asset; credited to the Cash Holding (DIV-023).
    Dividend,
    /// Shares of a held asset received at no cost; quantity rises, cost basis unchanged (FSD-022).
    FreeShares,
    /// Management fee deduction: shares removed at zero cost; cost basis unchanged, VWAP concentrates (FEE-012).
    ManagementFee,
    /// A stock split rescaling the position; the micro-scaled factor is in `split_factor`
    /// (SPL-010).
    Split,
    /// Interest credited at zero cost: quantity rises, cost basis unchanged (INT-024);
    /// on the account's cash line it credits the balance directly (INT-023).
    Interest,
    /// A quantity leaving the holding without proceeds, at its weighted-average cost; no
    /// cash moves, its realised result is the cost taken out, negated (WOF-020/021).
    WriteOff,
    /// The sending side of a transfer: the quantity received leaves at its weighted-average
    /// cost, the cost it moves; no cash moves and nothing is realised (TRF-020, TRF-023).
    /// Of a cash transfer: the cash sent leaves the Cash Holding (TRF-072).
    TransferOut,
    /// The receiving side of a transfer: the quantity received enters at the cost the
    /// transfer out moved, converted at its recorded rate (TRF-020, TRF-022). Of a cash
    /// transfer: the cash received enters the Cash Holding (TRF-072).
    TransferIn,
    /// The given side of a share exchange: the quantity given leaves the holding at its cost,
    /// the cost given up; no cash moves and nothing is realized (SHX-020).
    ShareExchangeGiven,
    /// The received side of a share exchange: the quantity received enters at the cost given
    /// up less the cash part's share of it (SHX-022).
    ShareExchangeReceived,
    /// The cash part of a share exchange, on the asset given up: the cash paid credits the
    /// account and realizes what exceeds its share of the cost given up (SHX-021).
    ShareExchangeCash,
    /// A fraction of a share the broker sold for cash after its operation: the fraction
    /// leaves at its cost as a sale's quantity, the cash credited, the rest realized
    /// (FRA-020, FRA-021).
    Fraction,
}

/// Why a write-off's quantity left the holding (WOF entity).
#[derive(
    Debug,
    Serialize,
    Deserialize,
    Clone,
    Copy,
    Type,
    PartialEq,
    Eq,
    strum_macros::Display,
    strum_macros::EnumString,
)]
pub enum WriteOffReason {
    /// A fee paid in the asset itself, such as a network fee.
    NetworkFee,
    /// A remainder too small to use, left by a conversion.
    Dust,
    /// Sent to a wallet the portfolio does not track, or lost for good (WOF-022).
    Lost,
    /// Any other reason; the note says which.
    Other,
}

impl TransactionType {
    /// The type `typed` names, case ignored: one of `names`.
    pub fn named(typed: &str) -> Option<Self> {
        use strum::IntoEnumIterator;
        Self::iter().find(|kind| kind.to_string().eq_ignore_ascii_case(typed.trim()))
    }

    /// The name of every type, as a transaction carries it.
    pub fn names() -> Vec<String> {
        use strum::IntoEnumIterator;
        Self::iter().map(|kind| kind.to_string()).collect()
    }
}

/// A single financial event affecting an asset's quantity and cost basis within an account.
/// All financial fields are stored as i64 micro-units (ADR-001, TRX-024).
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Transaction {
    /// Unique identifier.
    pub id: String,
    /// The account where the transaction occurred.
    pub account_id: String,
    /// The financial asset involved.
    pub asset_id: String,
    /// Type of transaction: Purchase, Sell, or OpeningBalance.
    pub transaction_type: TransactionType,
    /// Date when the transaction was executed (ISO 8601, "YYYY-MM-DD").
    pub date: String,
    /// Number of units traded (micro-units: value × 10^6). Must be > 0, except on a split and
    /// a dividend, which hold their figure in a field of its own and leave this 0.
    pub quantity: i64,
    /// Price per unit in asset's native currency (micro-units). Can be 0 (gifted assets).
    pub unit_price: i64,
    /// Conversion rate from asset currency to account currency (micro-units).
    pub exchange_rate: i64,
    /// Transaction fees in account currency (micro-units).
    pub fees: i64,
    /// Total cost (Purchase) or proceeds (Sell) in account currency (micro-units).
    /// Must be > 0, except an OpeningBalance position may be 0 (zero-cost, TRX-045).
    pub total_amount: i64,
    /// Optional user comment.
    pub note: Option<String>,
    /// Realized P&L for Sell transactions (micro-units, SEL-024). NULL for Purchase.
    pub realized_pnl: Option<i64>,
    /// ISO 8601 timestamp of record creation — used for same-date tie-breaking (SEL-024).
    pub created_at: String,
    /// Why a write-off's quantity left (WOF entity); `None` on every other type. Absent
    /// from a change written before data format 7, read as `None` (SYN-038).
    #[serde(default)]
    pub write_off_reason: Option<WriteOffReason>,
    /// The transfer this transaction is a part of (TRF entity): its two sides and its fee in
    /// kind share it; `None` on every other transaction, and on a change written before it.
    #[serde(default)]
    pub transfer_id: Option<String>,
    /// IMP-051 — a deposit the import added before a purchase the file left unfunded;
    /// `false` on every other transaction, and on a change written before data format 11.
    #[serde(default)]
    pub added_deposit: bool,
    /// SPL-010 — a split's factor (micro-units); `None` on every other type. Absent from a
    /// change written before data format 13, which carries it in `quantity` (SYN-038).
    #[serde(default)]
    pub split_factor: Option<i64>,
    /// DIV-023 — a dividend's net amount, in the currency it was entered in (micro-units); `None` on every
    /// other type. Absent from a change written before data format 13, which carries it in
    /// `quantity` (SYN-038).
    #[serde(default)]
    pub dividend_amount: Option<i64>,
    /// CBM-024 — the lots a transfer's side moved, oldest first: under FIFO in the sending
    /// account; none on every other transaction, from an account under the weighted average,
    /// and on a change written before data format 19 (SYN-038).
    #[serde(default)]
    pub carried_lots: Vec<CarriedLot>,
    /// The share exchange this transaction is a part of (SHX entity): its given side, its
    /// received side and its cash part share it; `None` on every other transaction, and on a
    /// change written before data format 21 (SYN-038).
    #[serde(default)]
    pub share_exchange_id: Option<String>,
    /// SHX-011 — on a share exchange's received side, the value of one share received on its
    /// date in the received asset's currency (micro-units); `None` on every other transaction.
    #[serde(default)]
    pub value_received: Option<i64>,
    /// SHX-010B — on a spin-off's given side, the percentage of the original's cost the
    /// company published, in millionths of a percent; `None` on every other transaction, on a
    /// spin-off given none, and on a change written before data format 22 (SYN-038).
    #[serde(default)]
    pub spin_off_percentage: Option<i64>,
    /// FRA-012 / FRA-024 — the operation group this line is in, shared by the lines of one
    /// operation; `None` in no group, as on a change written before data format 23 (SYN-038).
    /// Loose metadata: nothing is refused by it (FRA-012).
    #[serde(default)]
    pub operation_group_id: Option<String>,
}

/// A transaction as a surface reads it: its fields, with `quantity` as decimal text
/// (TRX-024A, TRX-024B). `Transaction` itself is what storage and a sync change hold.
#[derive(Debug, Serialize, Clone, Type)]
#[specta(rename = "Transaction")]
pub struct TransactionView {
    /// Unique identifier.
    pub id: String,
    /// The account where the transaction occurred.
    pub account_id: String,
    /// The financial asset involved.
    pub asset_id: String,
    /// Type of transaction.
    pub transaction_type: TransactionType,
    /// Date when the transaction was executed (ISO 8601, "YYYY-MM-DD").
    pub date: String,
    /// What is given as its quantity (TRX-024A), as decimal text.
    pub quantity: String,
    /// Price per unit in asset's native currency (micro-units).
    pub unit_price: i64,
    /// Conversion rate from asset currency to account currency (micro-units).
    pub exchange_rate: i64,
    /// Transaction fees in account currency (micro-units).
    pub fees: i64,
    /// Total cost or proceeds in account currency (micro-units).
    pub total_amount: i64,
    /// Optional user comment.
    pub note: Option<String>,
    /// Realized P&L for Sell transactions (micro-units, SEL-024).
    pub realized_pnl: Option<i64>,
    /// ISO 8601 timestamp of record creation.
    pub created_at: String,
    /// Why a write-off's quantity left (WOF entity).
    pub write_off_reason: Option<WriteOffReason>,
    /// The transfer this transaction is a part of (TRF entity).
    pub transfer_id: Option<String>,
    /// IMP-051 — a deposit the import added before a purchase the file left unfunded.
    pub added_deposit: bool,
    /// SPL-010 — a split's factor (micro-units).
    pub split_factor: Option<i64>,
    /// DIV-023 — a dividend's net amount (micro-units).
    pub dividend_amount: Option<i64>,
    /// SHX-050 — the share exchange this transaction is a part of (SHX entity).
    pub share_exchange_id: Option<String>,
    /// SHX-011 — on a received side, the value of one share received (micro-units).
    pub value_received: Option<i64>,
    /// SHX-010B — on a spin-off's given side, the percentage of the original's cost moved
    /// (millionths of a percent).
    pub spin_off_percentage: Option<i64>,
    /// FRA-050 — the operation group this line was recorded with, if any.
    pub operation_group_id: Option<String>,
}

impl From<&Transaction> for TransactionView {
    fn from(transaction: &Transaction) -> Self {
        Self {
            id: transaction.id.clone(),
            account_id: transaction.account_id.clone(),
            asset_id: transaction.asset_id.clone(),
            transaction_type: transaction.transaction_type,
            date: transaction.date.clone(),
            quantity: transaction.shown_quantity(),
            unit_price: transaction.unit_price,
            exchange_rate: transaction.exchange_rate,
            fees: transaction.fees,
            total_amount: transaction.total_amount,
            note: transaction.note.clone(),
            realized_pnl: transaction.realized_pnl,
            created_at: transaction.created_at.clone(),
            write_off_reason: transaction.write_off_reason,
            transfer_id: transaction.transfer_id.clone(),
            added_deposit: transaction.added_deposit,
            split_factor: transaction.split_factor,
            dividend_amount: transaction.dividend_amount,
            share_exchange_id: transaction.share_exchange_id.clone(),
            value_received: transaction.value_received,
            spin_off_percentage: transaction.spin_off_percentage,
            operation_group_id: transaction.operation_group_id.clone(),
        }
    }
}

impl Transaction {
    /// Creates a new Transaction with a generated ID.
    /// Validates TRX-020 and TRX-026. Returns a typed `AccountError`
    /// so callers can propagate it through typed unions (e.g. the application-
    /// layer `AccountError` composed by `AccountService::record_deposit`).
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        account_id: String,
        asset_id: String,
        transaction_type: TransactionType,
        date: String,
        quantity: i64,
        unit_price: i64,
        exchange_rate: i64,
        fees: i64,
        total_amount: i64,
        note: Option<String>,
        realized_pnl: Option<i64>,
    ) -> StdResult<Self, AccountError> {
        Self::validate(
            &transaction_type,
            &date,
            quantity,
            unit_price,
            exchange_rate,
            fees,
            total_amount,
        )?;
        Ok(Self {
            id: Uuid::new_v4().to_string(),
            account_id,
            asset_id,
            transaction_type,
            date,
            quantity,
            unit_price,
            exchange_rate,
            fees,
            total_amount,
            note,
            realized_pnl,
            // Microsecond precision keeps the ORDER BY tiebreaker deterministic even when
            // multiple Transactions land within the same second — important for the
            // chronological cash replay (CSH-080).
            created_at: chrono::Utc::now()
                .format("%Y-%m-%dT%H:%M:%S%.6fZ")
                .to_string(),
            write_off_reason: None,
            transfer_id: None,
            added_deposit: false,
            split_factor: None,
            dividend_amount: None,
            carried_lots: Vec::new(),
            share_exchange_id: None,
            value_received: None,
            spin_off_percentage: None,
            operation_group_id: None,
        }
        .with_figure_in_its_field())
    }

    /// Creates a Transaction with a provided ID (used for updates, TRX-033).
    /// Applies the same validation as new().
    #[allow(clippy::too_many_arguments)]
    pub fn with_id(
        id: String,
        account_id: String,
        asset_id: String,
        transaction_type: TransactionType,
        date: String,
        quantity: i64,
        unit_price: i64,
        exchange_rate: i64,
        fees: i64,
        total_amount: i64,
        note: Option<String>,
        realized_pnl: Option<i64>,
        created_at: String,
    ) -> StdResult<Self, AccountError> {
        Self::validate(
            &transaction_type,
            &date,
            quantity,
            unit_price,
            exchange_rate,
            fees,
            total_amount,
        )?;
        Ok(Self {
            id,
            account_id,
            asset_id,
            transaction_type,
            date,
            quantity,
            unit_price,
            exchange_rate,
            fees,
            total_amount,
            note,
            realized_pnl,
            created_at,
            write_off_reason: None,
            transfer_id: None,
            added_deposit: false,
            split_factor: None,
            dividend_amount: None,
            carried_lots: Vec::new(),
            share_exchange_id: None,
            value_received: None,
            spin_off_percentage: None,
            operation_group_id: None,
        }
        .with_figure_in_its_field())
    }

    /// Factory: builds a Deposit transaction with cash-specific defaults
    /// (`unit_price = 1.0` micros, `exchange_rate = 1.0` micros, `fees = 0`,
    /// `total_amount = amount`).
    ///
    /// CSH-021 — `amount <= 0` is rejected here as `AmountNotPositive` so the
    /// FE sees the cash-specific error code. The check fires BEFORE the
    /// generic `Transaction::new` validator (which would otherwise raise the
    /// less-specific `QuantityNotPositive`).
    pub fn new_deposit(
        account_id: String,
        cash_asset_id: String,
        date: String,
        amount: i64,
        note: Option<String>,
    ) -> StdResult<Self, AccountError> {
        if amount <= 0 {
            return Err(AccountError::AmountNotPositive);
        }
        Self::new(
            account_id,
            cash_asset_id,
            TransactionType::Deposit,
            date,
            amount,
            1_000_000,
            1_000_000,
            0,
            amount,
            note,
            None,
        )
    }

    /// Factory: builds a Withdrawal transaction with cash-specific defaults.
    /// Same shape as `new_deposit` but with `TransactionType::Withdrawal`.
    ///
    /// CSH-031 — `amount <= 0` is rejected here as `AmountNotPositive`
    /// (mirrors `new_deposit`). CSH-080 (insufficient cash) is enforced by
    /// `Account::apply_withdrawal`, not here — this factory only validates
    /// the transaction itself.
    pub fn new_withdrawal(
        account_id: String,
        cash_asset_id: String,
        date: String,
        amount: i64,
        note: Option<String>,
    ) -> StdResult<Self, AccountError> {
        if amount <= 0 {
            return Err(AccountError::AmountNotPositive);
        }
        Self::new(
            account_id,
            cash_asset_id,
            TransactionType::Withdrawal,
            date,
            amount,
            1_000_000,
            1_000_000,
            0,
            amount,
            note,
            None,
        )
    }

    /// Factory: builds a Dividend transaction (DIV-023).
    ///
    /// `total_amount = floor(amount_micros × exchange_rate / MICRO)` in account currency.
    /// Carries `transaction_type = Dividend`, `asset_id = paying asset` (not the Cash Asset),
    /// `fees = 0`, `realized_pnl = None` (income, not a capital gain — DIV-024).
    ///
    /// DIV-021 — `amount_micros <= 0` is rejected as `AmountNotPositive` before the
    /// generic validator so the FE sees the cash-specific code.
    /// DIV-022 — `exchange_rate <= 0` is rejected as `ExchangeRateNotPositive`.
    pub fn new_dividend(
        account_id: String,
        paying_asset_id: String,
        date: String,
        amount_micros: i64,
        exchange_rate: i64,
        note: Option<String>,
    ) -> StdResult<Self, AccountError> {
        // DIV-021/022 — cash-specific codes fire before the generic validator.
        if amount_micros <= 0 {
            return Err(AccountError::AmountNotPositive);
        }
        if exchange_rate <= 0 {
            return Err(AccountError::ExchangeRateNotPositive);
        }
        // total_amount in account currency = amount × rate (i128 intermediate, ADR-001),
        // saturated, so a total past i64 is refused, never wrapped (TRX-020).
        let total_amount = crate::shared::domain::amount::saturate(
            (amount_micros as i128 * exchange_rate as i128) / 1_000_000,
        );
        Self::new(
            account_id,
            paying_asset_id,
            TransactionType::Dividend,
            date,
            amount_micros,
            1_000_000,
            exchange_rate,
            0,
            total_amount,
            note,
            None,
        )
    }

    /// Factory: builds a FreeShares transaction (FSD-022/023).
    ///
    /// Zero-cost convention: `unit_price = 0`, `exchange_rate = 1.0` micros,
    /// `fees = 0`, `total_amount = 0` (no money moves), `realized_pnl = None`.
    /// `asset_id` is the distributing asset.
    ///
    /// FSD-021 — validates the date bounds and `quantity > 0` directly; the
    /// generic validator does not apply because it rejects `total_amount = 0`
    /// for free-shares' `FreeShares` type (only `OpeningBalance` allows 0, TRX-045),
    /// which is exactly this type's convention.
    pub fn free_shares(
        account_id: String,
        asset_id: String,
        date: String,
        quantity: i64,
        note: Option<String>,
    ) -> StdResult<Self, AccountError> {
        Self::validate_date(&date)?;
        Self::ensure_quantity(quantity)?;
        Ok(Self {
            id: Uuid::new_v4().to_string(),
            account_id,
            asset_id,
            transaction_type: TransactionType::FreeShares,
            date,
            quantity,
            unit_price: 0,
            exchange_rate: 1_000_000,
            fees: 0,
            total_amount: 0,
            note,
            realized_pnl: None,
            created_at: chrono::Utc::now()
                .format("%Y-%m-%dT%H:%M:%S%.6fZ")
                .to_string(),
            write_off_reason: None,
            transfer_id: None,
            added_deposit: false,
            split_factor: None,
            dividend_amount: None,
            carried_lots: Vec::new(),
            share_exchange_id: None,
            value_received: None,
            spin_off_percentage: None,
            operation_group_id: None,
        })
    }

    /// Factory: rebuilds a FreeShares transaction with a caller-supplied ID and
    /// `created_at` (FSD-040 correction). Same zero-cost packing and FSD-021
    /// validation as `free_shares`, but preserves the transaction's identity —
    /// the type-specific sibling of `with_id` (which rejects `total_amount = 0`
    /// for the `FreeShares` type — `with_id` allows 0 only for `OpeningBalance`, TRX-045).
    pub fn free_shares_with_id(
        id: String,
        account_id: String,
        asset_id: String,
        date: String,
        quantity: i64,
        note: Option<String>,
        created_at: String,
    ) -> StdResult<Self, AccountError> {
        let mut tx = Self::free_shares(account_id, asset_id, date, quantity, note)?;
        tx.id = id;
        tx.created_at = created_at;
        Ok(tx)
    }

    /// Factory: builds a Split transaction (SPL-010/011).
    ///
    /// The micro-scaled split factor is in `split_factor` (20-for-1 →
    /// 20_000_000); `unit_price = 0`, `exchange_rate = 1.0` micros, `fees = 0`,
    /// `total_amount = 0` (a split moves no money), `realized_pnl = None`.
    ///
    /// SPL-011 — validates the date bounds, `factor > 0` and `factor ≠ ×1`
    /// directly; the generic validator does not apply because it rejects
    /// `total_amount = 0` for the `Split` type (only `OpeningBalance` allows 0,
    /// TRX-045), which is exactly this type's convention.
    pub fn split(
        account_id: String,
        asset_id: String,
        date: String,
        factor: i64,
        note: Option<String>,
    ) -> StdResult<Self, AccountError> {
        Self::validate_date(&date)?;
        if factor <= 0 {
            return Err(AccountError::SplitFactorNotPositive);
        }
        if factor == 1_000_000 {
            return Err(AccountError::SplitFactorIsOne);
        }
        // SYN-034 — no larger than every device reads.
        if factor > crate::shared::domain::amount::LARGEST_AMOUNT {
            return Err(AccountError::AmountOutOfRange);
        }
        Ok(Self {
            id: Uuid::new_v4().to_string(),
            account_id,
            asset_id,
            transaction_type: TransactionType::Split,
            date,
            quantity: 0,
            unit_price: 0,
            exchange_rate: 1_000_000,
            fees: 0,
            total_amount: 0,
            note,
            realized_pnl: None,
            created_at: chrono::Utc::now()
                .format("%Y-%m-%dT%H:%M:%S%.6fZ")
                .to_string(),
            write_off_reason: None,
            transfer_id: None,
            added_deposit: false,
            split_factor: Some(factor),
            dividend_amount: None,
            carried_lots: Vec::new(),
            share_exchange_id: None,
            value_received: None,
            spin_off_percentage: None,
            operation_group_id: None,
        })
    }

    /// Factory: rebuilds a Split transaction with a caller-supplied ID and
    /// `created_at` (SPL-030 correction). Same packing and SPL-011 validation
    /// as `split`, preserving the transaction's identity.
    pub fn split_with_id(
        id: String,
        account_id: String,
        asset_id: String,
        date: String,
        factor: i64,
        note: Option<String>,
        created_at: String,
    ) -> StdResult<Self, AccountError> {
        let mut tx = Self::split(account_id, asset_id, date, factor, note)?;
        tx.id = id;
        tx.created_at = created_at;
        Ok(tx)
    }

    /// Factory: builds a ManagementFee transaction (FEE-012/021).
    ///
    /// Zero-cost-removal convention: `unit_price = 0`, `exchange_rate = 1_000_000`,
    /// `fees = 0`, `total_amount = 0` (no cash moves), `realized_pnl = None`.
    /// `asset_id` is the charged asset; `quantity` is the number of shares removed.
    ///
    /// FEE-021 — validates the date bounds and `quantity > 0` directly; the generic
    /// validator does not apply because it rejects `total_amount = 0` for the
    /// `ManagementFee` type (only `OpeningBalance` allows 0, TRX-045).
    pub fn management_fee(
        account_id: String,
        asset_id: String,
        date: String,
        quantity: i64,
        note: Option<String>,
    ) -> StdResult<Self, AccountError> {
        Self::validate_date(&date)?;
        if quantity <= 0 {
            return Err(AccountError::QuantityNotPositive);
        }
        Ok(Self {
            id: Uuid::new_v4().to_string(),
            account_id,
            asset_id,
            transaction_type: TransactionType::ManagementFee,
            date,
            quantity,
            unit_price: 0,
            exchange_rate: 1_000_000,
            fees: 0,
            total_amount: 0,
            note,
            realized_pnl: None,
            created_at: chrono::Utc::now()
                .format("%Y-%m-%dT%H:%M:%S%.6fZ")
                .to_string(),
            write_off_reason: None,
            transfer_id: None,
            added_deposit: false,
            split_factor: None,
            dividend_amount: None,
            carried_lots: Vec::new(),
            share_exchange_id: None,
            value_received: None,
            spin_off_percentage: None,
            operation_group_id: None,
        })
    }

    /// Factory: rebuilds a ManagementFee transaction with a caller-supplied ID and
    /// `created_at` (correction path). Same zero-cost packing and FEE-021 validation
    /// as `management_fee`, but preserves the transaction's identity.
    pub fn management_fee_with_id(
        id: String,
        account_id: String,
        asset_id: String,
        date: String,
        quantity: i64,
        note: Option<String>,
        created_at: String,
    ) -> StdResult<Self, AccountError> {
        let mut tx = Self::management_fee(account_id, asset_id, date, quantity, note)?;
        tx.id = id;
        tx.created_at = created_at;
        Ok(tx)
    }

    /// Factory: builds a generated ManagementFee deduction (FEE-040) under the
    /// deterministic identity FEE-048 assigns it, so two devices generating the same
    /// period converge on one transaction. Same zero-cost packing and FEE-021
    /// validation as `management_fee`.
    pub fn generated_management_fee(
        id: String,
        account_id: String,
        asset_id: String,
        date: String,
        quantity: i64,
    ) -> StdResult<Self, AccountError> {
        let created_at = chrono::Utc::now()
            .format("%Y-%m-%dT%H:%M:%S%.6fZ")
            .to_string();
        Self::management_fee_with_id(id, account_id, asset_id, date, quantity, None, created_at)
    }

    /// Factory: builds an Interest transaction (INT-021/024).
    ///
    /// Zero-cost convention: `unit_price = 0`, `exchange_rate = 1_000_000`,
    /// `fees = 0`, `total_amount = 0` (no money moves), `realized_pnl = None`.
    /// `asset_id` is the credited asset — a held asset or the account's Cash Asset
    /// (INT-023); for the cash line `quantity` is the credited balance in
    /// account-currency micros.
    ///
    /// INT-021 — validates the date bounds and `quantity > 0` directly; the generic
    /// validator does not apply because it rejects `total_amount = 0` for the
    /// `Interest` type (only `OpeningBalance` allows 0, TRX-045).
    pub fn interest(
        account_id: String,
        asset_id: String,
        date: String,
        quantity: i64,
        note: Option<String>,
    ) -> StdResult<Self, AccountError> {
        Self::validate_date(&date)?;
        Self::ensure_quantity(quantity)?;
        Ok(Self {
            id: Uuid::new_v4().to_string(),
            account_id,
            asset_id,
            transaction_type: TransactionType::Interest,
            date,
            quantity,
            unit_price: 0,
            exchange_rate: 1_000_000,
            fees: 0,
            total_amount: 0,
            note,
            realized_pnl: None,
            created_at: chrono::Utc::now()
                .format("%Y-%m-%dT%H:%M:%S%.6fZ")
                .to_string(),
            write_off_reason: None,
            transfer_id: None,
            added_deposit: false,
            split_factor: None,
            dividend_amount: None,
            carried_lots: Vec::new(),
            share_exchange_id: None,
            value_received: None,
            spin_off_percentage: None,
            operation_group_id: None,
        })
    }

    /// Factory: rebuilds an Interest transaction with a caller-supplied ID and
    /// `created_at` (INT-040 correction). Same zero-cost packing and INT-021
    /// validation as `interest`, but preserves the transaction's identity.
    pub fn interest_with_id(
        id: String,
        account_id: String,
        asset_id: String,
        date: String,
        quantity: i64,
        note: Option<String>,
        created_at: String,
    ) -> StdResult<Self, AccountError> {
        let mut tx = Self::interest(account_id, asset_id, date, quantity, note)?;
        tx.id = id;
        tx.created_at = created_at;
        Ok(tx)
    }

    /// Factory for a write-off (WOF-011): a quantity leaving without proceeds — no unit
    /// price, no proceeds, no fees, an exchange rate of one; its realized P&L is set by the
    /// replay (WOF-021). Validates the date bounds and `quantity > 0` itself, the generic
    /// validator rejecting a zero total.
    pub fn write_off(
        account_id: String,
        asset_id: String,
        date: String,
        quantity: i64,
        reason: WriteOffReason,
        note: Option<String>,
    ) -> StdResult<Self, AccountError> {
        Self::validate_date(&date)?;
        Self::ensure_quantity(quantity)?;
        Ok(Self {
            id: Uuid::new_v4().to_string(),
            account_id,
            asset_id,
            transaction_type: TransactionType::WriteOff,
            date,
            quantity,
            unit_price: 0,
            exchange_rate: 1_000_000,
            fees: 0,
            total_amount: 0,
            note,
            realized_pnl: None,
            created_at: chrono::Utc::now()
                .format("%Y-%m-%dT%H:%M:%S%.6fZ")
                .to_string(),
            write_off_reason: Some(reason),
            transfer_id: None,
            added_deposit: false,
            split_factor: None,
            dividend_amount: None,
            carried_lots: Vec::new(),
            share_exchange_id: None,
            value_received: None,
            spin_off_percentage: None,
            operation_group_id: None,
        })
    }

    /// Factory: one side of the transfer `transfer_id` (TRF entity), the quantity received
    /// on its date. Its cost is the replay's (TRF-020): nothing on the transfer out until the
    /// sending holding is replayed, and on the transfer in the `total_amount` converted at
    /// `exchange_rate` (TRF-022), its unit price the cost over the quantity, rounded down.
    /// TRF-011 replaces TRX-020's figure checks: a cost of zero is a holding at zero cost.
    #[allow(clippy::too_many_arguments)]
    pub fn new_transfer_side(
        account_id: String,
        asset_id: String,
        transaction_type: TransactionType,
        date: String,
        quantity: i64,
        total_amount: i64,
        exchange_rate: i64,
        note: Option<String>,
        transfer_id: String,
    ) -> StdResult<Self, AccountError> {
        Self::validate_date(&date)?;
        Self::ensure_quantity(quantity)?;
        if exchange_rate <= 0 {
            return Err(AccountError::ExchangeRateNotPositive);
        }
        Self::ensure_amount(total_amount)?;
        Self::ensure_amount(exchange_rate)?;
        let unit_price = Self::unit_cost(total_amount, quantity);
        Self::ensure_amount(unit_price)?;
        Ok(Self {
            id: Uuid::new_v4().to_string(),
            account_id,
            asset_id,
            transaction_type,
            date,
            quantity,
            unit_price,
            exchange_rate,
            fees: 0,
            total_amount,
            note,
            realized_pnl: None,
            created_at: chrono::Utc::now()
                .format("%Y-%m-%dT%H:%M:%S%.6fZ")
                .to_string(),
            write_off_reason: None,
            transfer_id: Some(transfer_id),
            added_deposit: false,
            split_factor: None,
            dividend_amount: None,
            carried_lots: Vec::new(),
            share_exchange_id: None,
            value_received: None,
            spin_off_percentage: None,
            operation_group_id: None,
        })
    }

    /// Factory: one side of the cash transfer `transfer_id` (TRF-070): `amount` of the
    /// account's Cash Asset on its date, at a unit price of one (EXP-031), its cost the
    /// amount. `exchange_rate` is the rate a transfer in was converted at, one on a transfer
    /// out. TRF-071 — the amount is strictly positive and within the Cash Asset's largest
    /// quantity (TRX-024C); the date and the rate are checked as `new_transfer_side` does.
    #[allow(
        clippy::too_many_arguments,
        reason = "a side's own figures, each a plain value, as `new_transfer_side` takes them"
    )]
    pub fn new_cash_transfer_side(
        account_id: String,
        cash_asset_id: String,
        transaction_type: TransactionType,
        date: String,
        amount: i64,
        exchange_rate: i64,
        note: Option<String>,
        transfer_id: String,
    ) -> StdResult<Self, AccountError> {
        if amount <= 0 {
            return Err(AccountError::AmountNotPositive);
        }
        let mut side = Self::new_transfer_side(
            account_id,
            cash_asset_id,
            transaction_type,
            date,
            amount,
            amount,
            exchange_rate,
            note,
            transfer_id,
        )?;
        side.unit_price = 1_000_000;
        Ok(side)
    }

    /// TRF-070 — whether this is a side of a cash transfer: a transfer in or out of a Cash
    /// Asset.
    pub fn is_cash_transfer_side(&self) -> bool {
        matches!(
            self.transaction_type,
            TransactionType::TransferIn | TransactionType::TransferOut
        ) && crate::core::cash::is_cash_asset(&self.asset_id)
    }

    /// Rebuilds a side of a transfer with its identity kept (TRF-030 correction).
    #[allow(clippy::too_many_arguments)]
    pub fn transfer_side_with_id(
        id: String,
        created_at: String,
        account_id: String,
        asset_id: String,
        transaction_type: TransactionType,
        date: String,
        quantity: i64,
        total_amount: i64,
        exchange_rate: i64,
        note: Option<String>,
        transfer_id: String,
    ) -> StdResult<Self, AccountError> {
        let mut tx = Self::new_transfer_side(
            account_id,
            asset_id,
            transaction_type,
            date,
            quantity,
            total_amount,
            exchange_rate,
            note,
            transfer_id,
        )?;
        tx.id = id;
        tx.created_at = created_at;
        Ok(tx)
    }

    /// TRF-022 — a cost per unit: the cost over the quantity, rounded down (as TRX-047).
    pub fn unit_cost(total_amount: i64, quantity: i64) -> i64 {
        if quantity <= 0 {
            return 0;
        }
        crate::shared::domain::amount::saturate(
            (total_amount as i128 * QUANTITY_UNIT) / quantity as i128,
        )
    }

    /// AGT-088 / AGT-091 — whether this transaction still stands in full as `shown` stood
    /// when the owner was shown it: the same date, type, quantity, total, unit price, fees,
    /// rate and note.
    pub fn stands_as(&self, shown: &Transaction) -> bool {
        (
            &self.date,
            self.transaction_type,
            self.shown_quantity(),
            self.total_amount,
            self.unit_price,
            self.fees,
            self.exchange_rate,
            &self.note,
        ) == (
            &shown.date,
            shown.transaction_type,
            shown.shown_quantity(),
            shown.total_amount,
            shown.unit_price,
            shown.fees,
            shown.exchange_rate,
            &shown.note,
        )
    }

    /// Whether this transaction is a part of a transfer (TRF entity).
    pub fn is_transfer_part(&self) -> bool {
        self.transfer_id.is_some()
    }

    /// Rebuilds a write-off with its identity kept (WOF-030 correction).
    #[allow(clippy::too_many_arguments)]
    pub fn write_off_with_id(
        id: String,
        account_id: String,
        asset_id: String,
        date: String,
        quantity: i64,
        reason: WriteOffReason,
        note: Option<String>,
        created_at: String,
    ) -> StdResult<Self, AccountError> {
        let mut tx = Self::write_off(account_id, asset_id, date, quantity, reason, note)?;
        tx.id = id;
        tx.created_at = created_at;
        Ok(tx)
    }

    /// The same transaction with its write-off reason as stored (WOF entity): `restore`
    /// leaves it `None`, the repository sets it from its column.
    pub fn with_write_off_reason(mut self, reason: Option<WriteOffReason>) -> Self {
        self.write_off_reason = reason;
        self
    }

    /// CBM-024 — the side carrying `lots`.
    pub fn with_carried_lots(mut self, lots: Vec<CarriedLot>) -> Self {
        self.carried_lots = lots;
        self
    }

    /// CBM-024 — whether the lots it carries add up to its quantity and cost: a transfer in
    /// whose lots do not, or that carries none, brings one lot dated its date.
    pub(crate) fn carries_its_lots(&self) -> bool {
        !self.carried_lots.is_empty()
            && self
                .carried_lots
                .iter()
                .map(|l| l.quantity as i128)
                .sum::<i128>()
                == self.quantity as i128
            && self
                .carried_lots
                .iter()
                .map(|l| l.cost as i128)
                .sum::<i128>()
                == self.total_amount as i128
    }

    /// The same transaction as a part of the share exchange `share_exchange_id`, a received
    /// side with the value of one share received (SHX entity, SHX-011).
    pub fn with_share_exchange(
        mut self,
        share_exchange_id: Option<String>,
        value_received: Option<i64>,
    ) -> Self {
        self.share_exchange_id = share_exchange_id;
        self.value_received = value_received;
        self
    }

    /// FRA-024 — the operation group this transaction was stored with.
    pub fn with_operation_group_id(mut self, operation_group_id: Option<String>) -> Self {
        self.operation_group_id = operation_group_id;
        self
    }

    /// SHX-010B — the spin-off percentage this transaction was stored with (its given side's).
    pub fn with_spin_off_percentage(mut self, spin_off_percentage: Option<i64>) -> Self {
        self.spin_off_percentage = spin_off_percentage;
        self
    }

    /// SHX entity — whether this is a spin-off's given side: a given side with no quantity,
    /// which no other given side can be (SHX-010 refuses a quantity given of 0).
    pub fn is_spin_off_given(&self) -> bool {
        self.transaction_type == TransactionType::ShareExchangeGiven && self.quantity == 0
    }

    /// Whether this transaction is a part of a share exchange (SHX entity).
    pub fn is_share_exchange_part(&self) -> bool {
        self.share_exchange_id.is_some()
    }

    /// The same transaction as a part of the transfer `transfer_id` (TRF entity).
    pub fn with_transfer_id(mut self, transfer_id: Option<String>) -> Self {
        self.transfer_id = transfer_id;
        self
    }

    /// IMP-051 — this deposit marked as added by an import, or not.
    pub fn with_added_deposit(mut self, added_deposit: bool) -> Self {
        self.added_deposit = added_deposit;
        self
    }

    /// SPL-010 / DIV-023 — a split's factor and a dividend's amount, in their fields, as
    /// recording and a change written before data format 13 (SYN-038) carry them in
    /// `quantity`. Any other type, and a record already in its fields, is left as it is.
    pub fn with_figure_in_its_field(mut self) -> Self {
        match self.transaction_type {
            TransactionType::Split if self.split_factor.is_none() => {
                self.split_factor = Some(self.quantity);
                self.quantity = 0;
            }
            TransactionType::Dividend if self.dividend_amount.is_none() => {
                self.dividend_amount = Some(self.quantity);
                self.quantity = 0;
            }
            _ => {}
        }
        self
    }

    /// Sets the two fields a row stores apart from `quantity`.
    pub fn with_own_figures(
        mut self,
        split_factor: Option<i64>,
        dividend_amount: Option<i64>,
    ) -> Self {
        self.split_factor = split_factor;
        self.dividend_amount = dividend_amount;
        self
    }

    /// SPL-020 — the factor the replay rescales by.
    pub fn factor(&self) -> i64 {
        self.split_factor.unwrap_or(self.quantity)
    }

    /// TRX-024A — what a surface gives as this transaction's quantity, as decimal text: a
    /// split's factor, a dividend's amount, otherwise its quantity on its own scale.
    pub fn shown_quantity(&self) -> String {
        match self.transaction_type {
            TransactionType::Split | TransactionType::Dividend => {
                scaled_text(self.quantity_figure(), MONEY_DECIMALS)
            }
            _ => quantity_text(&self.asset_id, self.quantity),
        }
    }

    /// What a correction leaves as this transaction's quantity figure when none is given: a
    /// split's factor, a dividend's amount, otherwise its quantity, each on its own scale.
    pub fn quantity_figure(&self) -> i64 {
        match self.transaction_type {
            TransactionType::Split => self.factor(),
            TransactionType::Dividend => self.dividend_amount.unwrap_or(self.quantity),
            _ => self.quantity,
        }
    }

    /// TRX-024B — a quantity a surface sent as decimal text to correct this transaction, as
    /// stored: a split's factor and a dividend's amount are money's six decimals.
    pub fn stored_correction_quantity(&self, text: &str) -> Result<i64, FigureTextError> {
        match self.transaction_type {
            TransactionType::Split | TransactionType::Dividend => read_scaled(text, MONEY_DECIMALS),
            _ => stored_quantity(&self.asset_id, text),
        }
    }

    /// Reconstructs a Transaction from storage without validation.
    #[allow(clippy::too_many_arguments)]
    pub fn restore(
        id: String,
        account_id: String,
        asset_id: String,
        transaction_type: TransactionType,
        date: String,
        quantity: i64,
        unit_price: i64,
        exchange_rate: i64,
        fees: i64,
        total_amount: i64,
        note: Option<String>,
        realized_pnl: Option<i64>,
        created_at: String,
    ) -> Self {
        Self {
            id,
            account_id,
            asset_id,
            transaction_type,
            date,
            quantity,
            unit_price,
            exchange_rate,
            fees,
            total_amount,
            note,
            realized_pnl,
            created_at,
            write_off_reason: None,
            transfer_id: None,
            added_deposit: false,
            split_factor: None,
            dividend_amount: None,
            carried_lots: Vec::new(),
            share_exchange_id: None,
            value_received: None,
            spin_off_percentage: None,
            operation_group_id: None,
        }
    }

    /// Validates business rules (TRX-020).
    /// total_amount is computed by the orchestrator (TRX-026) before this is called —
    /// no formula check here.
    pub(super) fn validate(
        transaction_type: &TransactionType,
        date: &str,
        quantity: i64,
        unit_price: i64,
        exchange_rate: i64,
        fees: i64,
        total_amount: i64,
    ) -> StdResult<(), AccountError> {
        Self::validate_date(date)?;

        // TRX-020 — a dividend's amount, carried here, is money: held to that limit.
        if *transaction_type == TransactionType::Dividend {
            if quantity <= 0 {
                return Err(AccountError::QuantityNotPositive);
            }
            Self::ensure_amount(quantity)?;
        } else {
            Self::ensure_quantity(quantity)?;
        }

        // TRX-020 — unit_price must be >= 0
        if unit_price < 0 {
            return Err(AccountError::UnitPriceNegative);
        }

        // SEL-020 — fees must be zero or positive
        if fees < 0 {
            return Err(AccountError::FeesNegative);
        }

        // TRX-020 — exchange_rate must be strictly positive
        if exchange_rate <= 0 {
            return Err(AccountError::ExchangeRateNotPositive);
        }

        for figure in [unit_price, exchange_rate, fees, total_amount] {
            Self::ensure_amount(figure)?;
        }

        // TRX-020 — total_amount must be > 0, EXCEPT an OpeningBalance position
        // may have a zero total cost (TRX-045 — a mined / gifted / airdropped
        // position seeded at zero cost). Negative is always rejected.
        let total_amount_ok = match transaction_type {
            TransactionType::OpeningBalance => total_amount >= 0,
            _ => total_amount > 0,
        };
        if !total_amount_ok {
            return Err(AccountError::TotalAmountNotPositive);
        }

        Ok(())
    }

    /// TRX-020, SYN-034 — a figure of money no larger than every device reads.
    pub fn ensure_amount(amount: i64) -> StdResult<(), AccountError> {
        if amount > crate::shared::domain::amount::LARGEST_AMOUNT {
            return Err(AccountError::AmountOutOfRange);
        }
        Ok(())
    }

    /// TRX-020, TRX-024C — a quantity is strictly positive and no larger than every device reads.
    pub fn ensure_quantity(quantity: i64) -> StdResult<(), AccountError> {
        if quantity <= 0 {
            return Err(AccountError::QuantityNotPositive);
        }
        if quantity > crate::shared::domain::quantity::LARGEST_QUANTITY {
            return Err(AccountError::QuantityOutOfRange);
        }
        Ok(())
    }

    /// TRX-020 — date must be parseable, not in the future, not before 1900-01-01.
    pub fn validate_date(date: &str) -> StdResult<(), AccountError> {
        let parsed_date =
            NaiveDate::parse_from_str(date, "%Y-%m-%d").map_err(|_| AccountError::InvalidDate)?;
        let today = chrono::Local::now().date_naive();
        if parsed_date > today {
            return Err(AccountError::DateInFuture);
        }
        let min_date = NaiveDate::from_ymd_opt(1900, 1, 1).expect("hardcoded valid date");
        if parsed_date < min_date {
            return Err(AccountError::DateTooOld);
        }
        Ok(())
    }
}

/// Interface for transaction persistence.
#[cfg_attr(test, mockall::automock)]
#[async_trait]
pub trait TransactionRepository: Send + Sync {
    /// Fetches a transaction by ID.
    async fn get_by_id(&self, id: &str) -> Result<Option<Transaction>>;
    /// Fetches all transactions for a given account and asset, ordered chronologically (TRX-036).
    async fn get_by_account_asset(
        &self,
        account_id: &str,
        asset_id: &str,
    ) -> Result<Vec<Transaction>>;
    /// Fetches every transaction for an account across all assets (including cash),
    /// ordered chronologically by `(date, created_at)` (PRF-021).
    async fn get_all_for_account(&self, account_id: &str) -> Result<Vec<Transaction>>;
    /// Returns distinct asset IDs that have transactions for the given account (TXL-013).
    async fn get_asset_ids_for_account(&self, account_id: &str) -> Result<Vec<String>>;
    /// Returns sum of realized_pnl grouped by asset_id for Sell transactions in the account (SEL-038).
    async fn get_realized_pnl_by_account(&self, account_id: &str) -> Result<Vec<(String, i64)>>;
    /// Deletes every transaction of the account inside `unit`, each with its change
    /// (ADR-006).
    async fn delete_all_of_account_in(&self, unit: &mut UnitOfWork, account_id: &str)
        -> Result<()>;
    /// Returns true if any transaction references this asset (across all accounts).
    async fn has_transactions_for_asset(&self, asset_id: &str) -> Result<bool>;
    /// Counts all transactions for a given account (ACC-020).
    async fn count_by_account(&self, account_id: &str) -> Result<u32>;
    /// AGT-045 — marks a transaction as recorded by an agent session.
    async fn mark_agent_recording(
        &self,
        transaction_id: &str,
        recording: &AgentRecording,
    ) -> Result<()>;
    /// AGT-045 — the marks of an account's transactions, by transaction id.
    async fn agent_recordings_for_account(
        &self,
        account_id: &str,
    ) -> Result<Vec<(String, AgentRecording)>>;
    /// TRF-062 — for each transfer a part of which the account holds, the transfer's other
    /// account, by transfer id; a part left alone (TRF-041) has none.
    async fn transfer_other_accounts(&self, account_id: &str) -> Result<Vec<(String, String)>>;
    /// AGT-050 — the mark of one transaction, when an agent recorded it.
    async fn agent_recording_of(&self, transaction_id: &str) -> Result<Option<AgentRecording>>;
    /// AGT-053 — the transactions a session recorded and that still exist, the last recorded first:
    /// each with its account.
    async fn recorded_in_session(&self, session: &str) -> Result<Vec<SessionRecording>>;
}

/// A transaction a session recorded (AGT-053), by what cancelling it needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionRecording {
    /// The transaction.
    pub transaction_id: String,
    /// The account it belongs to.
    pub account_id: String,
    /// Whether it is a part of a transfer or of a share exchange, which goes with its other
    /// parts (TRF-040, SHX-040).
    pub removed_with_its_parts: bool,
}

/// The mark of a transaction an agent recorded (AGT-045): which agent, in which session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct AgentRecording {
    /// The name the agent gave for itself.
    pub agent: String,
    /// Identifies the session that recorded it.
    pub session: String,
    /// When that session started, as an RFC 3339 timestamp in the recording computer's time.
    pub session_started_at: String,
}

/// What the user entered for a purchase or sale (TRX-062): a unit price, or a typed
/// total (TRX-060 / SEL-050), each with its exchange rate and fees, in micros.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, specta::Type)]
#[serde(tag = "mode", deny_unknown_fields)]
pub enum EnteredAmount {
    /// A unit price in the asset's currency; the total is computed.
    UnitPrice {
        /// Price per unit.
        unit_price: i64,
        /// Asset to account currency rate.
        exchange_rate: i64,
        /// Fees in account currency.
        fees: i64,
    },
    /// A typed total in account currency; the unit price is derived.
    Total {
        /// The total as typed (fees included for a purchase, net for a sale).
        total: i64,
        /// Asset to account currency rate.
        exchange_rate: i64,
        /// Fees in account currency.
        fees: i64,
    },
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::domain::quantity::from_surface;

    fn make_transaction(
        quantity: i64,
        unit_price: i64,
        exchange_rate: i64,
        fees: i64,
        total_amount: i64,
    ) -> StdResult<Transaction, AccountError> {
        Transaction::new(
            "account-1".to_string(),
            "asset-1".to_string(),
            TransactionType::Purchase,
            "2020-01-01".to_string(),
            from_surface(quantity),
            unit_price,
            exchange_rate,
            fees,
            total_amount,
            None,
            None,
        )
    }

    // TRX-020 / SYN-034 — a figure of money passing a billion units, what every device
    // reads, is refused; one at the limit is recorded.
    #[test]
    fn a_figure_past_what_every_device_reads_is_refused() {
        use crate::shared::domain::amount::LARGEST_AMOUNT;
        let micro = 1_000_000i64;
        let past = LARGEST_AMOUNT + 1;
        for (label, result) in [
            ("unit price", make_transaction(micro, past, micro, 0, micro)),
            (
                "exchange rate",
                make_transaction(micro, micro, past, 0, micro),
            ),
            ("fees", make_transaction(micro, micro, micro, past, micro)),
            ("total", make_transaction(micro, micro, micro, 0, past)),
        ] {
            assert!(
                matches!(result, Err(AccountError::AmountOutOfRange)),
                "{label}: {result:?}"
            );
        }
        assert!(make_transaction(micro, micro, micro, 0, LARGEST_AMOUNT).is_ok());
        // A dividend's amount in the asset's currency is a figure of its own.
        let dividend = Transaction::new_dividend(
            "account-1".to_string(),
            "asset-1".to_string(),
            "2020-01-01".to_string(),
            past,
            1,
            None,
        );
        assert!(
            matches!(dividend, Err(AccountError::AmountOutOfRange)),
            "{dividend:?}"
        );
        let transfer = Transaction::new_transfer_side(
            "account-1".to_string(),
            "asset-1".to_string(),
            TransactionType::TransferIn,
            "2020-01-01".to_string(),
            from_surface(micro),
            past,
            micro,
            None,
            "transfer-1".to_string(),
        );
        assert!(
            matches!(transfer, Err(AccountError::AmountOutOfRange)),
            "{transfer:?}"
        );

        // A dividend's amount is money: held to that limit however it is written, a
        // correction included.
        let corrected = Transaction::validate(
            &TransactionType::Dividend,
            "2020-01-01",
            past,
            micro,
            micro,
            0,
            micro,
        );
        assert!(
            matches!(corrected, Err(AccountError::AmountOutOfRange)),
            "{corrected:?}"
        );
        // A dividend total past i64 does not wrap into a figure that would pass.
        let huge = Transaction::new_dividend(
            "account-1".to_string(),
            "asset-1".to_string(),
            "2020-01-01".to_string(),
            LARGEST_AMOUNT,
            LARGEST_AMOUNT,
            None,
        );
        assert!(
            matches!(huge, Err(AccountError::AmountOutOfRange)),
            "{huge:?}"
        );
        // A transfer's unit price, its cost over a very small quantity, is held to it too.
        let tiny = Transaction::new_transfer_side(
            "account-1".to_string(),
            "asset-1".to_string(),
            TransactionType::TransferIn,
            "2020-01-01".to_string(),
            1,
            micro * 1_000_000_000,
            micro,
            None,
            "transfer-1".to_string(),
        );
        assert!(
            matches!(tiny, Err(AccountError::AmountOutOfRange)),
            "{tiny:?}"
        );
    }

    // TRX-020 — quantity must be > 0
    #[test]
    fn rejects_zero_quantity() {
        let micro = 1_000_000i64;
        let result = make_transaction(0, micro, micro, 0, 0);
        assert!(result.is_err());
    }

    // TRX-020 — unit_price can be 0 (gifted assets, OQ-1)
    #[test]
    fn accepts_zero_unit_price() {
        // qty=1_000_000 (1.0), price=0, rate=1_000_000, fees=1_000_000 (1.0), total=1_000_000
        // expected = (1_000_000 * 0 / 1_000_000) * 1_000_000 / 1_000_000 + 1_000_000 = 1_000_000 ✓
        let micro = 1_000_000i64;
        let result = make_transaction(micro, 0, micro, micro, micro);
        assert!(result.is_ok(), "got: {:?}", result.err());
    }

    // TRX-045 — an OpeningBalance may have total_amount = 0 (zero-cost position),
    // on both the create (`new`) and edit (`with_id`) paths.
    #[test]
    fn new_allows_zero_total_amount_for_opening_balance() {
        let micro = 1_000_000i64;
        let result = Transaction::new(
            "account-1".to_string(),
            "asset-1".to_string(),
            TransactionType::OpeningBalance,
            "2020-01-01".to_string(),
            from_surface(micro), // quantity
            0,                   // unit_price
            micro,               // exchange_rate
            0,                   // fees
            0,                   // total_amount = 0 (zero-cost)
            None,
            None,
        );
        assert!(result.is_ok(), "got: {:?}", result.err());
    }

    #[test]
    fn with_id_allows_zero_total_amount_for_opening_balance() {
        let micro = 1_000_000i64;
        let result = Transaction::with_id(
            "tx-1".to_string(),
            "account-1".to_string(),
            "asset-1".to_string(),
            TransactionType::OpeningBalance,
            "2020-01-01".to_string(),
            from_surface(micro),
            0,
            micro,
            0,
            0, // total_amount = 0 (zero-cost, edit path)
            None,
            None,
            "2020-01-01T00:00:00.000000Z".to_string(),
        );
        assert!(result.is_ok(), "got: {:?}", result.err());
    }

    // TRX-045 — the carve-out is OpeningBalance-only: a Purchase with total_amount 0
    // is still rejected (buy/sell invariant untouched).
    #[test]
    fn new_still_rejects_zero_total_amount_for_purchase() {
        let micro = 1_000_000i64;
        let result = make_transaction(micro, 0, micro, 0, 0); // Purchase, total_amount = 0
        assert!(matches!(result, Err(AccountError::TotalAmountNotPositive)));
    }

    // TRX-020 — date before 1900-01-01 is rejected
    #[test]
    fn rejects_date_before_1900() {
        let micro = 1_000_000i64;
        let result = Transaction::new(
            "a".to_string(),
            "b".to_string(),
            TransactionType::Purchase,
            "1899-12-31".to_string(),
            from_surface(micro),
            micro,
            micro,
            0,
            micro,
            None,
            None,
        );
        assert!(result.is_err());
    }

    // TRX-020 — future date is rejected
    #[test]
    fn rejects_future_date() {
        let micro = 1_000_000i64;
        let result = Transaction::new(
            "a".to_string(),
            "b".to_string(),
            TransactionType::Purchase,
            "2099-01-01".to_string(),
            from_surface(micro),
            micro,
            micro,
            0,
            micro,
            None,
            None,
        );
        assert!(result.is_err());
    }

    // TRX-020 — exchange_rate must be strictly positive
    #[test]
    fn rejects_zero_exchange_rate() {
        let micro = 1_000_000i64;
        // total_amount=0 also fails (TRX-020) but exchange_rate=0 is caught first
        let result = make_transaction(micro, micro, 0, 0, 0);
        assert!(result.is_err());
    }

    // SEL-020 — fees cannot be negative
    #[test]
    fn rejects_negative_fees() {
        let micro = 1_000_000i64;
        let result = make_transaction(micro, micro, micro, -1, micro);
        assert!(result.is_err());
    }

    // TRX-042 — OpeningBalance round-trips through strum Display → from_str
    #[test]
    fn opening_balance_round_trips_through_strum() {
        use std::str::FromStr;
        let original = TransactionType::OpeningBalance;
        let as_str = original.to_string();
        let parsed = TransactionType::from_str(&as_str).expect("strum parse");
        assert_eq!(parsed, TransactionType::OpeningBalance);
    }

    // CSH-022 — Transaction::new_deposit sets the cash-specific defaults
    // (price=1.0 micros, rate=1.0 micros, fees=0, total=amount, type=Deposit).
    #[test]
    fn new_deposit_sets_cash_defaults() {
        let tx = Transaction::new_deposit(
            "acc-1".to_string(),
            "asset-cash-USD".to_string(),
            "2020-01-01".to_string(),
            500_000_000,
            None,
        )
        .unwrap();
        assert_eq!(tx.transaction_type, TransactionType::Deposit);
        assert_eq!(tx.account_id, "acc-1");
        assert_eq!(tx.asset_id, "asset-cash-USD");
        assert_eq!(tx.quantity, 500_000_000);
        assert_eq!(tx.unit_price, 1_000_000);
        assert_eq!(tx.exchange_rate, 1_000_000);
        assert_eq!(tx.fees, 0);
        assert_eq!(tx.total_amount, 500_000_000);
        assert!(tx.realized_pnl.is_none());
    }

    // CSH-021 — zero amount surfaces the cash-specific `AmountNotPositive`
    // (raised by `new_deposit`'s own check) before the generic
    // `QuantityNotPositive` from `Transaction::new` could fire.
    #[test]
    fn new_deposit_rejects_zero_amount_as_amount_not_positive() {
        let err = Transaction::new_deposit(
            "acc-1".to_string(),
            "asset-cash-USD".to_string(),
            "2020-01-01".to_string(),
            0,
            None,
        )
        .unwrap_err();
        assert!(matches!(err, AccountError::AmountNotPositive));
    }

    // CSH-032 — Transaction::new_withdrawal sets the cash-specific defaults
    // with TransactionType::Withdrawal. CSH-080 is enforced by the aggregate
    // (Account::apply_withdrawal), not by this factory.
    #[test]
    fn new_withdrawal_sets_cash_defaults() {
        let tx = Transaction::new_withdrawal(
            "acc-1".to_string(),
            "asset-cash-USD".to_string(),
            "2020-01-01".to_string(),
            250_000_000,
            Some("ATM".to_string()),
        )
        .unwrap();
        assert_eq!(tx.transaction_type, TransactionType::Withdrawal);
        assert_eq!(tx.quantity, 250_000_000);
        assert_eq!(tx.unit_price, 1_000_000);
        assert_eq!(tx.exchange_rate, 1_000_000);
        assert_eq!(tx.fees, 0);
        assert_eq!(tx.total_amount, 250_000_000);
        assert_eq!(tx.note.as_deref(), Some("ATM"));
    }

    // TRX-020 propagates through new_withdrawal unchanged.
    #[test]
    fn new_withdrawal_propagates_date_validation() {
        let err = Transaction::new_withdrawal(
            "acc-1".to_string(),
            "asset-cash-USD".to_string(),
            "1899-12-31".to_string(),
            100,
            None,
        )
        .unwrap_err();
        assert!(matches!(err, AccountError::DateTooOld));
    }

    // -------------------------------------------------------------------------
    // DIV-023 / DIV-024 — Transaction::new_dividend factory
    // -------------------------------------------------------------------------

    // DIV-023 — new_dividend sets transaction_type = Dividend, asset_id = paying
    // asset (not cash asset), realized_pnl = None.
    #[test]
    fn new_dividend_sets_dividend_defaults() {
        let total_amount = 500_000_000i64; // 500.0 account-currency
        let exchange_rate = 1_000_000i64; // 1.0 (same currency)
        let tx = Transaction::new_dividend(
            "acc-1".to_string(),
            "asset-aapl".to_string(),
            "2024-06-15".to_string(),
            500_000_000, // amount_micros in asset currency
            exchange_rate,
            None,
        )
        .unwrap();
        assert_eq!(tx.transaction_type, TransactionType::Dividend);
        assert_eq!(tx.account_id, "acc-1");
        assert_eq!(tx.asset_id, "asset-aapl");
        assert_eq!(tx.exchange_rate, exchange_rate);
        assert_eq!(tx.total_amount, total_amount);
        assert_eq!(tx.fees, 0);
        assert!(
            tx.realized_pnl.is_none(),
            "dividend realized_pnl must be None"
        );
    }

    // DIV-022 — total_amount = amount_micros × exchange_rate / MICRO.
    #[test]
    fn new_dividend_converts_amount_at_exchange_rate() {
        // amount = 100 USD, rate = 0.9 EUR/USD → total = 90 EUR
        let amount_micros = 100_000_000i64; // 100.0 asset ccy
        let exchange_rate = 900_000i64; // 0.9 account ccy per asset ccy
        let tx = Transaction::new_dividend(
            "acc-1".to_string(),
            "asset-aapl".to_string(),
            "2024-06-15".to_string(),
            amount_micros,
            exchange_rate,
            None,
        )
        .unwrap();
        // total_amount = floor(100_000_000 × 900_000 / 1_000_000) = 90_000_000
        assert_eq!(tx.total_amount, 90_000_000);
    }

    // DIV-021 — amount_micros ≤ 0 is rejected as AmountNotPositive.
    #[test]
    fn new_dividend_rejects_zero_amount() {
        let err = Transaction::new_dividend(
            "acc-1".to_string(),
            "asset-aapl".to_string(),
            "2024-06-15".to_string(),
            0,
            1_000_000,
            None,
        )
        .unwrap_err();
        assert!(
            matches!(err, AccountError::AmountNotPositive),
            "expected AmountNotPositive, got: {err:?}"
        );
    }

    // DIV-021 — negative amount_micros is rejected as AmountNotPositive.
    #[test]
    fn new_dividend_rejects_negative_amount() {
        let err = Transaction::new_dividend(
            "acc-1".to_string(),
            "asset-aapl".to_string(),
            "2024-06-15".to_string(),
            -1_000_000,
            1_000_000,
            None,
        )
        .unwrap_err();
        assert!(
            matches!(err, AccountError::AmountNotPositive),
            "expected AmountNotPositive, got: {err:?}"
        );
    }

    // DIV-022 — exchange_rate ≤ 0 is rejected as ExchangeRateNotPositive.
    #[test]
    fn new_dividend_rejects_zero_exchange_rate() {
        let err = Transaction::new_dividend(
            "acc-1".to_string(),
            "asset-aapl".to_string(),
            "2024-06-15".to_string(),
            100_000_000,
            0,
            None,
        )
        .unwrap_err();
        assert!(
            matches!(err, AccountError::ExchangeRateNotPositive),
            "expected ExchangeRateNotPositive, got: {err:?}"
        );
    }

    // DIV-021 — future date is rejected.
    #[test]
    fn new_dividend_rejects_future_date() {
        let err = Transaction::new_dividend(
            "acc-1".to_string(),
            "asset-aapl".to_string(),
            "2099-01-01".to_string(),
            100_000_000,
            1_000_000,
            None,
        )
        .unwrap_err();
        assert!(
            matches!(err, AccountError::DateInFuture),
            "expected DateInFuture, got: {err:?}"
        );
    }

    // DIV-021 — date before 1900-01-01 is rejected as DateTooOld.
    #[test]
    fn new_dividend_rejects_date_too_old() {
        let err = Transaction::new_dividend(
            "acc-1".to_string(),
            "asset-aapl".to_string(),
            "1899-12-31".to_string(),
            100_000_000,
            1_000_000,
            None,
        )
        .unwrap_err();
        assert!(
            matches!(err, AccountError::DateTooOld),
            "expected DateTooOld, got: {err:?}"
        );
    }

    // DIV-021 — invalid date string is rejected as InvalidDate.
    #[test]
    fn new_dividend_rejects_invalid_date_string() {
        let err = Transaction::new_dividend(
            "acc-1".to_string(),
            "asset-aapl".to_string(),
            "not-a-date".to_string(),
            100_000_000,
            1_000_000,
            None,
        )
        .unwrap_err();
        assert!(
            matches!(err, AccountError::InvalidDate),
            "expected InvalidDate, got: {err:?}"
        );
    }

    // DIV-024 — new_dividend carries no realized_pnl (income, not capital gain).
    #[test]
    fn new_dividend_realized_pnl_is_none() {
        let tx = Transaction::new_dividend(
            "acc-1".to_string(),
            "asset-aapl".to_string(),
            "2024-06-15".to_string(),
            100_000_000,
            1_000_000,
            Some("Q2 dividend".to_string()),
        )
        .unwrap();
        assert!(tx.realized_pnl.is_none());
        assert_eq!(tx.note.as_deref(), Some("Q2 dividend"));
    }

    // -------------------------------------------------------------------------
    // FSD-022/023 — Transaction::free_shares factory
    // -------------------------------------------------------------------------

    // FSD-022/023 — free_shares packs the contract convention exactly:
    // transaction_type = FreeShares, unit_price = 0, exchange_rate = 1_000_000,
    // fees = 0, total_amount = 0, realized_pnl = None; asset_id = distributing asset.
    #[test]
    fn free_shares_factory_packs_contract_convention() {
        // FSD-022 — Transaction::free_shares must exist and set the zero-cost convention.
        let tx = Transaction::free_shares(
            "acc-1".to_string(),
            "asset-xyz".to_string(),
            "2024-06-15".to_string(),
            from_surface(5_000_000), // 5 shares in micros
            None,
        )
        .unwrap();
        assert_eq!(
            tx.transaction_type,
            TransactionType::FreeShares,
            "transaction_type must be FreeShares"
        );
        assert_eq!(tx.account_id, "acc-1");
        assert_eq!(
            tx.asset_id, "asset-xyz",
            "asset_id must be the distributing asset"
        );
        assert_eq!(
            tx.quantity,
            crate::shared::domain::quantity::from_surface(5_000_000)
        );
        // FSD-023 — zero-cost convention: no money moves
        assert_eq!(
            tx.unit_price, 0,
            "unit_price must be 0 (no acquisition cost)"
        );
        assert_eq!(
            tx.exchange_rate, 1_000_000,
            "exchange_rate must be 1_000_000 (no FX leg)"
        );
        assert_eq!(tx.fees, 0, "fees must be 0");
        assert_eq!(
            tx.total_amount, 0,
            "total_amount must be 0 (no money moved)"
        );
        assert!(
            tx.realized_pnl.is_none(),
            "realized_pnl must be None (not a capital gain)"
        );
    }

    // FSD-022 — note is preserved on the returned transaction.
    #[test]
    fn free_shares_factory_preserves_note() {
        let tx = Transaction::free_shares(
            "acc-1".to_string(),
            "asset-xyz".to_string(),
            "2024-06-15".to_string(),
            from_surface(1_000_000),
            Some("Bonus issue 1:10".to_string()),
        )
        .unwrap();
        assert_eq!(tx.note.as_deref(), Some("Bonus issue 1:10"));
    }

    // FSD-021 — quantity ≤ 0 must be rejected as QuantityNotPositive.
    #[test]
    fn split_factory_rejects_non_positive_factor() {
        // SPL-011 — factor must be strictly positive
        for factor in [0, -5_000_000] {
            let err = Transaction::split(
                "acc-1".to_string(),
                "asset-xyz".to_string(),
                "2024-06-15".to_string(),
                factor,
                None,
            )
            .unwrap_err();
            assert!(
                matches!(err, AccountError::SplitFactorNotPositive),
                "expected SplitFactorNotPositive, got: {err:?}"
            );
        }
    }

    // SYN-034 — a split's factor past what every device reads is refused; the limit stands.
    #[test]
    fn split_factory_holds_the_factor_to_the_limit() {
        use crate::shared::domain::amount::LARGEST_AMOUNT;
        let split = |factor| {
            Transaction::split(
                "acc-1".to_string(),
                "asset-xyz".to_string(),
                "2024-06-15".to_string(),
                factor,
                None,
            )
        };
        let err = split(LARGEST_AMOUNT + 1).unwrap_err();
        assert!(matches!(err, AccountError::AmountOutOfRange), "{err:?}");
        assert!(split(LARGEST_AMOUNT).is_ok());
    }

    // SPL-011 — a ×1 split is a no-op data-entry error.
    #[test]
    fn split_factory_rejects_identity_factor() {
        let err = Transaction::split(
            "acc-1".to_string(),
            "asset-xyz".to_string(),
            "2024-06-15".to_string(),
            1_000_000,
            None,
        )
        .unwrap_err();
        assert!(
            matches!(err, AccountError::SplitFactorIsOne),
            "expected SplitFactorIsOne, got: {err:?}"
        );
    }

    // SPL-010 — the zero-money packing: factor in `split_factor`, no money fields.
    #[test]
    fn split_factory_keeps_factor_in_its_field_with_no_money() {
        let tx = Transaction::split(
            "acc-1".to_string(),
            "asset-xyz".to_string(),
            "2024-06-15".to_string(),
            20_000_000,
            None,
        )
        .unwrap();
        assert_eq!(tx.transaction_type, TransactionType::Split);
        assert_eq!(tx.quantity, 0);
        assert_eq!(tx.split_factor, Some(20_000_000));
        assert_eq!(tx.unit_price, 0);
        assert_eq!(tx.fees, 0);
        assert_eq!(tx.total_amount, 0);
        assert_eq!(tx.exchange_rate, 1_000_000);
    }

    #[test]
    fn free_shares_factory_rejects_zero_quantity() {
        // FSD-021 — quantity must be strictly positive
        let err = Transaction::free_shares(
            "acc-1".to_string(),
            "asset-xyz".to_string(),
            "2024-06-15".to_string(),
            0,
            None,
        )
        .unwrap_err();
        assert!(
            matches!(err, AccountError::QuantityNotPositive),
            "expected QuantityNotPositive, got: {err:?}"
        );
    }

    // FSD-021 — future date is rejected as DateInFuture.
    #[test]
    fn free_shares_factory_rejects_future_date() {
        // FSD-021 — date bounds: not in future
        let err = Transaction::free_shares(
            "acc-1".to_string(),
            "asset-xyz".to_string(),
            "2099-01-01".to_string(),
            from_surface(1_000_000),
            None,
        )
        .unwrap_err();
        assert!(
            matches!(err, AccountError::DateInFuture),
            "expected DateInFuture, got: {err:?}"
        );
    }

    // FSD-021 — date before 1900-01-01 is rejected as DateTooOld.
    #[test]
    fn free_shares_factory_rejects_date_too_old() {
        // FSD-021 — date bounds: not older than lower bound
        let err = Transaction::free_shares(
            "acc-1".to_string(),
            "asset-xyz".to_string(),
            "1899-12-31".to_string(),
            from_surface(1_000_000),
            None,
        )
        .unwrap_err();
        assert!(
            matches!(err, AccountError::DateTooOld),
            "expected DateTooOld, got: {err:?}"
        );
    }

    // FSD-021 — malformed date string is rejected as InvalidDate.
    #[test]
    fn free_shares_factory_rejects_invalid_date_string() {
        // FSD-021 — date must be a well-formed ISO 8601 calendar date
        let err = Transaction::free_shares(
            "acc-1".to_string(),
            "asset-xyz".to_string(),
            "not-a-date".to_string(),
            from_surface(1_000_000),
            None,
        )
        .unwrap_err();
        assert!(
            matches!(err, AccountError::InvalidDate),
            "expected InvalidDate, got: {err:?}"
        );
    }

    // -------------------------------------------------------------------------
    // TRX-024 — a surface's quantity past what storage holds saturates, and is refused.
    #[test]
    fn trx_024c_a_saturated_quantity_is_refused() {
        let refused = Transaction::new(
            "account".to_string(),
            "asset".to_string(),
            TransactionType::Purchase,
            "2024-01-01".to_string(),
            crate::shared::domain::quantity::from_surface(i64::MAX),
            1_000_000,
            1_000_000,
            0,
            1_000_000,
            None,
            None,
        );
        assert!(matches!(
            refused.expect_err("refused"),
            AccountError::QuantityOutOfRange
        ));

        // The limit itself is fine, one step past it is not.
        assert!(
            Transaction::ensure_quantity(crate::shared::domain::quantity::LARGEST_QUANTITY).is_ok()
        );
        assert!(matches!(
            Transaction::ensure_quantity(crate::shared::domain::quantity::LARGEST_QUANTITY + 1),
            Err(AccountError::QuantityOutOfRange)
        ));

        // Money on a deposit or a withdrawal reaches the same check (a dividend's amount is
        // money, TRX-020).
        for refused in [
            Transaction::new_deposit(
                "account".to_string(),
                "cash".to_string(),
                "2024-01-01".to_string(),
                crate::shared::domain::quantity::LARGEST_QUANTITY + 1,
                None,
            ),
            Transaction::new_withdrawal(
                "account".to_string(),
                "cash".to_string(),
                "2024-01-01".to_string(),
                crate::shared::domain::quantity::LARGEST_QUANTITY + 1,
                None,
            ),
        ] {
            assert!(matches!(
                refused.expect_err("refused"),
                AccountError::QuantityOutOfRange
            ));
        }

        // Every recording that carries a quantity refuses it the same way.
        let saturated = crate::shared::domain::quantity::from_surface(i64::MAX);
        let side = |transaction_type| {
            Transaction::new_transfer_side(
                "account".to_string(),
                "asset".to_string(),
                transaction_type,
                "2024-01-01".to_string(),
                saturated,
                1_000_000,
                1_000_000,
                None,
                "transfer".to_string(),
            )
        };
        for refused in [
            Transaction::free_shares(
                "account".to_string(),
                "asset".to_string(),
                "2024-01-01".to_string(),
                saturated,
                None,
            ),
            Transaction::interest(
                "account".to_string(),
                "asset".to_string(),
                "2024-01-01".to_string(),
                saturated,
                None,
            ),
            Transaction::write_off(
                "account".to_string(),
                "asset".to_string(),
                "2024-01-01".to_string(),
                saturated,
                WriteOffReason::Other,
                None,
            ),
            side(TransactionType::TransferOut),
        ] {
            assert!(matches!(
                refused.expect_err("refused"),
                AccountError::QuantityOutOfRange
            ));
        }
    }

    // TRX-024 — a surface reads a non-cash quantity in millionths, the rest in its own scale.
    #[test]
    fn trx_024b_what_a_surface_reads_as_a_quantity() {
        let on = |asset: &str, kind: TransactionType, quantity: i64| {
            Transaction::new(
                "account".to_string(),
                asset.to_string(),
                kind,
                "2024-01-01".to_string(),
                quantity,
                1_000_000,
                1_000_000,
                0,
                1_000_000,
                None,
                None,
            )
            .expect("valid")
        };
        let purchase = on("asset", TransactionType::Purchase, 123_456_789);
        assert_eq!(purchase.shown_quantity(), "1.23456789");
        assert_eq!(TransactionView::from(&purchase).quantity, "1.23456789");
        assert_eq!(
            purchase.stored_correction_quantity("1.23456789"),
            Ok(123_456_789)
        );

        let deposit = on("system-cash-eur", TransactionType::Deposit, 500_000_000);
        assert_eq!(deposit.shown_quantity(), "500");
        assert_eq!(deposit.stored_correction_quantity("500"), Ok(500_000_000));
        assert_eq!(
            deposit.stored_correction_quantity("0.0000001"),
            Err(FigureTextError::NotAFigure)
        );

        // A correction's figure on a split is its factor, on a dividend its amount.
        let mut split = purchase.clone();
        split.transaction_type = TransactionType::Split;
        assert_eq!(split.stored_correction_quantity("2"), Ok(2_000_000));
        let mut dividend = purchase.clone();
        dividend.transaction_type = TransactionType::Dividend;
        assert_eq!(dividend.stored_correction_quantity("2.5"), Ok(2_500_000));
    }

    // INT-021/024 — Transaction::interest factory
    // -------------------------------------------------------------------------

    // INT-024 — interest packs the zero-cost convention exactly:
    // transaction_type = Interest, unit_price = 0, exchange_rate = 1_000_000,
    // fees = 0, total_amount = 0, realized_pnl = None; asset_id = credited asset.
    #[test]
    fn interest_factory_packs_contract_convention() {
        let tx = Transaction::interest(
            "acc-1".to_string(),
            "asset-xyz".to_string(),
            "2024-06-15".to_string(),
            from_surface(5_000_000), // 5 units in micros
            None,
        )
        .unwrap();
        assert_eq!(
            tx.transaction_type,
            TransactionType::Interest,
            "transaction_type must be Interest"
        );
        assert_eq!(tx.account_id, "acc-1");
        assert_eq!(
            tx.asset_id, "asset-xyz",
            "asset_id must be the credited asset"
        );
        assert_eq!(
            tx.quantity,
            crate::shared::domain::quantity::from_surface(5_000_000)
        );
        // INT-024 — zero-cost convention: no money moves
        assert_eq!(
            tx.unit_price, 0,
            "unit_price must be 0 (no acquisition cost)"
        );
        assert_eq!(
            tx.exchange_rate, 1_000_000,
            "exchange_rate must be 1_000_000 (no FX leg)"
        );
        assert_eq!(tx.fees, 0, "fees must be 0");
        assert_eq!(
            tx.total_amount, 0,
            "total_amount must be 0 (no money moved)"
        );
        assert!(
            tx.realized_pnl.is_none(),
            "realized_pnl must be None (not a capital gain)"
        );
    }

    // INT-021 — quantity ≤ 0 must be rejected as QuantityNotPositive.
    #[test]
    fn interest_factory_rejects_zero_quantity() {
        let err = Transaction::interest(
            "acc-1".to_string(),
            "asset-xyz".to_string(),
            "2024-06-15".to_string(),
            0,
            None,
        )
        .unwrap_err();
        assert!(
            matches!(err, AccountError::QuantityNotPositive),
            "expected QuantityNotPositive, got: {err:?}"
        );
    }

    // INT-021 — future date is rejected as DateInFuture.
    #[test]
    fn interest_factory_rejects_future_date() {
        let err = Transaction::interest(
            "acc-1".to_string(),
            "asset-xyz".to_string(),
            "2099-01-01".to_string(),
            from_surface(1_000_000),
            None,
        )
        .unwrap_err();
        assert!(
            matches!(err, AccountError::DateInFuture),
            "expected DateInFuture, got: {err:?}"
        );
    }

    // INT-040 — interest_with_id preserves the caller-supplied identity while
    // applying the same zero-cost packing and INT-021 validation.
    #[test]
    fn interest_with_id_preserves_identity() {
        let tx = Transaction::interest_with_id(
            "tx-1".to_string(),
            "acc-1".to_string(),
            "asset-xyz".to_string(),
            "2024-06-15".to_string(),
            from_surface(2_000_000),
            Some("2024 rate".to_string()),
            "2024-06-15T00:00:00.000001Z".to_string(),
        )
        .unwrap();
        assert_eq!(tx.id, "tx-1");
        assert_eq!(tx.created_at, "2024-06-15T00:00:00.000001Z");
        assert_eq!(tx.transaction_type, TransactionType::Interest);
        assert_eq!(tx.total_amount, 0, "total_amount must remain 0 (INT-024)");
    }

    // INT-024 — Interest round-trips through strum Display → from_str
    // (the variant must be persisted as TEXT and deserialized back without error).
    #[test]
    fn interest_variant_round_trips_through_strum() {
        use std::str::FromStr;
        let original = TransactionType::Interest;
        let as_str = original.to_string();
        let parsed = TransactionType::from_str(&as_str).expect("strum parse must succeed");
        assert_eq!(
            parsed,
            TransactionType::Interest,
            "Interest must round-trip through strum"
        );
    }

    // FSD-022 — FreeShares round-trips through strum Display → from_str
    // (the variant must be persisted as TEXT and deserialized back without error).
    #[test]
    fn free_shares_variant_round_trips_through_strum() {
        // FSD-022 — strum serialization must handle FreeShares without error
        use std::str::FromStr;
        let original = TransactionType::FreeShares;
        let as_str = original.to_string();
        let parsed = TransactionType::from_str(&as_str).expect("strum parse must succeed");
        assert_eq!(
            parsed,
            TransactionType::FreeShares,
            "FreeShares must round-trip through strum"
        );
    }

    // TRX-020 — the first of January 1900 is the oldest date accepted.
    #[test]
    fn the_first_of_january_1900_is_the_oldest_date_accepted() {
        assert!(Transaction::validate_date("1900-01-01").is_ok());
        assert!(matches!(
            Transaction::validate_date("1899-12-31"),
            Err(AccountError::DateTooOld)
        ));
    }

    // SPL-010 / DIV-023 (#577) — a split and a dividend hold their figure in its own field,
    // and surfaces still show it as the quantity.
    #[test]
    fn spl_010_div_023_the_figure_is_in_its_field_and_shown_as_the_quantity() {
        let split = Transaction::split(
            "a".to_string(),
            "b".to_string(),
            "2024-01-01".to_string(),
            20_000_000,
            None,
        )
        .expect("a split");
        assert_eq!(
            (split.quantity, split.split_factor, split.factor()),
            (0, Some(20_000_000), 20_000_000)
        );
        assert_eq!(TransactionView::from(&split).quantity, "20");

        let dividend = Transaction::new_dividend(
            "a".to_string(),
            "b".to_string(),
            "2024-01-01".to_string(),
            5_000_000,
            1_000_000,
            None,
        )
        .expect("a dividend");
        assert_eq!(
            (dividend.quantity, dividend.dividend_amount),
            (0, Some(5_000_000))
        );
        assert_eq!(TransactionView::from(&dividend).quantity, "5");
    }
}
