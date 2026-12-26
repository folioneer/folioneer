use super::category::AssetCategory;
use super::exchange::{self, Exchange};
use super::isin::validate_isin;
use crate::context::asset::error::AssetError;
use crate::shared::infrastructure::uow::UnitOfWork;
use anyhow::Result;
use async_trait::async_trait;
use iso_currency::Currency;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::result::Result as StdResult;
use std::str::FromStr;
use uuid::Uuid;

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
            may_bear_interest: kind != AssetKind::Crypto,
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

/// Another asset that is a listing of the same instrument (AST-039).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct OtherListing {
    /// The other asset.
    pub asset_id: String,
    /// Its reference there.
    pub reference: String,
    /// Its exchange, when it has one.
    pub exchange: Option<Exchange>,
    /// Its currency.
    pub currency: String,
}

/// A listed asset and the other listings of its instrument (AST-039).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct AssetListings {
    /// The asset.
    pub asset_id: String,
    /// The other listings of the same instrument, by exchange then currency.
    pub others: Vec<OtherListing>,
}

/// The risk scale of an asset: the levels a user may pick, lowest risk first.
pub const RISK_LEVELS: std::ops::RangeInclusive<u8> = 1..=5;

/// What a new asset starts from, in every interface: the classes a user may pick
/// (CSH-015), each with its default risk level (R3), and the category preselected.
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
    /// The category a new asset is in until the user picks one.
    pub category_id: String,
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
            category_id: super::category::SYSTEM_CATEGORY_ID.to_string(),
        }
    }
}

/// The rule an asset to settle breaks (AST-035): one of what its kind forbids (AST-031), or
/// being the same as another asset (AST-032).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "code")]
pub enum KindProblem {
    /// Its class and its kind do not go together.
    ClassNotAllowed,
    /// It is listed and has no ISIN.
    IsinRequired,
    /// It is not listed and has an ISIN.
    IsinNotAllowed,
    /// It is not listed and is on an exchange.
    ExchangeNotAllowed,
    /// It is the same asset as another.
    SameAsAnother {
        /// The other asset.
        other_id: String,
        /// Its name, for the interface to show.
        other_name: String,
    },
}

/// An asset the rules of its kind would refuse today, and the first rule it breaks (AST-035).
#[derive(Debug, Clone, Serialize, Type)]
pub struct AssetToSettle {
    /// The asset, as it is.
    pub asset: Asset,
    /// The rule it breaks.
    pub problem: KindProblem,
}

/// A financial instrument or resource held by a user.
#[derive(Debug, Serialize, Deserialize, Clone, Type)]
pub struct Asset {
    /// Unique identifier.
    pub id: String,
    /// Display name.
    pub name: String,
    /// How the asset is identified and priced (AST-030).
    pub kind: AssetKind,
    /// Asset classification.
    pub class: AssetClass,
    /// Category link.
    pub category: AssetCategory,
    /// ISO 4217 currency code.
    pub currency: String,
    /// Risk score from 1 to 5.
    pub risk_level: u8,
    /// Ticker / free-form reference (mandatory — R1). For quoted assets that
    /// also carry an ISIN, the canonical ISO 6166 identity lives in `isin`
    /// (AST-023); `reference` holds the provider-lookup symbol (Yahoo, etc.).
    pub reference: String,
    /// Optional ISIN (ISO 6166, 12 chars, Luhn-validated — AST-023). Stored
    /// in the normalized uppercase form returned by `validate_isin`.
    pub isin: Option<String>,
    /// Whether the asset is archived (soft-archived, reversible).
    pub is_archived: bool,
    /// Optional canonical trading venue (AST-021).
    pub exchange: Option<Exchange>,
    /// When true, the asset is excluded from every price-fetch task scope
    /// (MKT-150 / MKT-151, ADR-014), preserving its most recently recorded
    /// price. Independent of `is_archived`; toggled only by the dedicated
    /// `block_price_refresh` / `unblock_price_refresh` actions.
    pub price_refresh_blocked: bool,
    /// When true, the asset is an eligible target for Interest credits
    /// (AST-024 / INT-012). The account's Cash Asset is always eligible
    /// regardless of this flag (INT-023).
    pub interest_bearing: bool,
}

