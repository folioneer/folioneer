use super::domain::{
    proposed_reference, Asset, AssetCategory, AssetCategoryRepository, AssetClass, AssetKind,
    AssetListings, AssetPrice, AssetPriceRepository, AssetPriceSource, AssetRepository,
    AssetToSettle, DatedClose, DatedSplitFactor, KindProblem, OtherListing,
    PriceHistoryBackfillOutcome, ReportedSplit, SYSTEM_CATEGORY_ID,
};
use super::error::AssetError;
use crate::shared::domain::name::same_name;
use crate::shared::infrastructure::uow::UnitOfWork;
use crate::{
    context::asset::{AddedAsset, CreateAssetDTO, NamedAsset, UpdateAssetDTO},
    core::{Event, SideEffectEventBus, BACKEND},
};
use anyhow::Result;
use async_trait::async_trait;
use std::collections::HashSet;
use std::result::Result as StdResult;
use std::sync::Arc;

/// Orchestrates business logic for assets, categories, and market prices.
pub struct AssetService {
    asset_repo: Box<dyn AssetRepository>,
    category_repo: Box<dyn AssetCategoryRepository>,
    price_repo: Box<dyn AssetPriceRepository>,
    event_bus: Option<Arc<SideEffectEventBus>>,
}

impl AssetService {
    /// Creates a new AssetService.
    pub fn new(
        asset_repo: Box<dyn AssetRepository>,
        category_repo: Box<dyn AssetCategoryRepository>,
        price_repo: Box<dyn AssetPriceRepository>,
    ) -> Self {
        Self {
            asset_repo,
            category_repo,
            price_repo,
            event_bus: None,
        }
    }

    /// Attaches an event bus for side-effect notifications.
    pub fn with_event_bus(mut self, bus: Arc<SideEffectEventBus>) -> Self {
        self.event_bus = Some(bus);
        self
    }

    // --- Asset Methods ---

