use super::transaction::TransactionType;

/// What a transaction does to the units of the position it is recorded on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnitMove {
    /// Units come in: bought, opened with, transferred in or received in an exchange.
    BroughtIn,
    /// Units come in with no trade: free shares, interest, and the cash paid in.
    Credited,
    /// Units leave.
    TakenOut,
    /// Every unit held is rescaled by the split's factor (SPL-020).
    Rescaled,
    /// No unit moves.
    Unmoved,
}

impl TransactionType {
    /// What this type does to the units held.
    pub fn unit_move(self) -> UnitMove {
        match self {
            Self::Purchase
            | Self::OpeningBalance
            | Self::TransferIn
            | Self::ShareExchangeReceived => UnitMove::BroughtIn,
            Self::FreeShares | Self::Interest | Self::Deposit => UnitMove::Credited,
            Self::Sell
            | Self::Fraction
            | Self::ManagementFee
            | Self::WriteOff
            | Self::TransferOut
            | Self::ShareExchangeGiven
            | Self::Withdrawal
            | Self::AccountFee => UnitMove::TakenOut,
            Self::Split => UnitMove::Rescaled,
            Self::Dividend | Self::ShareExchangeCash => UnitMove::Unmoved,
        }
    }

    /// Whether this is a trade: a purchase or a sale, at a price in the asset's currency.
    pub fn is_trade(self) -> bool {
        matches!(self, Self::Purchase | Self::Sell)
    }

    /// Whether this is a transfer's side (TRF entity).
    pub fn is_transfer(self) -> bool {
        matches!(self, Self::TransferIn | Self::TransferOut)
    }
}