impl Asset {
    /// Creates a new Asset.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        kind: AssetKind,
        name: String,
        class: AssetClass,
        category: AssetCategory,
        currency: String,
        risk_level: u8,
        reference: String,
        isin: Option<String>,
        exchange: Option<Exchange>,
        interest_bearing: bool,
    ) -> StdResult<Self, AssetError> {
        Self::validate(&name, risk_level, &currency, &reference, exchange.as_ref())?;

        let reference = reference.trim().to_uppercase();
        let isin = normalize_optional_isin(isin)?;
        Self::ensure_kind_allows(kind, &class, isin.as_deref(), exchange.as_ref())?;

        Ok(Self {
            id: Uuid::new_v4().to_string(),
            kind,
            name,
            class,
            category,
            currency,
            risk_level,
            reference,
            isin,
            is_archived: false,
            exchange,
            price_refresh_blocked: false,
            interest_bearing,
        })
    }

    /// Reconstructs an Asset with a known ID (used for updates).
    #[allow(clippy::too_many_arguments)]
    pub fn with_id(
        asset_id: String,
        kind: AssetKind,
        name: String,
        class: AssetClass,
        category: AssetCategory,
        currency: String,
        risk_level: u8,
        reference: String,
        isin: Option<String>,
        is_archived: bool,
        exchange: Option<Exchange>,
        price_refresh_blocked: bool,
        interest_bearing: bool,
    ) -> StdResult<Self, AssetError> {
        Self::validate(&name, risk_level, &currency, &reference, exchange.as_ref())?;

        let reference = reference.trim().to_uppercase();
        let isin = normalize_optional_isin(isin)?;
        Self::ensure_kind_allows(kind, &class, isin.as_deref(), exchange.as_ref())?;

        Ok(Self {
            id: asset_id,
            kind,
            name,
            class,
            category,
            currency,
            risk_level,
            reference,
            isin,
            is_archived,
            exchange,
            price_refresh_blocked,
            interest_bearing,
        })
    }

    /// AST-031 — what each kind requires and forbids: a listed asset has an ISIN; a crypto
    /// or a custom one has neither ISIN nor exchange; the Cash class and the cash kind go
    /// together, as do the digital-asset class and the crypto kind. Cash is the
    /// application's and carries nothing else to check.
    fn ensure_kind_allows(
        kind: AssetKind,
        class: &AssetClass,
        isin: Option<&str>,
        exchange: Option<&Exchange>,
    ) -> StdResult<(), AssetError> {
        let kind_of_class = AssetKind::of(class, None);
        let class_decides = kind_of_class != AssetKind::Custom;
        let kind_decides = matches!(kind, AssetKind::Cash | AssetKind::Crypto);
        if (class_decides || kind_decides) && kind_of_class != kind {
            return Err(AssetError::ClassNotAllowed {
                kind,
                class: class.clone(),
            });
        }
        match kind {
            AssetKind::Cash => Ok(()),
            AssetKind::Listed if isin.is_none() => Err(AssetError::IsinRequired),
            AssetKind::Listed => Ok(()),
            AssetKind::Crypto | AssetKind::Custom if isin.is_some() => {
                Err(AssetError::IsinNotAllowed { kind })
            }
            AssetKind::Crypto | AssetKind::Custom if exchange.is_some() => {
                Err(AssetError::ExchangeNotAllowed { kind })
            }
            AssetKind::Crypto | AssetKind::Custom => Ok(()),
        }
    }

    /// AST-031 — the rule of its kind this asset breaks, if any: one that existed before
    /// kinds may break one, and is left as it is for the user to settle (AST-035).
    pub fn kind_problem(&self) -> Option<KindProblem> {
        match Self::ensure_kind_allows(
            self.kind,
            &self.class,
            self.isin.as_deref(),
            self.exchange.as_ref(),
        ) {
            Err(AssetError::ClassNotAllowed { .. }) => Some(KindProblem::ClassNotAllowed),
            Err(AssetError::IsinRequired) => Some(KindProblem::IsinRequired),
            Err(AssetError::IsinNotAllowed { .. }) => Some(KindProblem::IsinNotAllowed),
            Err(AssetError::ExchangeNotAllowed { .. }) => Some(KindProblem::ExchangeNotAllowed),
            _ => None,
        }
    }

    /// AST-039 — whether `other` is another listing of this asset's instrument: both are
    /// listed and share their ISIN.
    pub fn is_another_listing_of(&self, other: &Asset) -> bool {
        self.id != other.id
            && self.kind == AssetKind::Listed
            && other.kind == AssetKind::Listed
            && self.isin.is_some()
            && self.isin == other.isin
    }

    /// AST-032 — whether `other` is the same asset as this one: two listed assets sharing
    /// ISIN, exchange and currency; two crypto assets sharing a symbol; two custom assets
    /// sharing a reference. References are compared without case. Cash is never compared:
    /// the application keeps one per currency itself.
    pub fn is_same_as(&self, other: &Asset) -> bool {
        if self.id == other.id || self.kind != other.kind {
            return false;
        }
        match self.kind {
            AssetKind::Listed => {
                self.isin.is_some()
                    && self.isin == other.isin
                    && self.exchange.as_ref().map(|exchange| &exchange.code)
                        == other.exchange.as_ref().map(|exchange| &exchange.code)
                    && self.currency == other.currency
            }
            AssetKind::Crypto | AssetKind::Custom => {
                self.reference.to_uppercase() == other.reference.to_uppercase()
            }
            AssetKind::Cash => false,
        }
    }

    fn validate(
        name: &str,
        risk_level: u8,
        currency: &str,
        reference: &str,
        exchange: Option<&Exchange>,
    ) -> StdResult<(), AssetError> {
        if name.trim().is_empty() {
            return Err(AssetError::NameEmpty);
        }
        if reference.trim().is_empty() {
            return Err(AssetError::ReferenceEmpty);
        }
        if !RISK_LEVELS.contains(&risk_level) {
            return Err(AssetError::InvalidRiskLevel {
                received: risk_level,
            });
        }
        if Currency::from_str(currency).is_err() {
            return Err(AssetError::InvalidCurrency {
                currency: currency.to_string(),
            });
        }
        if let Some(exchange) = exchange {
            if exchange::lookup(&exchange.code).is_none() {
                return Err(AssetError::InvalidExchange {
                    exchange_code: exchange.code.clone(),
                });
            }
        }
        Ok(())
    }

    /// Restores an Asset from storage (no validation — already validated at write time).
    #[allow(clippy::too_many_arguments)]
    pub fn restore(
        asset_id: String,
        kind: AssetKind,
        name: String,
        class: AssetClass,
        category: AssetCategory,
        currency: String,
        risk_level: u8,
        reference: String,
        isin: Option<String>,
        is_archived: bool,
        exchange: Option<Exchange>,
        price_refresh_blocked: bool,
        interest_bearing: bool,
    ) -> Self {
        Self {
            id: asset_id,
            kind,
            name,
            class,
            category,
            currency,
            risk_level,
            reference,
            isin,
            is_archived,
            exchange,
            price_refresh_blocked,
            interest_bearing,
        }
    }

    /// Returns true if this is the system Cash Asset (CSH-016 / CSH-017).
    pub(crate) fn is_cash(&self) -> bool {
        self.class == AssetClass::Cash
    }

    /// Aggregate-level invariant: the system Cash Asset cannot be edited, archived,
    /// unarchived, or deleted by the user (CSH-016).
    pub fn ensure_user_managed(&self) -> Result<(), AssetError> {
        if self.is_cash() {
            return Err(AssetError::CashAssetNotEditable);
        }
        Ok(())
    }

    /// Aggregate-level invariant: an archived asset cannot be edited (R6). Archive
    /// must be reverted (`unarchive`) first.
    pub fn ensure_not_archived(&self) -> Result<(), AssetError> {
        if self.is_archived {
            return Err(AssetError::Archived);
        }
        Ok(())
    }

    /// Aggregate root method: applies an edit to this asset. Enforces the
    /// system-asset (CSH-016) and not-archived (R6) invariants on the loaded
    /// state, refuses an edit into the application's cash (AST-031), then
    /// validates the proposed input. Returns the updated `Asset`
    /// for the caller to persist.
    // The argument count mirrors the field set of Asset and matches the
    // existing `with_id` factory (B32 precedent above). It cannot be split
    // without introducing an intermediate value object.
    #[allow(clippy::too_many_arguments)]
    pub fn update_from(
        self,
        kind: AssetKind,
        name: String,
        class: AssetClass,
        category: AssetCategory,
        currency: String,
        risk_level: u8,
        reference: String,
        isin: Option<String>,
        exchange: Option<Exchange>,
        interest_bearing: bool,
    ) -> Result<Self, AssetError> {
        self.ensure_user_managed()?;
        self.ensure_not_archived()?;
        if kind == AssetKind::Cash || class == AssetClass::Cash {
            return Err(AssetError::CashAssetNotEditable);
        }
        Self::validate(&name, risk_level, &currency, &reference, exchange.as_ref())?;
        let reference = reference.trim().to_uppercase();
        let isin = normalize_optional_isin(isin)?;
        Self::ensure_kind_allows(kind, &class, isin.as_deref(), exchange.as_ref())?;
        Ok(Self {
            id: self.id,
            kind,
            name,
            class,
            category,
            currency,
            risk_level,
            reference,
            isin,
            is_archived: self.is_archived,
            exchange,
            price_refresh_blocked: self.price_refresh_blocked,
            interest_bearing,
        })
    }

    /// Aggregate root method: archives this asset (R6 — reversible).
    /// Enforces the system-asset invariant (CSH-016).
    pub fn archive(self) -> Result<Self, AssetError> {
        self.ensure_user_managed()?;
        Ok(Self {
            is_archived: true,
            ..self
        })
    }

    /// Aggregate root method: unarchives this asset (R18). Enforces the
    /// system-asset invariant (CSH-016).
    pub fn unarchive(self) -> Result<Self, AssetError> {
        self.ensure_user_managed()?;
        Ok(Self {
            is_archived: false,
            ..self
        })
    }

    /// Aggregate root method: blocks automated price fetches for this asset
    /// (MKT-150 / MKT-151, ADR-014 — the lock). Enforces the system-asset
    /// invariant (CSH-016 / MKT-154). Idempotent.
    pub fn block_price_refresh(self) -> Result<Self, AssetError> {
        self.ensure_user_managed()?;
        Ok(Self {
            price_refresh_blocked: true,
            ..self
        })
    }

    /// Aggregate root method: re-allows automated price fetches for this asset
    /// (MKT-156). Enforces the system-asset invariant (CSH-016 / MKT-154).
    /// Idempotent.
    pub fn unblock_price_refresh(self) -> Result<Self, AssetError> {
        self.ensure_user_managed()?;
        Ok(Self {
            price_refresh_blocked: false,
            ..self
        })
    }
}

