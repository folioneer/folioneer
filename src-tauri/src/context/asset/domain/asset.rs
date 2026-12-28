use super::asset_kind::{AssetClass, AssetKind};
use super::asset_validation::{
    class_problem, exchange_problem, isin_problem, AssetEdit, AssetInvalidReason,
};
use super::exchange::Exchange;
use crate::context::asset::error::AssetError;
use crate::shared::infrastructure::uow::UnitOfWork;
use anyhow::Result;
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::result::Result as StdResult;
use uuid::Uuid;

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
        currency: String,
        risk_level: u8,
        reference: String,
        isin: Option<String>,
        exchange: Option<Exchange>,
        interest_bearing: bool,
    ) -> StdResult<Self, AssetError> {
        let id = Uuid::new_v4().to_string();
        Self::with_id(
            id,
            kind,
            name,
            class,
            currency,
            risk_level,
            reference,
            isin,
            false,
            exchange,
            false,
            interest_bearing,
        )
    }

    /// Reconstructs an Asset with a known ID (used for updates).
    #[allow(clippy::too_many_arguments)]
    pub fn with_id(
        asset_id: String,
        kind: AssetKind,
        name: String,
        class: AssetClass,
        currency: String,
        risk_level: u8,
        reference: String,
        isin: Option<String>,
        is_archived: bool,
        exchange: Option<Exchange>,
        price_refresh_blocked: bool,
        interest_bearing: bool,
    ) -> StdResult<Self, AssetError> {
        let given = AssetEdit {
            kind,
            name,
            class,
            currency,
            risk_level,
            reference,
            isin,
            exchange,
            interest_bearing,
        };
        Self::of(asset_id, given, is_archived, price_refresh_blocked)
    }

    /// The asset `given` describes, once every field of it is right (AST-043).
    fn of(
        id: String,
        given: AssetEdit,
        is_archived: bool,
        price_refresh_blocked: bool,
    ) -> StdResult<Self, AssetError> {
        let AssetEdit {
            kind,
            name,
            class,
            currency,
            risk_level,
            reference,
            isin,
            exchange,
            interest_bearing,
        } = given.checked()?;
        Ok(Self {
            id,
            kind,
            name,
            class,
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

    /// AST-031 — the rule of its kind this asset breaks, if any: one that existed before
    /// kinds may break one, and is left as it is for the user to settle (AST-035).
    pub fn kind_problem(&self) -> Option<KindProblem> {
        if class_problem(self.kind, &self.class).is_some() {
            return Some(KindProblem::ClassNotAllowed);
        }
        match isin_problem(self.kind, self.isin.is_some()) {
            Some(AssetInvalidReason::IsinRequired) => Some(KindProblem::IsinRequired),
            Some(_) => Some(KindProblem::IsinNotAllowed),
            None => exchange_problem(self.kind, self.exchange.is_some())
                .map(|_| KindProblem::ExchangeNotAllowed),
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

    /// Restores an Asset from storage (no validation — already validated at write time).
    #[allow(clippy::too_many_arguments)]
    pub fn restore(
        asset_id: String,
        kind: AssetKind,
        name: String,
        class: AssetClass,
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

    /// Returns true if this is the system Cash Asset (CSH-016).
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

    /// AST-042 — an asset that has a transaction keeps its currency. Asked before the edit
    /// itself: the refusals of a Cash Asset (CSH-016) and of an archived asset (AST-006)
    /// come first, every other after.
    pub(crate) fn ensure_keeps_currency(
        &self,
        currency: &str,
        has_transaction: bool,
    ) -> Result<(), AssetError> {
        self.ensure_user_managed()?;
        self.ensure_not_archived()?;
        if has_transaction && currency != self.currency {
            return Err(AssetError::CurrencyNotEditable);
        }
        Ok(())
    }

    /// Aggregate root method: applies an edit to this asset. Enforces the
    /// system-asset (CSH-016) and not-archived (R6) invariants on the loaded
    /// state, refuses an edit into the application's cash (AST-031), then
    /// validates the proposed input. Returns the updated `Asset`
    /// for the caller to persist.
    pub fn update_from(self, edit: AssetEdit) -> Result<Self, AssetError> {
        self.ensure_user_managed()?;
        self.ensure_not_archived()?;
        if edit.kind == AssetKind::Cash || edit.class == AssetClass::Cash {
            return Err(AssetError::CashAssetNotEditable);
        }
        Self::of(self.id, edit, self.is_archived, self.price_refresh_blocked)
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
#[path = "asset_rules_of_kind_tests.rs"]
mod rules_of_kind_tests;

#[cfg(test)]
#[path = "asset_aggregate_tests.rs"]
mod aggregate_tests;

#[cfg(test)]
#[path = "asset_isin_tests.rs"]
mod isin_tests;

#[cfg(test)]
#[path = "asset_exchange_tests.rs"]
mod exchange_tests;