    /// Retrieves all active (non-archived) assets.
    ///
    /// Read-only — only infrastructure failures can fire here, so the surface
    /// is the narrow `AssetError` (only `DatabaseError` reachable).
    pub async fn get_all_assets(&self) -> StdResult<Vec<Asset>, AssetError> {
        self.asset_repo.get_all().await.map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "get_all_assets: repository failure");
            AssetError::DatabaseError
        })
    }

    /// TRX-064 — every asset a purchase or a sale can be recorded on: all but the Cash
    /// Assets, archived ones included (a purchase leaves them archived, TRX-028).
    pub async fn get_non_cash_assets(&self) -> StdResult<Vec<Asset>, AssetError> {
        let assets = self.get_all_assets_with_archived().await?;
        Ok(assets
            .into_iter()
            .filter(|asset| !asset.is_cash())
            .collect())
    }

    /// CLI-019 — the assets a purchase or a sale can be recorded on (TRX-064), ordered by
    /// name with case ignored; archived ones only when asked.
    pub async fn get_non_cash_assets_by_name(
        &self,
        include_archived: bool,
    ) -> StdResult<Vec<Asset>, AssetError> {
        let mut assets = self.get_non_cash_assets().await?;
        assets.retain(|asset| include_archived || !asset.is_archived);
        assets.sort_by_cached_key(|asset| asset.name.to_lowercase());
        Ok(assets)
    }

    /// Retrieves all assets including archived ones.
    pub async fn get_all_assets_with_archived(&self) -> StdResult<Vec<Asset>, AssetError> {
        self.asset_repo
            .get_all_including_archived()
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "get_all_assets_with_archived: repository failure");
                AssetError::DatabaseError
            })
    }

    /// Retrieves a single asset by ID.
    pub async fn get_asset_by_id(&self, asset_id: &str) -> StdResult<Option<Asset>, AssetError> {
        self.asset_repo.get_by_id(asset_id).await.map_err(|e| {
            tracing::error!(target: BACKEND, asset_id = %asset_id, err = ?e, "get_asset_by_id: repository failure");
            AssetError::DatabaseError
        })
    }

    /// Idempotently seeds the system Cash Asset for `currency` and the system
    /// Cash category that hosts it (CSH-010, CSH-011, CSH-017). Safe to call from every
    /// cash-affecting use case — returns the existing asset on subsequent calls.
    ///
    /// Asset id format: `system-cash-{ccy_lower}`. Category id: `system-cash-category`.
    /// Both constants and the id format live in `core::cash` so the account context
    /// can use the same format without crossing a context boundary (B13).
    pub async fn seed_cash_asset(&self, currency: &str) -> Result<Asset> {
        let asset_id = crate::core::cash::system_cash_asset_id(currency);

        if let Some(existing) = self.asset_repo.get_by_id(&asset_id).await? {
            return Ok(existing);
        }

        let category = match self
            .category_repo
            .get_by_id(crate::core::cash::SYSTEM_CASH_CATEGORY_ID)
            .await?
        {
            Some(c) => c,
            None => self.category_repo.create(cash_category()?).await?,
        };

        let asset = self
            .asset_repo
            .create(cash_asset(currency, category)?)
            .await?;
        tracing::info!(target: BACKEND, asset_id = %asset.id, currency = %currency, "Seeded Cash Asset");

        if let Some(bus) = &self.event_bus {
            bus.publish(Event::AssetUpdated);
        }

        Ok(asset)
    }

    /// `seed_cash_asset` inside `unit` (ADR-006, ACC-025): nothing is published — the caller
    /// commits, then calls `notify_asset_updated` when this returns `true`, a Cash Asset
    /// having been created.
    pub async fn seed_cash_asset_in(&self, unit: &mut UnitOfWork, currency: &str) -> Result<bool> {
        let asset_id = crate::core::cash::system_cash_asset_id(currency);
        if self
            .asset_repo
            .get_by_id_in(unit, &asset_id)
            .await?
            .is_some()
        {
            return Ok(false);
        }
        let category = match self
            .category_repo
            .get_by_id_in(unit, crate::core::cash::SYSTEM_CASH_CATEGORY_ID)
            .await?
        {
            Some(c) => c,
            None => self.category_repo.create_in(unit, cash_category()?).await?,
        };
        let asset = self
            .asset_repo
            .create_in(unit, cash_asset(currency, category)?)
            .await?;
        tracing::info!(target: BACKEND, asset_id = %asset.id, currency = %currency, "Seeded Cash Asset");
        Ok(true)
    }

    /// Publishes `AssetUpdated` for writes a unit of work committed (ADR-006).
    pub fn notify_asset_updated(&self) {
        if let Some(bus) = &self.event_bus {
            bus.publish(Event::AssetUpdated);
        }
    }

    /// Creates a new asset and publishes an AssetUpdated event.
    pub async fn create_asset(&self, dto: CreateAssetDTO) -> StdResult<Asset, AssetError> {
        // CSH-015 — a Cash Asset is seeded by the application, never created by a user.
        if !AssetClass::user_addable().contains(&dto.class) {
            return Err(AssetError::CashAssetNotEditable);
        }
        let category = find_category_for_asset_crud(&*self.category_repo, &dto.category_id).await?;

        // AST-034 — a kind left out is the one the asset's class and ISIN make it.
        let kind = dto
            .kind
            .unwrap_or_else(|| AssetKind::of(&dto.class, dto.isin.as_deref()));
        let asset = Asset::new(
            kind,
            dto.name,
            dto.class,
            category,
            dto.currency,
            dto.risk_level,
            dto.reference,
            dto.isin,
            dto.exchange,
            dto.interest_bearing,
        )?;
        self.ensure_no_same_asset(&asset).await?;

        let asset = self.asset_repo.create(asset).await.map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "create_asset: repository failure");
            AssetError::DatabaseError
        })?;
        tracing::info!(target: BACKEND, asset_id = %asset.id, name = %asset.name, "Asset created");

        if let Some(bus) = &self.event_bus {
            bus.publish(Event::AssetUpdated);
        }

        Ok(asset)
    }

    /// CLI-026 — adds an asset described by name, through the rules of the window's form
    /// and no other. A reference another asset has, archived or not, without the two being
    /// the same asset (AST-032), is allowed and reported. The risk level left out is the
    /// class's default, the category left out the system one; a category is found by its
    /// name, an exchange by its code (AST-001).
    pub async fn add_named_asset(&self, named: NamedAsset) -> StdResult<AddedAsset, AssetError> {
        let reference = named.reference.trim().to_lowercase();
        let reference_shared = self
            .get_all_assets_with_archived()
            .await?
            .iter()
            .any(|asset| asset.reference.trim().to_lowercase() == reference);
        let category_id = match &named.category_name {
            None => SYSTEM_CATEGORY_ID.to_string(),
            Some(category_name) => self
                .category_repo
                .find_by_name(category_name.trim())
                .await
                .map_err(|e| {
                    tracing::error!(target: BACKEND, err = ?e, "add_named_asset: category lookup failure");
                    AssetError::DatabaseError
                })?
                .ok_or_else(|| AssetError::CategoryNameNotFound {
                    name: category_name.trim().to_string(),
                })?
                .id,
        };
        let exchange = match named.exchange_code {
            None => None,
            Some(code) => {
                let code = code.trim().to_uppercase();
                Some(
                    super::domain::exchange::lookup(&code).ok_or(AssetError::InvalidExchange {
                        exchange_code: code,
                    })?,
                )
            }
        };
        let asset = self
            .create_asset(CreateAssetDTO {
                kind: named.kind,
                name: named.name,
                reference: named.reference,
                isin: named.isin,
                risk_level: named
                    .risk_level
                    .unwrap_or_else(|| named.class.default_risk()),
                class: named.class,
                currency: named.currency,
                category_id,
                exchange,
                interest_bearing: named.interest_bearing,
            })
            .await?;
        Ok(AddedAsset {
            asset,
            reference_shared,
        })
    }

    /// AST-032 — refuses an asset that is the same as another, archived or not, naming the
    /// one that exists.
    async fn ensure_no_same_asset(&self, asset: &Asset) -> StdResult<(), AssetError> {
        let existing = self.get_all_assets_with_archived().await?;
        match existing.iter().find(|other| asset.is_same_as(other)) {
            Some(same) => Err(AssetError::AssetAlreadyExists {
                existing_id: same.id.clone(),
                existing_name: same.name.clone(),
            }),
            None => Ok(()),
        }
    }

    /// AST-038 — the reference proposed for a custom asset named `name`.
    pub fn propose_reference(&self, name: &str) -> String {
        proposed_reference(name)
    }

    /// AST-039 — every listed asset another active asset is a listing of the same instrument
    /// as, archived ones included, with those other listings by exchange label then
    /// currency; a listing on no exchange comes first.
    pub async fn other_listings(&self) -> StdResult<Vec<AssetListings>, AssetError> {
        let assets = self.get_all_assets_with_archived().await?;
        Ok(assets
            .iter()
            .filter_map(|asset| {
                let mut others: Vec<OtherListing> = assets
                    .iter()
                    .filter(|other| !other.is_archived && asset.is_another_listing_of(other))
                    .map(|other| OtherListing {
                        asset_id: other.id.clone(),
                        reference: other.reference.clone(),
                        exchange: other.exchange.clone(),
                        currency: other.currency.clone(),
                    })
                    .collect();
                others.sort_by(|a, b| {
                    let label = |listing: &'_ OtherListing| -> Option<String> {
                        listing
                            .exchange
                            .as_ref()
                            .map(|exchange| exchange.label.clone())
                    };
                    label(a)
                        .cmp(&label(b))
                        .then_with(|| a.currency.cmp(&b.currency))
                });
                (!others.is_empty()).then(|| AssetListings {
                    asset_id: asset.id.clone(),
                    others,
                })
            })
            .collect())
    }

    /// AST-035 — the assets the rules of their kind would refuse today, archived or not,
    /// each with the first rule it breaks: what its kind forbids (AST-031), or being the
    /// same as another (AST-032). They are left as they are, for the user to settle.
    pub async fn assets_to_settle(&self) -> StdResult<Vec<AssetToSettle>, AssetError> {
        let assets = self.get_all_assets_with_archived().await?;
        Ok(assets
            .iter()
            .filter_map(|asset| {
                let problem = asset.kind_problem().or_else(|| {
                    assets
                        .iter()
                        .find(|other| asset.is_same_as(other))
                        .map(|same| KindProblem::SameAsAnother {
                            other_id: same.id.clone(),
                            other_name: same.name.clone(),
                        })
                })?;
                Some(AssetToSettle {
                    asset: asset.clone(),
                    problem,
                })
            })
            .collect())
    }

    /// Updates an existing asset. Rejects if the asset is the system Cash Asset
    /// (CSH-016) or archived (R6) — both invariants are enforced inside
    /// `Asset::update_from` on the loaded aggregate (single source of truth).
    pub async fn update_asset(&self, dto: UpdateAssetDTO) -> StdResult<Asset, AssetError> {
        let existing = load_asset_for_crud(&*self.asset_repo, &dto.asset_id).await?;
        let category = find_category_for_asset_crud(&*self.category_repo, &dto.category_id).await?;

        let kind = dto.kind.unwrap_or(existing.kind);
        let asset = existing.update_from(
            kind,
            dto.name,
            dto.class,
            category,
            dto.currency,
            dto.risk_level,
            dto.reference,
            dto.isin,
            dto.exchange,
            dto.interest_bearing,
        )?;
        self.ensure_no_same_asset(&asset).await?;

        let asset = self.asset_repo.update(asset).await.map_err(|e| {
            tracing::error!(target: BACKEND, asset_id = %dto.asset_id, err = ?e, "update_asset: repository failure");
            AssetError::DatabaseError
        })?;
        tracing::info!(target: BACKEND, asset_id = %asset.id, name = %asset.name, "Asset updated");

        if let Some(bus) = &self.event_bus {
            bus.publish(Event::AssetUpdated);
        }

        Ok(asset)
    }

    /// Archives an asset (reversible — R6). The system-asset invariant
    /// (CSH-016) is enforced inside `Asset::archive`.
    pub async fn archive_asset(&self, asset_id: &str) -> StdResult<(), AssetError> {
        let existing = load_asset_for_crud(&*self.asset_repo, asset_id).await?;
        // Aggregate enforces the invariant; the returned mutated Asset is
        // intentionally discarded — the column-update fast path
        // `repo.archive(id)` handles persistence.
        existing.archive()?;
        self.asset_repo.archive(asset_id).await.map_err(|e| {
            tracing::error!(target: BACKEND, asset_id = %asset_id, err = ?e, "archive_asset: repository failure");
            AssetError::DatabaseError
        })?;
        tracing::info!(target: BACKEND, asset_id = %asset_id, "Asset archived");
        if let Some(bus) = &self.event_bus {
            bus.publish(Event::AssetUpdated);
        }
        Ok(())
    }

    /// Unarchives an asset (R18). The system-asset invariant (CSH-016) is
    /// enforced inside `Asset::unarchive`.
    pub async fn unarchive_asset(&self, asset_id: &str) -> StdResult<(), AssetError> {
        let existing = load_asset_for_crud(&*self.asset_repo, asset_id).await?;
        // See `archive_asset` for the rationale on discarding the returned aggregate.
        existing.unarchive()?;
        self.asset_repo.unarchive(asset_id).await.map_err(|e| {
            tracing::error!(target: BACKEND, asset_id = %asset_id, err = ?e, "unarchive_asset: repository failure");
            AssetError::DatabaseError
        })?;
        tracing::info!(target: BACKEND, asset_id = %asset_id, "Asset unarchived");
        if let Some(bus) = &self.event_bus {
            bus.publish(Event::AssetUpdated);
        }
        Ok(())
    }

    /// Blocks automated price fetches for an asset (the lock — MKT-150/156,
    /// ADR-014). The system-asset invariant (CSH-016 / MKT-154) is enforced
    /// inside `Asset::block_price_refresh`.
    pub async fn block_price_refresh(&self, asset_id: &str) -> StdResult<(), AssetError> {
        let existing = load_asset_for_crud(&*self.asset_repo, asset_id).await?;
        // See `archive_asset` for the rationale on discarding the returned aggregate.
        existing.block_price_refresh()?;
        self.asset_repo.block_price_refresh(asset_id).await.map_err(|e| {
            tracing::error!(target: BACKEND, asset_id = %asset_id, err = ?e, "block_price_refresh: repository failure");
            AssetError::DatabaseError
        })?;
        tracing::info!(target: BACKEND, asset_id = %asset_id, "Asset price refresh blocked");
        if let Some(bus) = &self.event_bus {
            bus.publish(Event::AssetUpdated);
        }
        Ok(())
    }

    /// Re-allows automated price fetches for an asset (MKT-156). The
    /// system-asset invariant (CSH-016 / MKT-154) is enforced inside
    /// `Asset::unblock_price_refresh`.
    pub async fn unblock_price_refresh(&self, asset_id: &str) -> StdResult<(), AssetError> {
        let existing = load_asset_for_crud(&*self.asset_repo, asset_id).await?;
        // See `archive_asset` for the rationale on discarding the returned aggregate.
        existing.unblock_price_refresh()?;
        self.asset_repo.unblock_price_refresh(asset_id).await.map_err(|e| {
            tracing::error!(target: BACKEND, asset_id = %asset_id, err = ?e, "unblock_price_refresh: repository failure");
            AssetError::DatabaseError
        })?;
        tracing::info!(target: BACKEND, asset_id = %asset_id, "Asset price refresh unblocked");
        if let Some(bus) = &self.event_bus {
            bus.publish(Event::AssetUpdated);
        }
        Ok(())
    }

    /// Soft-deletes an asset and publishes an AssetUpdated event. The
    /// system-asset invariant (CSH-016) is enforced inside
    /// `Asset::ensure_user_managed` on the loaded aggregate.
    pub async fn delete_asset(&self, asset_id: &str) -> StdResult<(), AssetError> {
        let existing = load_asset_for_crud(&*self.asset_repo, asset_id).await?;
        existing.ensure_user_managed()?;
        self.asset_repo.delete(asset_id).await.map_err(|e| {
            tracing::error!(target: BACKEND, asset_id = %asset_id, err = ?e, "delete_asset: repository failure");
            AssetError::DatabaseError
        })?;
        tracing::info!(target: BACKEND, asset_id = %asset_id, "Asset deleted");
        if let Some(bus) = &self.event_bus {
            bus.publish(Event::AssetUpdated);
        }
        Ok(())
    }

    // --- Category Methods ---

    /// Retrieves all non-deleted categories.
    ///
    /// Read-only — the only failure mode is a repository error, surfaced as
    /// `AssetError::DatabaseError` (typed, payload-free per the
    /// gold infra-translation rule). The full diagnostic stays in
    /// `tracing::error!` server-side.
    pub async fn get_all_categories(&self) -> StdResult<Vec<AssetCategory>, AssetError> {
        self.category_repo.get_all().await.map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "get_all_categories: repository failure");
            AssetError::DatabaseError
        })
    }

    /// Retrieves a category by ID, or `None` when no row matches.
    pub async fn get_category_by_id(&self, id: &str) -> Result<Option<AssetCategory>> {
        self.category_repo.get_by_id(id).await
    }

    /// Creates a category and publishes a CategoryUpdated event.
    pub async fn create_category(&self, label: &str) -> StdResult<AssetCategory, AssetError> {
        if find_category_by_name(&*self.category_repo, label)
            .await?
            .is_some()
        {
            return Err(AssetError::DuplicateName);
        }
        let category = AssetCategory::new(label.to_string())?;
        let category = self.category_repo.create(category).await.map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "create_category: repository failure");
            AssetError::DatabaseError
        })?;
        if let Some(bus) = &self.event_bus {
            bus.publish(Event::CategoryUpdated);
        }
        Ok(category)
    }

    /// Updates a category and publishes a CategoryUpdated event. The
    /// system-category invariant (`SystemReadonly`) is enforced inside
    /// `AssetCategory::update_from` on the loaded aggregate (single source of
    /// truth). `update_from` runs before the uniqueness query so SystemReadonly
    /// takes precedence over DuplicateName when both would apply.
    pub async fn update_category(
        &self,
        id: &str,
        label: &str,
    ) -> StdResult<AssetCategory, AssetError> {
        let existing = load_category_for_crud(&*self.category_repo, id).await?;
        // CAT-001 — a rename into another category's label is rejected. No rule: a stored label
        // that already clashes is accepted unchanged.
        let label_changes = !same_name(&existing.name, label);
        let candidate = existing.update_from(label.to_string())?;
        if label_changes {
            if let Some(other) =
                find_category_by_name(&*self.category_repo, &candidate.name).await?
            {
                if other.id != id {
                    return Err(AssetError::DuplicateName);
                }
            }
        }
        let category = self.category_repo.update(candidate).await.map_err(|e| {
            tracing::error!(target: BACKEND, category_id = %id, err = ?e, "update_category: repository failure");
            AssetError::DatabaseError
        })?;
        if let Some(bus) = &self.event_bus {
            bus.publish(Event::CategoryUpdated);
        }
        Ok(category)
    }

    /// Reassigns assets to default category, then deletes the category. The
    /// system-category invariant (`SystemProtected`) is enforced inside
    /// `AssetCategory::ensure_deletable` on the loaded aggregate.
    pub async fn delete_category(&self, category_id: &str) -> StdResult<(), AssetError> {
        let existing = load_category_for_crud(&*self.category_repo, category_id).await?;
        existing.ensure_deletable()?;
        self.category_repo
            .reassign_assets_and_delete(category_id, SYSTEM_CATEGORY_ID)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, category_id = %category_id, err = ?e, "delete_category: repository failure");
                AssetError::DatabaseError
            })?;
        if let Some(bus) = &self.event_bus {
            bus.publish(Event::CategoryUpdated);
        }
        Ok(())
    }

    // --- AssetPrice Methods ---

    /// Converts a decimal f64 price to i64 micro-units at the IPC boundary (ADR-001 / MKT-024).
    /// Caller must have already checked `price_f64.is_finite()`.
    fn f64_to_micros(price_f64: f64) -> i64 {
        (price_f64 * 1_000_000.0).round() as i64
    }

    /// Records (or overwrites) a market price for an asset on a given date (MKT-025).
    /// Validates asset exists (MKT-043), is not archived (AST-006), price > 0 (MKT-021),
    /// date not in future (MKT-022). Publishes AssetPriceUpdated on success (MKT-026).
    pub async fn record_asset_price(
        &self,
        asset_id: &str,
        date: &str,
        price_f64: f64,
    ) -> StdResult<(), AssetError> {
        // MKT-043 + AST-006 — reject unknown or archived asset
        ensure_asset_writable_for_price(&*self.asset_repo, asset_id).await?;
        // MKT-024 — convert f64 decimal to i64 micros at the IPC boundary
        if !price_f64.is_finite() {
            return Err(AssetError::NonFinite);
        }
        let price_micros = Self::f64_to_micros(price_f64);
        // MKT-101 — user-driven write stamps source = Manual
        self.write_price(asset_id, date, price_micros, AssetPriceSource::Manual)
            .await
            .map(|_| ())
    }

    /// Records (or overwrites) a price given in micro-units, as the owner's own (MKT-101):
    /// the command line reads its figure as a decimal, never as a float (CLI-029).
    pub async fn record_asset_price_in_micros(
        &self,
        asset_id: &str,
        date: &str,
        price_micros: i64,
    ) -> StdResult<AssetPrice, AssetError> {
        ensure_asset_writable_for_price(&*self.asset_repo, asset_id).await?;
        self.write_price(asset_id, date, price_micros, AssetPriceSource::Manual)
            .await
    }

    /// MKT-103 — records (or overwrites) a price an agent gave, with the source `Agent`:
    /// the latest write wins, as for every price (MKT-025).
    pub async fn record_asset_price_by_agent(
        &self,
        asset_id: &str,
        date: &str,
        price_micros: i64,
    ) -> StdResult<AssetPrice, AssetError> {
        ensure_asset_writable_for_price(&*self.asset_repo, asset_id).await?;
        self.write_price(asset_id, date, price_micros, AssetPriceSource::Agent)
            .await
    }

    /// AGT-072 — the price an agent would record for `asset_id` at `date`, checked as
    /// `record_asset_price_by_agent` checks it, and the price already at that date it would
    /// replace (MKT-103); nothing written.
    pub async fn preview_price_by_agent(
        &self,
        asset_id: &str,
        date: &str,
        price_micros: i64,
    ) -> StdResult<(AssetPrice, Option<AssetPrice>), AssetError> {
        ensure_asset_writable_for_price(&*self.asset_repo, asset_id).await?;
        let price = AssetPrice::new(
            asset_id.to_string(),
            date.to_string(),
            price_micros,
            AssetPriceSource::Agent,
        )?;
        let replaced = self
            .get_asset_prices(asset_id)
            .await?
            .into_iter()
            .find(|stored| stored.date == price.date);
        Ok((price, replaced))
    }

    /// MKT-021, MKT-022, MKT-025 — validates a price through the entity's factory and
    /// upserts it.
    async fn write_price(
        &self,
        asset_id: &str,
        date: &str,
        price_micros: i64,
        source: AssetPriceSource,
    ) -> StdResult<AssetPrice, AssetError> {
        let price = AssetPrice::new(asset_id.to_string(), date.to_string(), price_micros, source)?;
        self.price_repo.upsert(price.clone()).await.map_err(|e| {
            tracing::error!(target: BACKEND, asset_id = %asset_id, date = %date, source = %price.source, err = ?e, "asset price: upsert failure");
            AssetError::DatabaseError
        })?;
        tracing::info!(target: BACKEND, asset_id = %asset_id, date = %date, source = %price.source, "Asset price recorded");
        // MKT-026 — publish bare signal event
        if let Some(bus) = &self.event_bus {
            bus.publish(Event::AssetPriceUpdated);
        }
        Ok(price)
    }

    /// Returns the most recently dated market price for the given asset, or None (MKT-031).
    /// No asset-existence check: MKT-031 is a read-only display fallback; an unknown asset
    /// simply returns None, which is indistinguishable from "no price recorded yet".
    pub async fn get_latest_price(&self, asset_id: &str) -> Result<Option<AssetPrice>> {
        self.price_repo.get_latest(asset_id).await
    }

    /// Returns all recorded market prices for the given asset, sorted date descending (MKT-072).
    /// Rejects with `AssetError::AssetNotFound` if the asset does not exist.
    pub async fn get_asset_prices(&self, asset_id: &str) -> StdResult<Vec<AssetPrice>, AssetError> {
        ensure_asset_exists_for_price(&*self.asset_repo, asset_id).await?;
        self.price_repo
            .get_all_for_asset(asset_id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, asset_id = %asset_id, err = ?e, "get_asset_prices: repository failure");
                AssetError::DatabaseError
            })
    }

    /// MKT-104 — the price the asset has on `date`, or the closest earlier one; `None` when
    /// it has no price up to that date. An archived asset is read like any other.
    pub async fn price_as_of(
        &self,
        asset_id: &str,
        date: &str,
    ) -> StdResult<Option<AssetPrice>, AssetError> {
        Ok(self
            .get_asset_prices(asset_id)
            .await?
            .into_iter()
            .filter(|price| price.date.as_str() <= date)
            .max_by(|a, b| a.date.cmp(&b.date)))
    }

    /// Updates the date and/or price of an existing price record (MKT-083/084).
    /// Same-date: in-place upsert. Different-date: atomic delete-old + upsert-new (MKT-084).
    /// Publishes AssetPriceUpdated on success (MKT-085).
    pub async fn update_asset_price(
        &self,
        asset_id: &str,
        original_date: &str,
        new_date: &str,
        price_f64: f64,
    ) -> StdResult<(), AssetError> {
        // Input validation runs before the DB existence check (fail-fast on bad inputs, MKT-082).
        // MKT-082 — finite check before micro conversion
        if !price_f64.is_finite() {
            return Err(AssetError::NonFinite);
        }
        let price_micros = Self::f64_to_micros(price_f64);
        // MKT-082 — validate via domain factory (NotPositive, DateInFuture, InvalidDateFormat); MKT-101 — user-driven write stamps source = Manual
        let new_price = AssetPrice::new(
            asset_id.to_string(),
            new_date.to_string(),
            price_micros,
            AssetPriceSource::Manual,
        )?;
        // AST-006 — reject mutation on archived asset
        ensure_asset_writable_for_price(&*self.asset_repo, asset_id).await?;
        // MKT-083 — reject if original record absent
        ensure_price_exists_for(&*self.price_repo, asset_id, original_date).await?;
        if original_date == new_date {
            // Same date: in-place upsert is atomic by primary key; replace_atomic not needed.
            self.price_repo.upsert(new_price).await.map_err(|e| {
                tracing::error!(target: BACKEND, asset_id = %asset_id, date = %new_date, err = ?e, "update_asset_price: upsert failure");
                AssetError::DatabaseError
            })?;
        } else {
            self.price_repo
                .replace_atomic(asset_id, original_date, new_price)
                .await
                .map_err(|e| {
                    tracing::error!(target: BACKEND, asset_id = %asset_id, from = %original_date, to = %new_date, err = ?e, "update_asset_price: replace_atomic failure");
                    AssetError::DatabaseError
                })?;
        }
        tracing::info!(target: BACKEND, asset_id = %asset_id, from = %original_date, to = %new_date, "Asset price updated");
        if let Some(bus) = &self.event_bus {
            bus.publish(Event::AssetPriceUpdated);
        }
        Ok(())
    }

    /// Deletes a specific price record by (asset_id, date) (MKT-090).
    /// Returns `AssetError::PriceNotFound` if the record does not exist.
    /// Publishes AssetPriceUpdated on success (MKT-091).
    pub async fn delete_asset_price(
        &self,
        asset_id: &str,
        date: &str,
    ) -> StdResult<(), AssetError> {
        // AST-006 — reject mutation on archived asset
        ensure_asset_writable_for_price(&*self.asset_repo, asset_id).await?;
        ensure_price_exists_for(&*self.price_repo, asset_id, date).await?;
        self.price_repo.delete(asset_id, date).await.map_err(|e| {
            tracing::error!(target: BACKEND, asset_id = %asset_id, date = %date, err = ?e, "delete_asset_price: repository failure");
            AssetError::DatabaseError
        })?;
        tracing::info!(target: BACKEND, asset_id = %asset_id, date = %date, "Asset price deleted");
        if let Some(bus) = &self.event_bus {
            bus.publish(Event::AssetPriceUpdated);
        }
        Ok(())
    }

    /// Publishes AssetPriceUpdated without performing any write.
    /// Called by the record_transaction use case after an atomic DB commit (MKT-057, B8).
    pub fn notify_asset_price_updated(&self) {
        if let Some(bus) = &self.event_bus {
            bus.publish(Event::AssetPriceUpdated);
        }
    }

    /// Upserts a scheduled-fetch daily-close series for `asset_id`: one
    /// per-`(asset, date)` upsert per entry (MKT-025, latest-write-wins per
    /// ADR-012), stamped `source = YahooFinance` (MKT-102, SPF-034). Returns the
    /// count of rows written. `closes` already excludes non-trading days
    /// (SPF-032) — an empty series writes nothing and returns `Ok(0)`. No event
    /// is published — the headless scheduled-fetch path never notifies a
    /// running app (SPF-024).
    pub async fn record_daily_closes(
        &self,
        asset_id: &str,
        closes: Vec<DatedClose>,
    ) -> StdResult<u32, AssetError> {
        let mut written: u32 = 0;
        for close in closes {
            // MKT-021 — a close the factory refuses is skipped, the others kept.
            let record = match AssetPrice::new(
                asset_id.to_string(),
                close.date,
                close.price,
                AssetPriceSource::YahooFinance,
            ) {
                Ok(record) => record,
                Err(refused) => {
                    tracing::warn!(target: BACKEND, asset_id = %asset_id, err = ?refused, "record_daily_closes: a close refused; skipped");
                    continue;
                }
            };
            self.price_repo.upsert(record).await.map_err(|e| {
                tracing::error!(target: BACKEND, asset_id = %asset_id, err = ?e, "record_daily_closes: upsert failure");
                AssetError::DatabaseError
            })?;
            written += 1;
        }
        Ok(written)
    }

    /// Records the closes of a price history backfill on the dates that carry no
    /// price for `asset_id`, leaving every recorded price unchanged whatever its
    /// source (MKT-192), stamped `source = YahooFinance` (MKT-102). Publishes one
    /// `AssetPriceUpdated` when at least one close was written (MKT-194).
    pub async fn record_missing_daily_closes(
        &self,
        asset_id: &str,
        closes: Vec<DatedClose>,
    ) -> StdResult<PriceHistoryBackfillOutcome, AssetError> {
        let recorded = self.price_repo.get_all_for_asset(asset_id).await.map_err(|e| {
            tracing::error!(target: BACKEND, asset_id = %asset_id, err = ?e, "record_missing_daily_closes: price listing failure");
            AssetError::DatabaseError
        })?;
        let mut priced_dates: HashSet<String> =
            recorded.into_iter().map(|price| price.date).collect();
        let mut fill = PriceHistoryBackfillOutcome {
            written: 0,
            already_priced: 0,
        };
        for close in closes {
            if !priced_dates.insert(close.date.clone()) {
                fill.already_priced += 1;
                continue;
            }
            // MKT-021 — a close the factory refuses is skipped, the others kept.
            let record = match AssetPrice::new(
                asset_id.to_string(),
                close.date,
                close.price,
                AssetPriceSource::YahooFinance,
            ) {
                Ok(record) => record,
                Err(refused) => {
                    tracing::warn!(target: BACKEND, asset_id = %asset_id, err = ?refused, "record_missing_daily_closes: a close refused; skipped");
                    continue;
                }
            };
            self.price_repo.upsert(record).await.map_err(|e| {
                tracing::error!(target: BACKEND, asset_id = %asset_id, err = ?e, "record_missing_daily_closes: upsert failure");
                AssetError::DatabaseError
            })?;
            fill.written += 1;
        }
        if let Some(bus) = self.event_bus.as_ref().filter(|_| fill.written > 0) {
            bus.publish(Event::AssetPriceUpdated);
        }
        Ok(fill)
    }

    /// MKT-230 — makes `splits` the reported splits of `asset_id` from `from` on: what the
    /// provider no longer reports in that range is removed, an unchanged split writes
    /// nothing. Publishes one `AssetPriceUpdated` when anything changed.
    pub async fn record_reported_splits(
        &self,
        asset_id: &str,
        from: &str,
        splits: &[DatedSplitFactor],
    ) -> StdResult<(), AssetError> {
        let changed = self
            .price_repo
            .record_reported_splits(asset_id, from, splits)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, asset_id = %asset_id, err = ?e, "record_reported_splits: write failure");
                AssetError::DatabaseError
            })?;
        if let Some(bus) = self.event_bus.as_ref().filter(|_| changed) {
            bus.publish(Event::AssetPriceUpdated);
        }
        Ok(())
    }

    /// MKT-230 — the reported splits of `asset_id`, oldest first.
    pub async fn reported_splits(
        &self,
        asset_id: &str,
    ) -> StdResult<Vec<ReportedSplit>, AssetError> {
        self.price_repo
            .get_reported_splits(asset_id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, asset_id = %asset_id, err = ?e, "reported_splits: read failure");
                AssetError::DatabaseError
            })
    }
}

