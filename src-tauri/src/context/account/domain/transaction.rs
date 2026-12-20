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
#[derive(Debug, Serialize, Clone)]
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
    /// Why a write-off's quantity left (WOF entity); `None` on every other type.
    pub write_off_reason: Option<WriteOffReason>,
    /// The transfer this transaction is a part of (TRF entity): its two sides and its fee in
    /// kind share it; `None` on every other transaction.
    pub transfer_id: Option<String>,
    /// IMP-051 — a deposit the import added before a purchase the file left unfunded;
    /// `false` on every other transaction.
    pub added_deposit: bool,
    /// SPL-010 — a split's factor (micro-units); `None` on every other type.
    pub split_factor: Option<i64>,
    /// DIV-023 — a dividend's net amount, in the currency it was entered in (micro-units);
    /// `None` on every other type.
    pub dividend_amount: Option<i64>,
    /// CBM-024 — the lots a transfer's side moved, oldest first: under FIFO in the sending
    /// account; none on every other transaction and from an account under the weighted average.
    pub carried_lots: Vec<CarriedLot>,
    /// The share exchange this transaction is a part of (SHX entity): its given side, its
    /// received side and its cash part share it; `None` on every other transaction.
    pub share_exchange_id: Option<String>,
    /// SHX-011 — on a share exchange's received side, the value of one share received on its
    /// date in the received asset's currency (micro-units); `None` on every other transaction.
    pub value_received: Option<i64>,
    /// SHX-010B — on a spin-off's given side, the percentage of the original's cost the
    /// company published, in millionths of a percent; `None` on every other transaction and on
    /// a spin-off given none.
    pub spin_off_percentage: Option<i64>,
    /// FRA-012 / FRA-024 — the operation group this line is in, shared by the lines of one
    /// operation; `None` in no group.
    /// Loose metadata: nothing is refused by it (FRA-012).
    pub operation_group_id: Option<String>,
}

/// A transaction as a surface reads it: its fields, with `quantity` as decimal text
/// (TRX-024A, TRX-024B). `Transaction` itself is what storage holds.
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
        // SPL-011 — no larger than the largest amount.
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
    /// deterministic identity FEE-048 assigns it, so a period generated
    /// twice is one transaction. Same zero-cost packing and FEE-021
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
    /// recording carries them in `quantity`. Any other type, and a record already in its fields, is left as it is.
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

    /// TRX-020 — a figure of money no larger than the largest amount.
    pub fn ensure_amount(amount: i64) -> StdResult<(), AccountError> {
        if amount > crate::shared::domain::amount::LARGEST_AMOUNT {
            return Err(AccountError::AmountOutOfRange);
        }
        Ok(())
    }

    /// TRX-020, TRX-024C — a quantity is strictly positive and no larger than the largest quantity.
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
        let parsed_date = crate::shared::domain::iso_date::parse_iso_date(date)
            .ok_or(AccountError::InvalidDate)?;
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
    /// Deletes every transaction of the account inside `unit` (ADR-006).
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
#[path = "transaction_tests.rs"]
mod tests;
