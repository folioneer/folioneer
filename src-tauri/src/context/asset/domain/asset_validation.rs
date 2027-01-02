//! What a user gives an asset, judged field by field in one answer (AST-043).

use super::asset_kind::{AssetClass, AssetKind, RISK_LEVELS};
use super::exchange::{self, Exchange};
use super::isin::validate_isin;
use crate::context::asset::error::AssetError;
use iso_currency::Currency;
use serde::Serialize;
use specta::Type;
use std::str::FromStr;

/// Why one field of an asset is to correct (AST-043). Its text names the field, for an AI
/// agent and the command line; the value refused is never part of it.
#[derive(Debug, thiserror::Error, Serialize, Type, Clone, PartialEq, Eq)]
#[serde(tag = "code")]
pub enum AssetInvalidReason {
    /// The name is empty or whitespace-only.
    #[error("the name is missing")]
    NameEmpty,
    /// The reference is empty or whitespace-only.
    #[error("the reference is missing")]
    ReferenceEmpty,
    /// The class and the kind do not go together (AST-031): the Cash class with the cash
    /// kind, the digital-asset class with the crypto kind, and neither with another.
    #[error("the class {class} does not go with the kind {kind}")]
    ClassNotAllowed {
        /// The kind asked for.
        kind: AssetKind,
        /// The class asked for.
        class: AssetClass,
    },
    /// The currency is not a valid ISO 4217 code.
    #[error("the currency is not a valid ISO 4217 code")]
    InvalidCurrency {
        /// The currency the caller gave.
        currency: String,
    },
    /// The risk level is outside the 1–5 range.
    #[error("the risk level is not between 1 and 5")]
    InvalidRiskLevel {
        /// The risk level the caller gave.
        received: u8,
    },
    /// A listed asset has an ISIN (AST-031), and an asset whose kind is not stated is never
    /// taken for a custom one (AST-034A).
    #[error("the ISIN is missing: give it, or state the kind Custom for an asset no market lists")]
    IsinRequired,
    /// A crypto or a custom asset has no ISIN (AST-031).
    #[error("leave the ISIN out: an asset of kind {kind} has none")]
    IsinNotAllowed {
        /// The kind that forbids it.
        kind: AssetKind,
    },
    /// The ISIN fails the ISO 6166 format (AST-001, WEB-016): its length, its characters or
    /// its check digit.
    #[error("the ISIN is not a valid one")]
    InvalidIsinFormat,
    /// A crypto or a custom asset is on no exchange (AST-031).
    #[error("leave the exchange out: an asset of kind {kind} has none")]
    ExchangeNotAllowed {
        /// The kind that forbids it.
        kind: AssetKind,
    },
    /// The exchange is not one of the curated list (AST-001).
    #[error("the exchange is not a known MIC code")]
    InvalidExchange {
        /// The MIC code the caller gave, named apart from the `code` of the serde tag.
        exchange_code: String,
    },
    /// A crypto asset is never marked as bearing interest (AST-024).
    #[error("an asset marked as bearing interest cannot be of kind {kind}")]
    InterestNotAllowed {
        /// The kind that forbids it.
        kind: AssetKind,
    },
}

/// The fields to correct as one sentence, each with its code.
pub(crate) fn told(reasons: &[AssetInvalidReason]) -> String {
    reasons
        .iter()
        .map(|reason| format!("{reason} ({})", reason.code()))
        .collect::<Vec<_>>()
        .join("; ")
}

impl AssetInvalidReason {
    /// Its serde tag.
    fn code(&self) -> &'static str {
        match self {
            Self::NameEmpty => "NameEmpty",
            Self::ReferenceEmpty => "ReferenceEmpty",
            Self::ClassNotAllowed { .. } => "ClassNotAllowed",
            Self::InvalidCurrency { .. } => "InvalidCurrency",
            Self::InvalidRiskLevel { .. } => "InvalidRiskLevel",
            Self::IsinRequired => "IsinRequired",
            Self::IsinNotAllowed { .. } => "IsinNotAllowed",
            Self::InvalidIsinFormat => "InvalidIsinFormat",
            Self::ExchangeNotAllowed { .. } => "ExchangeNotAllowed",
            Self::InvalidExchange { .. } => "InvalidExchange",
            Self::InterestNotAllowed { .. } => "InterestNotAllowed",
        }
    }
}