/// The system Cash category (CSH-017).
fn cash_category() -> Result<AssetCategory> {
    Ok(AssetCategory::with_id(
        crate::core::cash::SYSTEM_CASH_CATEGORY_ID.to_string(),
        crate::core::cash::SYSTEM_CASH_CATEGORY_LABEL.to_string(),
    )?)
}

/// The system Cash Asset of `currency`, in `category` (CSH-010, CSH-011).
fn cash_asset(currency: &str, category: AssetCategory) -> Result<Asset> {
    Ok(Asset::with_id(
        crate::core::cash::system_cash_asset_id(currency),
        AssetKind::Cash,
        format!("Cash {}", currency.to_uppercase()),
        AssetClass::Cash,
        category,
        currency.to_string(),
        1,
        currency.to_uppercase(),
        None,
        false,
        None,
        false,
        false,
    )?)
}

/// Asset application surface consumed by cross-BC use-case orchestrators.
#[cfg_attr(test, mockall::automock)]
#[async_trait]
pub trait AssetServiceContract: Send + Sync {
    /// Every asset a purchase or a sale can be recorded on: all but the Cash Assets (TRX-064).
    async fn get_non_cash_assets(&self) -> StdResult<Vec<Asset>, AssetError>;
    /// The same assets ordered by name, archived ones only when asked (CLI-019).
    async fn get_non_cash_assets_by_name(
        &self,
        include_archived: bool,
    ) -> StdResult<Vec<Asset>, AssetError>;
    /// Adds an asset described by name, its defaults decided here (CLI-026).
    async fn add_named_asset(&self, named: NamedAsset) -> StdResult<AddedAsset, AssetError>;
    /// Retrieves a single asset by ID.
    async fn get_asset_by_id(&self, asset_id: &str) -> StdResult<Option<Asset>, AssetError>;
    /// Idempotently seeds the system Cash Asset for `currency` (CSH-010, CSH-011, CSH-017).
    async fn seed_cash_asset(&self, currency: &str) -> Result<Asset>;
    /// `seed_cash_asset` inside `unit`, nothing published; `true` when it was created (ADR-006).
    async fn seed_cash_asset_in(&self, unit: &mut UnitOfWork, currency: &str) -> Result<bool>;
    /// Publishes `AssetUpdated` for writes a unit of work committed (ADR-006).
    fn notify_asset_updated(&self);
    /// Archives an asset (reversible — R6).
    async fn archive_asset(&self, asset_id: &str) -> StdResult<(), AssetError>;
    /// Soft-deletes an asset and publishes an AssetUpdated event.
    async fn delete_asset(&self, asset_id: &str) -> StdResult<(), AssetError>;
    /// Returns the most recently dated market price for the given asset, or None (MKT-031).
    async fn get_latest_price(&self, asset_id: &str) -> Result<Option<AssetPrice>>;
    /// Returns all recorded market prices for the given asset, sorted date descending (MKT-072).
    async fn get_asset_prices(&self, asset_id: &str) -> StdResult<Vec<AssetPrice>, AssetError>;
    /// See [`AssetService::price_as_of`].
    async fn price_as_of(
        &self,
        asset_id: &str,
        date: &str,
    ) -> StdResult<Option<AssetPrice>, AssetError>;
    /// See [`AssetService::record_asset_price_in_micros`].
    async fn record_asset_price_in_micros(
        &self,
        asset_id: &str,
        date: &str,
        price_micros: i64,
    ) -> StdResult<AssetPrice, AssetError>;
    /// See [`AssetService::preview_price_by_agent`].
    async fn preview_price_by_agent(
        &self,
        asset_id: &str,
        date: &str,
        price_micros: i64,
    ) -> StdResult<(AssetPrice, Option<AssetPrice>), AssetError>;
    /// See [`AssetService::record_asset_price_by_agent`].
    async fn record_asset_price_by_agent(
        &self,
        asset_id: &str,
        date: &str,
        price_micros: i64,
    ) -> StdResult<AssetPrice, AssetError>;
    /// Records a daily-close series for an asset with source=YahooFinance (SPF-034); no event published (SPF-024).
    async fn record_daily_closes(
        &self,
        asset_id: &str,
        closes: Vec<DatedClose>,
    ) -> StdResult<u32, AssetError>;
    /// Records backfill closes on the dates without a price, publishing once (MKT-192/194).
    async fn record_missing_daily_closes(
        &self,
        asset_id: &str,
        closes: Vec<DatedClose>,
    ) -> StdResult<PriceHistoryBackfillOutcome, AssetError>;
    /// Makes `splits` the reported splits of `asset_id` from `from` on (MKT-230).
    async fn record_reported_splits(
        &self,
        asset_id: &str,
        from: &str,
        splits: &[DatedSplitFactor],
    ) -> StdResult<(), AssetError>;
    /// The reported splits of `asset_id`, oldest first (MKT-230).
    async fn reported_splits(&self, asset_id: &str) -> StdResult<Vec<ReportedSplit>, AssetError>;
}

