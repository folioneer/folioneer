//! What a person asks recorded by name (CLI-011, CLI-012, AGT-044): the account and the
//! asset as typed, and each transaction's values.

use jiff::civil::Date;

use crate::context::account::WriteOffReason;

/// What the user typed to name the account and the asset, and the shared values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    /// The account's name as typed.
    pub account: String,
    /// The asset's name or reference as typed.
    pub asset: String,
    /// The date, or `None` for today.
    pub date: Option<Date>,
    /// Quantity on the stored scale of a non-cash asset (TRX-024).
    pub quantity: i64,
}

/// A purchase or a sale's money side: a unit price or the broker's all-in total.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TradeAmount {
    /// Unit price in the asset's currency (micro-units).
    Price(i64),
    /// All-in total in the account's currency (micro-units).
    Total(i64),
}

/// A purchase or a sale as typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trade {
    /// Account, asset, date and quantity.
    pub target: Target,
    /// Unit price or total.
    pub amount: TradeAmount,
    /// Fees in the account's currency (micro-units).
    pub fees: i64,
    /// Exchange rate (micro-units).
    pub rate: i64,
    /// Optional note.
    pub note: Option<String>,
}

/// A dividend as typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DividendAmount {
    /// The account's name as typed.
    pub account: String,
    /// The paying asset's name or reference as typed.
    pub asset: String,
    /// The date, or `None` for today.
    pub date: Option<Date>,
    /// The amount received, in the asset's currency (micro-units).
    pub amount: i64,
    /// Exchange rate from the asset's currency to the account's (micro-units), or `None`
    /// for 1 (CLI-014).
    pub rate: Option<i64>,
    /// Optional note.
    pub note: Option<String>,
}

/// A stock split as typed: its size is a "new for old" ratio, as the window takes it
/// (SPL-062).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StockSplit {
    /// The account's name as typed.
    pub account: String,
    /// The asset's name or reference as typed.
    pub asset: String,
    /// The date, or `None` for today.
    pub date: Option<Date>,
    /// Shares after, for `old` shares before.
    pub new: i64,
    /// Shares before.
    pub old: i64,
    /// Optional note.
    pub note: Option<String>,
}

/// Free shares as typed: a quantity received at no cost.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FreeShares {
    /// The account's name as typed.
    pub account: String,
    /// The distributing asset's name or reference as typed.
    pub asset: String,
    /// The date, or `None` for today.
    pub date: Option<Date>,
    /// How many shares were received, on the stored scale of a non-cash asset (TRX-024).
    pub quantity: i64,
    /// Optional note.
    pub note: Option<String>,
}

/// A write-off as typed: a quantity that left a holding without proceeds (WOF-020).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WriteOff {
    /// The account's name as typed.
    pub account: String,
    /// The asset's name or reference as typed.
    pub asset: String,
    /// The date, or `None` for today.
    pub date: Option<Date>,
    /// The quantity that left, on the stored scale of a non-cash asset (TRX-024).
    pub quantity: i64,
    /// Why it left.
    pub reason: WriteOffReason,
    /// Optional note.
    pub note: Option<String>,
}

/// Interest as typed: a credit to a held asset, or to the account's cash when no asset is
/// named (INT-023); exactly one of the two figures is given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InterestCredit {
    /// The account's name as typed.
    pub account: String,
    /// The asset's name or reference as typed; `None` for the account's cash.
    pub asset: Option<String>,
    /// The date, or `None` for today.
    pub date: Option<Date>,
    /// The share of what is held credited (micro-percent, INT-022).
    pub percent: Option<i64>,
    /// The quantity credited, as decimal text (TRX-024B).
    pub quantity: Option<String>,
    /// Optional note.
    pub note: Option<String>,
}

/// A price of an asset at a date, as typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PriceAt {
    /// The asset's name or reference as typed.
    pub asset: String,
    /// The date, or `None` for today.
    pub date: Option<Date>,
    /// The unit price in the asset's currency (micro-units).
    pub price: i64,
}

/// A command that records a transaction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Recording {
    /// An opening balance: quantity and total cost.
    Open {
        /// Account, asset, date and quantity.
        target: Target,
        /// What the position cost in all, in the account's currency (micro-units).
        total_cost: i64,
    },
    /// A purchase.
    Buy(Trade),
    /// A sale.
    Sell(Trade),
    /// A dividend a held asset paid (DIV-023).
    Dividend(DividendAmount),
    /// A stock split of a held asset (SPL-010).
    Split(StockSplit),
    /// Free shares of a held asset (FSD-022).
    FreeShares(FreeShares),
    /// A write-off of a held asset (WOF-020).
    WriteOff(WriteOff),
    /// Interest credited to a holding or to the cash (INT-023, INT-024).
    Interest(InterestCredit),
}
