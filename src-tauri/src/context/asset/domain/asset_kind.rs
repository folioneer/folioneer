//! What an asset is: its class and its kind, what each starts from, and what the form of a kind
//! asks for (AST-030, AST-037).

use serde::{Deserialize, Serialize};
use specta::Type;

/// Represents the classification of an asset.
#[derive(
    Debug,
    Serialize,
    Deserialize,
    Default,
    Clone,
    Type,
    PartialEq,
    Eq,
    strum_macros::Display,
    strum_macros::EnumString,
)]
pub enum AssetClass {
    /// Real estate properties or REITs.
    RealEstate,
    /// Fiat currency or highly liquid equivalents.
    #[default]
    Cash,
    /// Individual company equities.
    Stocks,
    /// Fixed income securities.
    Bonds,
    /// Exchange Traded Funds.
    ETF,
    /// Exchange Traded Products — umbrella class for ETF, ETN, and ETC
    /// instruments that OpenFIGI returns under a single `"ETP"` securityType
    /// (WEB-023). Used when the structural distinction isn't available; users
    /// can edit the class manually if they need ETF/ETN/ETC granularity.
    ETP,
    /// Managed investment funds.
    MutualFunds,
    /// Cryptocurrencies or other blockchain-based assets.
    DigitalAsset,
    /// Leveraged or contingent instruments derived from an underlying asset (warrants, options, futures, rights).
    Derivatives,
}

impl AssetClass {
    /// The classes a user may create an asset in (CSH-015): every class but Cash, whose
    /// assets the application seeds itself.
    pub const fn user_addable() -> &'static [AssetClass] {
        &[
            AssetClass::RealEstate,
            AssetClass::Stocks,
            AssetClass::Bonds,
            AssetClass::ETF,
            AssetClass::ETP,
            AssetClass::MutualFunds,
            AssetClass::DigitalAsset,
            AssetClass::Derivatives,
        ]
    }

    /// Returns the default risk level for this asset class (R3).
    pub fn default_risk(&self) -> u8 {
        match self {
            AssetClass::Cash => 1,
            AssetClass::Bonds => 2,
            AssetClass::RealEstate => 2,
            AssetClass::MutualFunds => 3,
            AssetClass::ETF => 3,
            AssetClass::ETP => 3,
            AssetClass::Stocks => 4,
            AssetClass::DigitalAsset => 5,
            AssetClass::Derivatives => 5,
        }
    }
}

/// How an asset is identified and priced (AST-030); separate from its class, which says
/// what it is economically.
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
pub enum AssetKind {
    /// A listing: an instrument, by its ISIN, on an exchange, in a currency.
    Listed,
    /// Identified by its symbol, unique among crypto assets.
    Crypto,
    /// What no market lists; its reference is unique among custom assets.
    Custom,
    /// The application's own, one per currency.
    Cash,
}

impl AssetKind {
    /// The kind of an asset that carries none (AST-034): one that existed before kinds, or
    /// arrives in a change written before them. The Cash class is cash, the digital-asset
    /// class is crypto, an ISIN makes it listed, anything else is custom.
    pub fn of(class: &AssetClass, isin: Option<&str>) -> Self {
        match class {
            AssetClass::Cash => AssetKind::Cash,
            AssetClass::DigitalAsset => AssetKind::Crypto,
            _ if isin.is_some_and(|isin| !isin.trim().is_empty()) => AssetKind::Listed,
            _ => AssetKind::Custom,
        }
    }

    /// The kind of an asset added without stating one (AST-034A): the one [`AssetKind::of`]
    /// makes, but never custom. What is not cash nor crypto is listed, so that one with no
    /// ISIN is refused for it (AST-031) until the caller gives the ISIN or states `Custom`.
    pub fn of_added(class: &AssetClass) -> Self {
        match Self::of(class, None) {
            AssetKind::Custom => AssetKind::Listed,
            kind => kind,
        }
    }

    /// AST-024, AST-037 — whether an asset of this kind may be marked as bearing interest:
    /// a crypto asset never is.
    pub fn may_bear_interest(self) -> bool {
        self != AssetKind::Crypto
    }

    /// AST-031 — whether an asset of this kind is always of the kind's own class: cash and
    /// crypto.
    pub(super) fn has_its_own_class(self) -> bool {
        matches!(self, AssetKind::Cash | AssetKind::Crypto)
    }

    /// AST-031 — whether an asset of this kind has neither an ISIN nor an exchange: a crypto
    /// or a custom one.
    pub(super) fn is_unlisted(self) -> bool {
        matches!(self, AssetKind::Crypto | AssetKind::Custom)
    }
}

/// A class a user may create an asset in, with the risk level a new asset of it starts at.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct AssetClassDefault {
    /// The class.
    pub class: AssetClass,
    /// The risk level preselected for it (R3).
    pub default_risk: u8,
}