#[async_trait]
impl AssetServiceContract for AssetService {
    async fn get_non_cash_assets(&self) -> StdResult<Vec<Asset>, AssetError> {
        AssetService::get_non_cash_assets(self).await
    }

    async fn get_non_cash_assets_by_name(
        &self,
        include_archived: bool,
    ) -> StdResult<Vec<Asset>, AssetError> {
        AssetService::get_non_cash_assets_by_name(self, include_archived).await
    }

    async fn add_named_asset(&self, named: NamedAsset) -> StdResult<AddedAsset, AssetError> {
        AssetService::add_named_asset(self, named).await
    }

    async fn get_asset_by_id(&self, asset_id: &str) -> StdResult<Option<Asset>, AssetError> {
        AssetService::get_asset_by_id(self, asset_id).await
    }

    async fn seed_cash_asset(&self, currency: &str) -> Result<Asset> {
        AssetService::seed_cash_asset(self, currency).await
    }

    async fn seed_cash_asset_in(&self, unit: &mut UnitOfWork, currency: &str) -> Result<bool> {
        AssetService::seed_cash_asset_in(self, unit, currency).await
    }

    fn notify_asset_updated(&self) {
        AssetService::notify_asset_updated(self)
    }

    async fn archive_asset(&self, asset_id: &str) -> StdResult<(), AssetError> {
        AssetService::archive_asset(self, asset_id).await
    }

