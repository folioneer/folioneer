//! The type of a transaction, and why a write-off's quantity left.

use serde::{Deserialize, Serialize};
use specta::Type;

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
    /// A charge the bank debits from the account's cash, tied to no asset: a cost, no money
    /// taken out (AFE-020, AFE-050).
    AccountFee,
    /// Capital an asset pays back: cash credited, the quantity unchanged, the holding's cost
    /// lowered by it, what the cost cannot absorb realized (ROC-020, ROC-021).
    ReturnOfCapital,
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

    /// Whether it is cash an asset pays its holder, entered as an amount: a dividend or a
    /// return of capital (DIV-023, ROC-010).
    pub fn is_paid_by_an_asset(self) -> bool {
        matches!(self, Self::Dividend | Self::ReturnOfCapital)
    }

    /// Whether its figure is held in a field of its own and its quantity left at 0: a split's
    /// factor, a dividend's amount, a return of capital's total received (TRX-024A).
    pub fn holds_its_own_figure(self) -> bool {
        self == Self::Split || self.is_paid_by_an_asset()
    }

    /// Whether the replay gives it a realized result: a sale, a Fraction, a write-off, and a
    /// return of capital for what goes beyond cost (SEL-024, WOF-021, ROC-021).
    pub fn realizes_at_its_place(self) -> bool {
        matches!(
            self,
            Self::Sell | Self::Fraction | Self::WriteOff | Self::ReturnOfCapital
        )
    }

    /// The name of every type, as a transaction carries it.
    pub fn names() -> Vec<String> {
        use strum::IntoEnumIterator;
        Self::iter().map(|kind| kind.to_string()).collect()
    }
}
