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
            Self::Dividend | Self::ShareExchangeCash | Self::ReturnOfCapital => UnitMove::Unmoved,
        }
    }

    /// Whether this is a trade: a purchase or a sale, at a price in the asset's currency.
    pub fn is_trade(self) -> bool {
        matches!(self, Self::Purchase | Self::Sell)
    }

    /// The type this one may have been recorded as: a fee the bank took was a withdrawal
    /// before Account Fees, and the reverse (IMP-036D).
    pub fn fee_or_withdrawal_alike(self) -> Option<Self> {
        match self {
            Self::Withdrawal => Some(Self::AccountFee),
            Self::AccountFee => Some(Self::Withdrawal),
            _ => None,
        }
    }

    /// Whether this is a transfer's side (TRF entity).
    pub fn is_transfer(self) -> bool {
        matches!(self, Self::TransferIn | Self::TransferOut)
    }

    /// Whether this is the side of a transfer or a share exchange that gives its cost up.
    pub(crate) fn is_given_side(self) -> bool {
        matches!(self, Self::TransferOut | Self::ShareExchangeGiven)
    }

    /// Whether this takes its units' part of the cost away with them: a fee in units leaves it.
    pub(crate) fn takes_cost_away(self) -> bool {
        self.is_given_side() || matches!(self, Self::Sell | Self::Fraction | Self::WriteOff)
    }

    /// Whether this is the side of a transfer or a share exchange that takes the cost given up.
    pub(crate) fn is_received_side(self) -> bool {
        matches!(self, Self::TransferIn | Self::ShareExchangeReceived)
    }
}