/// What the form of one kind asks for (AST-037): the classes it offers and the fields it
/// shows, so that no interface decides it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct AssetKindForm {
    /// The kind.
    pub kind: AssetKind,
    /// The classes an asset of this kind may be of, in the order they are offered.
    pub classes: Vec<AssetClassDefault>,
    /// The class preselected.
    pub class: AssetClass,
    /// Whether an asset of this kind has an ISIN — required when it does (AST-031).
    pub has_isin: bool,
    /// Whether an asset of this kind may be on an exchange (AST-031).
    pub has_exchange: bool,
    /// Whether an asset of this kind starts from the lookup (AST-037).
    pub has_lookup: bool,
    /// Whether the reference of an asset of this kind is proposed from its name (AST-038).
    pub proposes_reference: bool,
    /// Whether an asset of this kind may be marked as bearing interest (AST-024).
    pub may_bear_interest: bool,
}

impl AssetKindForm {
    fn of(kind: AssetKind, class: AssetClass) -> Self {
        let classes = AssetClass::user_addable()
            .iter()
            .filter(|class| {
                (AssetKind::of(class, None) == AssetKind::Crypto) == (kind == AssetKind::Crypto)
            })
            .map(|class| AssetClassDefault {
                class: class.clone(),
                default_risk: class.default_risk(),
            })
            .collect();
        Self {
            kind,
            classes,
            class,
            has_isin: kind == AssetKind::Listed,
            has_exchange: kind == AssetKind::Listed,
            has_lookup: kind == AssetKind::Listed,
            proposes_reference: kind == AssetKind::Custom,
            may_bear_interest: kind.may_bear_interest(),
        }
    }
}

/// AST-038 — the reference proposed for a custom asset from its name: its letters and
/// digits in capitals, every run of anything else as one hyphen. A Latin letter loses its
/// accent; a mark that belongs to another script is part of its letter and stays.
pub fn proposed_reference(name: &str) -> String {
    use unicode_normalization::char::is_combining_mark;
    use unicode_normalization::UnicodeNormalization;

    let mut reference = String::new();
    let mut after_latin_letter = false;
    for character in name.nfd() {
        if is_combining_mark(character) {
            if !after_latin_letter && !reference.is_empty() && !reference.ends_with('-') {
                reference.push(character);
            }
            continue;
        }
        after_latin_letter = character.is_ascii_alphabetic();
        if character.is_alphanumeric() {
            reference.extend(character.to_uppercase());
        } else if !reference.is_empty() && !reference.ends_with('-') {
            reference.push('-');
        }
    }
    reference.trim_end_matches('-').nfc().collect()
}

/// The risk scale of an asset: the levels a user may pick, lowest risk first.
pub const RISK_LEVELS: std::ops::RangeInclusive<u8> = 1..=5;

/// What a new asset starts from, in every interface: the classes a user may pick
/// (CSH-015), each with its default risk level (R3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct AssetCreationDefaults {
    /// The kinds a user may create an asset of, in the order they are offered, each with
    /// what its form asks for (AST-037).
    pub kinds: Vec<AssetKindForm>,
    /// The kind preselected.
    pub kind: AssetKind,
    /// The classes a user may create an asset in, in the order they are offered.
    pub classes: Vec<AssetClassDefault>,
    /// The class preselected.
    pub class: AssetClass,
    /// The risk levels a user may pick, lowest risk first.
    pub risk_levels: Vec<u8>,
    /// The risk level preselected: the preselected class's.
    pub risk_level: u8,
}

impl AssetCreationDefaults {
    /// AST-037 — the class preselected for an asset of `kind`; none for a kind no user
    /// creates an asset of.
    pub fn class_of(kind: AssetKind) -> Option<AssetClass> {
        Self::current()
            .kinds
            .into_iter()
            .find(|form| form.kind == kind)
            .map(|form| form.class)
    }

    /// The defaults of this application.
    pub fn current() -> Self {
        Self {
            kinds: vec![
                AssetKindForm::of(AssetKind::Listed, AssetClass::Stocks),
                AssetKindForm::of(AssetKind::Crypto, AssetClass::DigitalAsset),
                AssetKindForm::of(AssetKind::Custom, AssetClass::RealEstate),
            ],
            kind: AssetKind::Listed,
            classes: AssetClass::user_addable()
                .iter()
                .map(|class| AssetClassDefault {
                    class: class.clone(),
                    default_risk: class.default_risk(),
                })
                .collect(),
            class: AssetClass::Stocks,
            risk_levels: RISK_LEVELS.collect(),
            risk_level: AssetClass::Stocks.default_risk(),
        }
    }
}

#[cfg(test)]
#[path = "asset_kind_tests.rs"]
mod tests;