    async fn delete_asset(&self, asset_id: &str) -> StdResult<(), AssetError> {
        AssetService::delete_asset(self, asset_id).await
    }

    async fn get_latest_price(&self, asset_id: &str) -> Result<Option<AssetPrice>> {
        AssetService::get_latest_price(self, asset_id).await
    }

    async fn get_asset_prices(&self, asset_id: &str) -> StdResult<Vec<AssetPrice>, AssetError> {
        AssetService::get_asset_prices(self, asset_id).await
    }
    async fn price_as_of(
        &self,
        asset_id: &str,
        date: &str,
    ) -> StdResult<Option<AssetPrice>, AssetError> {
        AssetService::price_as_of(self, asset_id, date).await
    }
    async fn record_asset_price_in_micros(
        &self,
        asset_id: &str,
        date: &str,
        price_micros: i64,
    ) -> StdResult<AssetPrice, AssetError> {
        AssetService::record_asset_price_in_micros(self, asset_id, date, price_micros).await
    }
    async fn preview_price_by_agent(
        &self,
        asset_id: &str,
        date: &str,
        price_micros: i64,
    ) -> StdResult<(AssetPrice, Option<AssetPrice>), AssetError> {
        AssetService::preview_price_by_agent(self, asset_id, date, price_micros).await
    }

