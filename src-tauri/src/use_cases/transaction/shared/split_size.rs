//! The size of a split as a surface gives it (SPL-061, SPL-062), read by the split and by the
//! correction of one.

use crate::context::account::AccountError;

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
pub(crate) const MICRO_WIDE: i128 = 1_000_000;

/// `round(numerator / denominator)` on positive integers, halves up; `None` when the
/// result is no amount the application can hold.
pub(crate) fn rounded(numerator: i128, denominator: i128) -> Option<i64> {
    i64::try_from((2 * numerator + denominator) / (2 * denominator)).ok()
}