/// What a user gives an asset: every field a creation or an edit sets, the ones left as they
/// were included.
#[derive(Debug, Clone)]
pub struct AssetEdit {
    /// Its kind.
    pub kind: AssetKind,
    /// Its name.
    pub name: String,
    /// Its class.
    pub class: AssetClass,
    /// The currency it is priced in.
    pub currency: String,
    /// Its risk level.
    pub risk_level: u8,
    /// Its reference, as typed.
    pub reference: String,
    /// Its ISIN, as typed.
    pub isin: Option<String>,
    /// The exchange it is listed on.
    pub exchange: Option<Exchange>,
    /// Whether it earns interest.
    pub interest_bearing: bool,
}

impl AssetEdit {
    /// AST-001, AST-024, AST-031, AST-043 — these fields as the asset keeps them (its
    /// reference trimmed and in upper case, its ISIN normalised), or every field to correct,
    /// each with one reason.
    pub(super) fn checked(mut self) -> Result<Self, AssetError> {
        self.isin = given(self.isin);
        let mut reasons = Vec::new();
        if self.name.trim().is_empty() {
            reasons.push(AssetInvalidReason::NameEmpty);
        }
        if self.reference.trim().is_empty() {
            reasons.push(AssetInvalidReason::ReferenceEmpty);
        }
        reasons.extend(class_problem(self.kind, &self.class));
        if Currency::from_str(&self.currency).is_err() {
            reasons.push(AssetInvalidReason::InvalidCurrency {
                currency: self.currency.clone(),
            });
        }
        if !RISK_LEVELS.contains(&self.risk_level) {
            reasons.push(AssetInvalidReason::InvalidRiskLevel {
                received: self.risk_level,
            });
        }
        match isin_problem(self.kind, self.isin.is_some()) {
            Some(problem) => reasons.push(problem),
            None => match self.isin.as_deref().map(validate_isin).transpose() {
                Ok(isin) => self.isin = isin,
                Err(err) => {
                    tracing::debug!(target: crate::core::logger::BACKEND, err = ?err, "ISIN refused");
                    reasons.push(AssetInvalidReason::InvalidIsinFormat);
                }
            },
        }
        if let Some(exchange) = &self.exchange {
            if let Some(problem) = exchange_problem(self.kind, true) {
                reasons.push(problem);
            } else if exchange::lookup(&exchange.code).is_none() {
                reasons.push(AssetInvalidReason::InvalidExchange {
                    exchange_code: exchange.code.clone(),
                });
            }
        }
        if self.interest_bearing && !self.kind.may_bear_interest() {
            reasons.push(AssetInvalidReason::InterestNotAllowed { kind: self.kind });
        }
        if !reasons.is_empty() {
            return Err(AssetError::AssetInvalid { reasons });
        }
        self.reference = self.reference.trim().to_uppercase();
        Ok(self)
    }
}

/// AST-001 — a text typed, blank counting as none.
pub(crate) fn given(text: Option<String>) -> Option<String> {
    text.filter(|text| !text.trim().is_empty())
}

/// AST-031 — the Cash class and the cash kind go together, as do the digital-asset class and
/// the crypto kind.
pub(super) fn class_problem(kind: AssetKind, class: &AssetClass) -> Option<AssetInvalidReason> {
    let kind_of_class = AssetKind::of(class, None);
    let class_decides = kind_of_class != AssetKind::Custom;
    ((class_decides || kind.has_its_own_class()) && kind_of_class != kind).then(|| {
        AssetInvalidReason::ClassNotAllowed {
            kind,
            class: class.clone(),
        }
    })
}

/// AST-031 — a listed asset has an ISIN; a crypto or a custom one has none. Cash is the
/// application's and has nothing to check.
pub(super) fn isin_problem(kind: AssetKind, has_isin: bool) -> Option<AssetInvalidReason> {
    if kind == AssetKind::Listed && !has_isin {
        return Some(AssetInvalidReason::IsinRequired);
    }
    (has_isin && kind.is_unlisted()).then_some(AssetInvalidReason::IsinNotAllowed { kind })
}

/// AST-031 — a crypto or a custom asset is on no exchange; a listed one may be.
pub(super) fn exchange_problem(kind: AssetKind, has_exchange: bool) -> Option<AssetInvalidReason> {
    (has_exchange && kind.is_unlisted()).then_some(AssetInvalidReason::ExchangeNotAllowed { kind })
}

#[cfg(test)]
#[path = "asset_validation_tests.rs"]
mod tests;