    async fn record_asset_price_by_agent(
        &self,
        asset_id: &str,
        date: &str,
        price_micros: i64,
    ) -> StdResult<AssetPrice, AssetError> {
        AssetService::record_asset_price_by_agent(self, asset_id, date, price_micros).await
    }

    async fn record_daily_closes(
        &self,
        asset_id: &str,
        closes: Vec<DatedClose>,
    ) -> StdResult<u32, AssetError> {
        AssetService::record_daily_closes(self, asset_id, closes).await
    }

    async fn record_missing_daily_closes(
        &self,
        asset_id: &str,
        closes: Vec<DatedClose>,
    ) -> StdResult<PriceHistoryBackfillOutcome, AssetError> {
        AssetService::record_missing_daily_closes(self, asset_id, closes).await
    }

    async fn record_reported_splits(
        &self,
        asset_id: &str,
        from: &str,
        splits: &[DatedSplitFactor],
    ) -> StdResult<(), AssetError> {
        AssetService::record_reported_splits(self, asset_id, from, splits).await
    }

    async fn reported_splits(&self, asset_id: &str) -> StdResult<Vec<ReportedSplit>, AssetError> {
        AssetService::reported_splits(self, asset_id).await
    }
}

/// Loads a category by ID for the CRUD family (update / delete). Translates
/// `Ok(None)` into `AssetError::CategoryNotFound { id }` and any
/// repository error into `AssetError::DatabaseError` after
/// preserving the diagnostic chain server-side via `tracing::error!`.
///
/// Parallel to PR 5's `load_account` helper in the account BC. Used by
/// `update_category` and `delete_category`.
async fn load_category_for_crud(
    repo: &dyn AssetCategoryRepository,
    id: &str,
) -> StdResult<AssetCategory, AssetError> {
    match repo.get_by_id(id).await {
        Ok(Some(cat)) => Ok(cat),
        Ok(None) => Err(AssetError::CategoryNotFound { id: id.to_string() }),
        Err(e) => {
            tracing::error!(target: BACKEND, category_id = %id, err = ?e, "load_category_for_crud: repository failure");
            Err(AssetError::DatabaseError)
        }
    }
}