/// Runs `validate_isin` on `Some(raw)` and returns the normalized form, or
/// passes `None` through. The sub-variants of `IsinFormatError` collapse to
/// the single domain code `InvalidIsinFormat` (per `isin.rs` doc — the wire
/// does not need sub-variant granularity); the sub-variant is preserved
/// server-side via `tracing::debug!` for diagnostics.
fn normalize_optional_isin(isin: Option<String>) -> StdResult<Option<String>, AssetError> {
    match isin {
        Some(raw) => validate_isin(&raw).map(Some).map_err(|err| {
            tracing::debug!(
                target: crate::core::logger::BACKEND,
                raw = %raw,
                err = ?err,
                "ISIN validation failed; collapsing to InvalidIsinFormat",
            );
            AssetError::InvalidIsinFormat
        }),
        None => Ok(None),
    }
}

/// Interface for asset persistence.
#[cfg_attr(test, mockall::automock)]
#[async_trait]
pub trait AssetRepository: Send + Sync {
    /// Fetches all active (non-archived) assets.
    async fn get_all(&self) -> Result<Vec<Asset>>;
    /// Fetches all assets including archived ones.
    async fn get_all_including_archived(&self) -> Result<Vec<Asset>>;
    /// Fetches an asset by its ID.
    async fn get_by_id(&self, id: &str) -> Result<Option<Asset>>;
    /// Persists a new asset.
    async fn create(&self, asset: Asset) -> Result<Asset>;
    /// `get_by_id` inside `unit`, seeing what it wrote (ADR-006).
    async fn get_by_id_in(&self, unit: &mut UnitOfWork, id: &str) -> Result<Option<Asset>>;
    /// `create` inside `unit`, committed with it (ADR-006).
    async fn create_in(&self, unit: &mut UnitOfWork, asset: Asset) -> Result<Asset>;
    /// Updates an existing asset.
    async fn update(&self, asset: Asset) -> Result<Asset>;
    /// Soft-deletes an asset.
    async fn delete(&self, id: &str) -> Result<()>;
    /// Archives an asset (reversible).
    async fn archive(&self, id: &str) -> Result<()>;
    /// Unarchives an asset.
    async fn unarchive(&self, id: &str) -> Result<()>;
    /// Sets the price-refresh lock on an asset (MKT-150).
    async fn block_price_refresh(&self, id: &str) -> Result<()>;
    /// Clears the price-refresh lock on an asset (MKT-150).
    async fn unblock_price_refresh(&self, id: &str) -> Result<()>;
}

#[cfg(test)]
#[path = "asset_default_risk_tests.rs"]
mod default_risk_tests;

#[cfg(test)]
#[path = "asset_kind_tests.rs"]
mod kind_tests;

#[cfg(test)]
#[path = "asset_form_tests.rs"]
mod form_tests;

#[cfg(test)]
#[path = "asset_aggregate_tests.rs"]
mod aggregate_tests;

#[cfg(test)]
#[path = "asset_isin_tests.rs"]
mod isin_tests;

#[cfg(test)]
#[path = "asset_exchange_tests.rs"]
mod exchange_tests;