/// CRUD-family parallel to PR 5's `find_account_by_name`. Wraps the
/// `find_by_name` uniqueness pre-check used by `create_category` and
/// `update_category`, translating any repository failure into
/// `AssetError::DatabaseError`.
///
/// Unlike `load_category_for_crud`, `Ok(None)` is the **success** path here
/// (the name is available); the caller decides what to do with `Some(existing)`.
async fn find_category_by_name(
    repo: &dyn AssetCategoryRepository,
    name: &str,
) -> StdResult<Option<AssetCategory>, AssetError> {
    repo.find_by_name(name).await.map_err(|e| {
        tracing::error!(target: BACKEND, name = %name, err = ?e, "find_category_by_name: repository failure");
        AssetError::DatabaseError
    })
}

/// Loads an asset by ID for the CRUD family. Translates `Ok(None)` into
/// `AssetError::AssetNotFound { id }` and any repository error into
/// `AssetError::DatabaseError` after preserving the diagnostic
/// chain via `tracing::error!`.
async fn load_asset_for_crud(
    repo: &dyn AssetRepository,
    asset_id: &str,
) -> StdResult<Asset, AssetError> {
    match repo.get_by_id(asset_id).await {
        Ok(Some(asset)) => Ok(asset),
        Ok(None) => Err(AssetError::AssetNotFound {
            id: asset_id.to_string(),
        }),
        Err(e) => {
            tracing::error!(target: BACKEND, asset_id = %asset_id, err = ?e, "load_asset_for_crud: repository failure");
            Err(AssetError::DatabaseError)
        }
    }
}

/// Cross-aggregate asset-existence check used by read-only price reads
/// (`get_asset_prices`). Translates `Ok(None)` into
/// `AssetError::AssetNotFound { id }` and any repository error into
/// `AssetError::DatabaseError` after preserving the diagnostic chain
/// via `tracing::error!`.
async fn ensure_asset_exists_for_price(
    repo: &dyn AssetRepository,
    asset_id: &str,
) -> StdResult<(), AssetError> {
    match repo.get_by_id(asset_id).await {
        Ok(Some(_)) => Ok(()),
        Ok(None) => Err(AssetError::AssetNotFound {
            id: asset_id.to_string(),
        }),
        Err(e) => {
            tracing::error!(target: BACKEND, asset_id = %asset_id, err = ?e, "ensure_asset_exists_for_price: repository failure");
            Err(AssetError::DatabaseError)
        }
    }
}

/// Cross-aggregate writable-asset check used by mutating price commands
/// (`record_asset_price`, `update_asset_price`, `delete_asset_price`). Adds
/// the AST-006 archive guard on top of the existence check: rejects when the
/// asset is archived with `AssetError::Archived`. Read paths
/// keep using `ensure_asset_exists_for_price` since AST-006 only blocks
/// mutations, not reads.
async fn ensure_asset_writable_for_price(
    repo: &dyn AssetRepository,
    asset_id: &str,
) -> StdResult<(), AssetError> {
    match repo.get_by_id(asset_id).await {
        Ok(Some(asset)) => {
            if asset.is_archived {
                Err(AssetError::Archived)
            } else {
                Ok(())
            }
        }
        Ok(None) => Err(AssetError::AssetNotFound {
            id: asset_id.to_string(),
        }),
        Err(e) => {
            tracing::error!(target: BACKEND, asset_id = %asset_id, err = ?e, "ensure_asset_writable_for_price: repository failure");
            Err(AssetError::DatabaseError)
        }
    }
}

/// Price-row existence check used by `update_asset_price` and
/// `delete_asset_price`. Translates `Ok(None)` into
/// `AssetError::PriceNotFound { asset_id, date }` and any
/// repository error into `AssetError::DatabaseError`.
async fn ensure_price_exists_for(
    repo: &dyn AssetPriceRepository,
    asset_id: &str,
    date: &str,
) -> StdResult<(), AssetError> {
    match repo.get_by_asset_and_date(asset_id, date).await {
        Ok(Some(_)) => Ok(()),
        Ok(None) => Err(AssetError::PriceNotFound {
            asset_id: asset_id.to_string(),
            date: date.to_string(),
        }),
        Err(e) => {
            tracing::error!(target: BACKEND, asset_id = %asset_id, date = %date, err = ?e, "ensure_price_exists_for: repository failure");
            Err(AssetError::DatabaseError)
        }
    }
}

/// Looks up a category for the asset CRUD path (cross-aggregate dependency in
/// `create_asset` / `update_asset`). Translates `Ok(None)` into
/// `AssetError::CategoryNotFound { id }` and any repo error into
/// `AssetError::DatabaseError`.
async fn find_category_for_asset_crud(
    repo: &dyn AssetCategoryRepository,
    category_id: &str,
) -> StdResult<AssetCategory, AssetError> {
    match repo.get_by_id(category_id).await {
        Ok(Some(cat)) => Ok(cat),
        Ok(None) => Err(AssetError::CategoryNotFound {
            id: category_id.to_string(),
        }),
        Err(e) => {
            tracing::error!(target: BACKEND, category_id = %category_id, err = ?e, "find_category_for_asset_crud: repository failure");
            Err(AssetError::DatabaseError)
        }
    }
}

#[cfg(test)]
#[path = "service_tests.rs"]
mod tests;
