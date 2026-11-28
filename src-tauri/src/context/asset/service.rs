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
    shared::domain::{Rank, RecordKind, SyncedRecord},
};
use anyhow::Result;
use async_trait::async_trait;
use sqlx::SqliteConnection;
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

    /// Stamps `rank` on every asset-owned synced row that has never been ranked (CFR-014,
    /// D6), on the first publish's enrolment transaction (SYN-013). Returns how many rows
    /// were stamped.
    pub async fn stamp_sync_rank(
        &self,
        conn: &mut SqliteConnection,
        rank: &Rank,
    ) -> StdResult<u64, AssetError> {
        self.asset_repo
            .stamp_sync_rank(conn, rank)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "stamp_sync_rank: repository failure");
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
        tracing::info!(target: BACKEND, asset_id = %asset.id, name = ?asset.name, "Asset created");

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
        // CFR-035 — the uniqueness rule (CAT-001) binds the label being set: a label that
        // already clashes after a merge is accepted unchanged, a rename into another
        // category's label is rejected.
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
            // MKT-021 / SYN-034 — a close the factory refuses is skipped, the others kept.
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
            // MKT-021 / SYN-034 — a close the factory refuses is skipped, the others kept.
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

    /// Every reported split (MKT-230), by asset then date: the sync snapshot (SYN-013).
    pub async fn all_reported_splits(&self) -> StdResult<Vec<ReportedSplit>, AssetError> {
        self.price_repo
            .get_all_reported_splits()
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "all_reported_splits: read failure");
                AssetError::DatabaseError
            })
    }

    // -------------------------------------------------------------------------
    // Apply entry points (CFR-017) — merge executor writes; no entry guards run
    // -------------------------------------------------------------------------

    /// The synced record of `kind` this device holds for `identity` (CFR-014), on the apply
    /// transaction's connection; `None` when it holds none.
    pub async fn synced_record(
        &self,
        conn: &mut SqliteConnection,
        kind: RecordKind,
        identity: &str,
    ) -> StdResult<Option<SyncedRecord>, AssetError> {
        self.asset_repo
            .synced_record(conn, kind, identity)
            .await
            .map_err(|e| applied_write_error("synced_record", e))
    }

    /// The rank of another category labelled `name` (CFR-035), on the apply transaction's
    /// connection; `None` when none clashes.
    pub async fn clashing_category_name(
        &self,
        conn: &mut SqliteConnection,
        category_id: &str,
        name: &str,
    ) -> StdResult<Option<Rank>, AssetError> {
        self.asset_repo
            .clashing_category_name_rank(conn, category_id, name)
            .await
            .map_err(|e| applied_write_error("clashing_category_name", e))
    }

    /// Ensures the system Cash Asset for `currency` and the Cash category exist (CSH-010,
    /// SYN-027/CFR-033) on the apply transaction's connection — the seeding
    /// `seed_cash_asset` performs, without the event.
    pub async fn ensure_cash_asset(
        &self,
        conn: &mut SqliteConnection,
        currency: &str,
    ) -> StdResult<(), AssetError> {
        let category = AssetCategory::with_id(
            crate::core::cash::SYSTEM_CASH_CATEGORY_ID.to_string(),
            crate::core::cash::SYSTEM_CASH_CATEGORY_LABEL.to_string(),
        )?;
        let asset = Asset::with_id(
            crate::core::cash::system_cash_asset_id(currency),
            AssetKind::Cash,
            format!("Cash {}", currency.to_uppercase()),
            AssetClass::Cash,
            category.clone(),
            currency.to_string(),
            1,
            currency.to_uppercase(),
            None,
            false,
            None,
            false,
            false,
        )?;
        self.asset_repo
            .ensure_seeded(conn, &category, &asset)
            .await
            .map_err(|e| applied_write_error("ensure_cash_asset", e))
    }

    /// Applies an incoming asset change verbatim (CFR-017): an archived asset, a category
    /// pointing at a since-removed category — none of today's entry guards run. Stamps
    /// `rank` on the row (CFR-014).
    pub async fn apply_asset(
        &self,
        conn: &mut SqliteConnection,
        content: &str,
        rank: Rank,
    ) -> StdResult<(), AssetError> {
        let written: serde_json::Value = synced_content(content)?;
        let asset = if written.get("kind").is_some() {
            asset_of_any_format(written, None)?
        } else {
            let held = self
                .asset_repo
                .synced_record(conn, RecordKind::Asset, &asset_identity_of(&written)?)
                .await
                .map_err(|e| applied_write_error("apply_asset", e))?;
            asset_of_any_format(written, held.as_ref().map(|held| held.content.as_str()))?
        };
        self.asset_repo
            .apply_asset(conn, &asset, &rank)
            .await
            .map_err(|e| applied_write_error("apply_asset", e))
    }

    /// Applies an incoming category change verbatim (CFR-017); CFR-035's duplicate-label
    /// coexistence is the same shape as the account-name guard.
    pub async fn apply_category(
        &self,
        conn: &mut SqliteConnection,
        content: &str,
        rank: Rank,
    ) -> StdResult<(), AssetError> {
        let category: AssetCategory = synced_content(content)?;
        self.asset_repo
            .apply_category(conn, &category, &rank)
            .await
            .map_err(|e| applied_write_error("apply_category", e))
    }

    /// Applies an incoming asset price verbatim (CFR-017): the observation merge rule
    /// (CFR-050) has already decided it prevails.
    pub async fn apply_asset_price(
        &self,
        conn: &mut SqliteConnection,
        content: &str,
        rank: Rank,
    ) -> StdResult<(), AssetError> {
        let price: AssetPrice = synced_content(content)?;
        self.asset_repo
            .apply_asset_price(conn, &price, &rank)
            .await
            .map_err(|e| applied_write_error("apply_asset_price", e))
    }

    /// Applies an incoming reported split verbatim, stamped with `rank` (CFR-050, MKT-230).
    pub async fn apply_reported_split(
        &self,
        conn: &mut SqliteConnection,
        content: &str,
        rank: Rank,
    ) -> StdResult<(), AssetError> {
        let split: ReportedSplit = synced_content(content)?;
        self.asset_repo
            .apply_reported_split(conn, &split, &rank)
            .await
            .map_err(|e| applied_write_error("apply_reported_split", e))
    }

    /// Applies an incoming removal of `kind`/`identity` (CFR-017/CFR-030): an asset or a
    /// category is removed as it is removed locally, its assets left on the removed
    /// category — shown in the default category on read (CFR-030) — never a cascade
    /// removal (only an account owns others).
    pub async fn apply_removal(
        &self,
        conn: &mut SqliteConnection,
        kind: RecordKind,
        identity: &str,
    ) -> StdResult<(), AssetError> {
        self.asset_repo
            .remove_synced(conn, kind, identity)
            .await
            .map_err(|e| applied_write_error("apply_removal", e))
    }

    /// SYN-083 — discards every asset price and reported split this installation holds, on the rebuild
    /// transaction's connection, before the shared history's observations replace them.
    pub async fn discard_asset_prices(
        &self,
        conn: &mut SqliteConnection,
    ) -> StdResult<(), AssetError> {
        self.asset_repo
            .discard_asset_prices(conn)
            .await
            .map_err(|e| applied_write_error("discard_asset_prices", e))
    }
}

/// Reads a synced change's content into the record it carries (CFR-017). A payload this
/// build cannot read is an infrastructure failure: logged, surfaced as `DatabaseError`.
fn synced_content<T: serde::de::DeserializeOwned>(content: &str) -> StdResult<T, AssetError> {
    serde_json::from_str(content).map_err(|e| {
        tracing::error!(target: BACKEND, err = %e, "synced content: malformed payload");
        AssetError::DatabaseError
    })
}

/// The id of the asset a synced change carries.
fn asset_identity_of(written: &serde_json::Value) -> StdResult<String, AssetError> {
    written
        .get("id")
        .and_then(serde_json::Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| {
            tracing::error!(target: BACKEND, "synced content: an asset without an id");
            AssetError::DatabaseError
        })
}

/// AST-036 — reads an asset change written in any data format (SYN-035). One written before
/// kinds carries none: the asset keeps the kind this device holds for it, or takes the one
/// its class and ISIN make it (AST-034) when this device has never held it.
fn asset_of_any_format(
    mut written: serde_json::Value,
    held: Option<&str>,
) -> StdResult<Asset, AssetError> {
    if written.get("kind").is_none() {
        let held_kind = held
            .and_then(|held| serde_json::from_str::<Asset>(held).ok())
            .map(|held| held.kind);
        let kind = match held_kind {
            Some(kind) => kind,
            None => {
                let class: AssetClass = written
                    .get("class")
                    .cloned()
                    .and_then(|class| serde_json::from_value(class).ok())
                    .unwrap_or_default();
                AssetKind::of(&class, written.get("isin").and_then(|isin| isin.as_str()))
            }
        };
        if let Some(fields) = written.as_object_mut() {
            fields.insert("kind".to_string(), serde_json::json!(kind));
        }
    }
    serde_json::from_value(written).map_err(|e| {
        tracing::error!(target: BACKEND, err = %e, "synced content: malformed asset");
        AssetError::DatabaseError
    })
}

/// Translates a failed applied write into `DatabaseError` after logging it.
fn applied_write_error(context: &'static str, e: anyhow::Error) -> AssetError {
    tracing::error!(target: BACKEND, err = ?e, "{context}: repository failure");
    AssetError::DatabaseError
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
mod tests {
    use super::*;
    use crate::context::asset::{
        AssetClass, AssetError, CreateAssetDTO, MockAssetCategoryRepository,
        MockAssetPriceRepository, MockAssetRepository,
    };
    use std::sync::Arc;

    fn make_svc(
        ar: MockAssetRepository,
        cr: MockAssetCategoryRepository,
        pr: MockAssetPriceRepository,
    ) -> AssetService {
        AssetService::new(Box::new(ar), Box::new(cr), Box::new(pr))
    }

    fn make_asset(id: &str, archived: bool) -> Asset {
        Asset::restore(
            id.to_string(),
            AssetKind::Custom,
            "Test Asset".to_string(),
            AssetClass::Stocks,
            make_category(),
            "USD".to_string(),
            1,
            "REF".to_string(),
            None,
            archived,
            None,
            false,
            false,
        )
    }

    fn make_cash_asset(id: &str) -> Asset {
        Asset::restore(
            id.to_string(),
            AssetKind::Cash,
            "Cash".to_string(),
            AssetClass::Cash,
            make_category(),
            "USD".to_string(),
            1,
            "USD".to_string(),
            None,
            false,
            None,
            false,
            false,
        )
    }

    fn make_category() -> AssetCategory {
        AssetCategory::from_storage(
            SYSTEM_CATEGORY_ID.to_string(),
            "generic.uncategorized".to_string(),
        )
    }

    fn make_price(asset_id: &str, date: &str, price: i64) -> AssetPrice {
        AssetPrice::restore(
            asset_id.to_string(),
            date.to_string(),
            price,
            AssetPriceSource::Manual,
        )
    }

    /// Mock asset_repo wired to satisfy `ensure_asset_writable_for_price` for
    /// the price-mutation tests: returns a non-archived asset on `get_by_id`.
    fn ar_with_writable_asset(id: &'static str) -> MockAssetRepository {
        let mut ar = MockAssetRepository::new();
        ar.expect_get_by_id()
            .times(1)
            .return_once(move |_| Ok(Some(make_asset(id, false))));
        ar
    }

    fn base_dto(name: &str) -> CreateAssetDTO {
        CreateAssetDTO {
            kind: None,
            name: name.to_string(),
            reference: "REF-001".to_string(),
            isin: None,
            class: AssetClass::Stocks,
            currency: "USD".to_string(),
            risk_level: 1,
            category_id: SYSTEM_CATEGORY_ID.to_string(),
            exchange: None,
            interest_bearing: false,
        }
    }

    // TRX-064 — a purchase or a sale can be recorded on every asset but a Cash Asset,
    // archived ones included.
    #[tokio::test]
    async fn trx_064_non_cash_assets_leave_out_cash_only() {
        let mut ar = MockAssetRepository::new();
        ar.expect_get_all_including_archived().returning(|| {
            Ok(vec![
                make_asset("aapl", false),
                make_cash_asset("system-cash-usd"),
                make_asset("old", true),
            ])
        });
        let svc = make_svc(
            ar,
            MockAssetCategoryRepository::new(),
            MockAssetPriceRepository::new(),
        );

        let ids: Vec<String> = svc
            .get_non_cash_assets()
            .await
            .expect("assets")
            .into_iter()
            .map(|asset| asset.id)
            .collect();

        assert_eq!(ids, vec!["aapl", "old"]);
    }

    // CSH-015 — a Cash Asset is the application's to seed: creating one is refused, and
    // nothing is written.
    #[tokio::test]
    async fn csh_015_creating_an_asset_in_the_cash_class_is_refused() {
        let svc = make_svc(
            MockAssetRepository::new(),
            MockAssetCategoryRepository::new(),
            MockAssetPriceRepository::new(),
        );

        let err = svc
            .create_asset(CreateAssetDTO {
                class: AssetClass::Cash,
                ..base_dto("Euro")
            })
            .await
            .unwrap_err();

        assert!(
            matches!(err, AssetError::CashAssetNotEditable),
            "got: {err}"
        );
        assert!(!AssetClass::user_addable().contains(&AssetClass::Cash));
    }

    fn named(name: &str, reference: &str) -> NamedAsset {
        NamedAsset {
            name: name.to_string(),
            reference: reference.to_string(),
            kind: None,
            class: AssetClass::ETF,
            currency: "EUR".to_string(),
            isin: None,
            exchange_code: None,
            risk_level: None,
            category_name: None,
            interest_bearing: false,
        }
    }

    // CLI-026 — what is left out is decided here: the class's risk level, the system
    // category, no interest.
    #[tokio::test]
    async fn cli_026_a_named_asset_takes_the_class_risk_and_the_system_category() {
        let mut ar = MockAssetRepository::new();
        ar.expect_get_all_including_archived()
            .returning(|| Ok(vec![make_asset("aapl", false)]));
        ar.expect_create()
            .withf(|a| {
                a.name == "World"
                    && a.risk_level == AssetClass::ETF.default_risk()
                    && a.category.id == SYSTEM_CATEGORY_ID
                    && !a.interest_bearing
                    && a.exchange.is_none()
            })
            .times(1)
            .return_once(Ok);
        let mut cr = MockAssetCategoryRepository::new();
        cr.expect_get_by_id()
            .withf(|id| id == SYSTEM_CATEGORY_ID)
            .times(1)
            .return_once(|_| Ok(Some(make_category())));
        let svc = make_svc(ar, cr, MockAssetPriceRepository::new());

        let added = svc
            .add_named_asset(named("World", "cw8"))
            .await
            .expect("added");

        assert_eq!(added.asset.reference, "CW8");
        assert!(!added.reference_shared);
    }

    fn listed(id: &str, exchange_code: &str, archived: bool) -> Asset {
        Asset {
            kind: AssetKind::Listed,
            name: format!("ASML on {exchange_code}"),
            reference: "ASML".to_string(),
            isin: Some("US0378331005".to_string()),
            exchange: super::super::domain::exchange::lookup(exchange_code),
            ..make_asset(id, archived)
        }
    }

    fn listed_dto(exchange_code: &str) -> CreateAssetDTO {
        CreateAssetDTO {
            kind: Some(AssetKind::Listed),
            reference: "asml".to_string(),
            isin: Some("us0378331005".to_string()),
            exchange: super::super::domain::exchange::lookup(exchange_code),
            ..base_dto("ASML Holding")
        }
    }

    // AST-032 — a second identical asset is refused, naming the one that exists, even
    // archived; the same ISIN on another exchange is another asset.
    #[tokio::test]
    async fn ast_032_creating_the_same_asset_twice_is_refused_naming_the_existing_one() {
        let svc_holding = |existing: Asset| {
            let mut ar = MockAssetRepository::new();
            ar.expect_get_all_including_archived()
                .returning(move || Ok(vec![existing.clone()]));
            ar.expect_create().returning(Ok);
            let mut cr = MockAssetCategoryRepository::new();
            cr.expect_get_by_id()
                .returning(|_| Ok(Some(make_category())));
            make_svc(ar, cr, MockAssetPriceRepository::new())
        };

        let refused = svc_holding(listed("old", "XAMS", true))
            .create_asset(listed_dto("XAMS"))
            .await
            .unwrap_err();
        assert!(matches!(
            refused,
            AssetError::AssetAlreadyExists { existing_id, existing_name }
                if existing_id == "old" && existing_name == "ASML on XAMS"
        ));

        let other_exchange = svc_holding(listed("old", "XAMS", false))
            .create_asset(listed_dto("XNAS"))
            .await
            .expect("AST-032: the same ISIN on another exchange is another asset");
        assert_eq!(other_exchange.kind, AssetKind::Listed);
    }

    // AST-034 — a kind left out is the one the class and the ISIN make; a kind given is
    // held to its rules.
    #[tokio::test]
    async fn ast_034_a_kind_left_out_is_decided_and_a_kind_given_is_checked() {
        let svc = || {
            let mut ar = MockAssetRepository::new();
            ar.expect_get_all_including_archived()
                .returning(|| Ok(vec![]));
            ar.expect_create().returning(Ok);
            let mut cr = MockAssetCategoryRepository::new();
            cr.expect_get_by_id()
                .returning(|_| Ok(Some(make_category())));
            make_svc(ar, cr, MockAssetPriceRepository::new())
        };
        let decided = svc()
            .create_asset(CreateAssetDTO {
                kind: None,
                ..listed_dto("XAMS")
            })
            .await
            .expect("an ISIN makes it listed");
        assert_eq!(decided.kind, AssetKind::Listed);

        let crypto = svc()
            .create_asset(CreateAssetDTO {
                class: AssetClass::DigitalAsset,
                reference: "btc".to_string(),
                ..base_dto("Bitcoin")
            })
            .await
            .expect("the digital-asset class makes it crypto");
        assert_eq!(crypto.kind, AssetKind::Crypto);

        let refused = svc()
            .create_asset(CreateAssetDTO {
                isin: None,
                ..listed_dto("XAMS")
            })
            .await
            .unwrap_err();
        assert!(matches!(refused, AssetError::IsinRequired));
    }

    // AST-032 — an edit that makes an asset the same as another is refused; an edit of the
    // asset itself is not compared with itself. A kind left out is kept.
    #[tokio::test]
    async fn ast_032_an_edit_is_refused_when_it_makes_the_asset_the_same_as_another() {
        let svc = || {
            let mut ar = MockAssetRepository::new();
            ar.expect_get_by_id()
                .returning(|_| Ok(Some(listed("mine", "XNAS", false))));
            ar.expect_get_all_including_archived().returning(|| {
                Ok(vec![
                    listed("mine", "XNAS", false),
                    listed("other", "XAMS", false),
                ])
            });
            ar.expect_update().returning(Ok);
            let mut cr = MockAssetCategoryRepository::new();
            cr.expect_get_by_id()
                .returning(|_| Ok(Some(make_category())));
            make_svc(ar, cr, MockAssetPriceRepository::new())
        };
        let edit = |exchange_code: &str| UpdateAssetDTO {
            asset_id: "mine".to_string(),
            kind: None,
            name: "ASML".to_string(),
            reference: "ASML".to_string(),
            isin: Some("US0378331005".to_string()),
            class: AssetClass::Stocks,
            currency: "USD".to_string(),
            risk_level: 4,
            category_id: SYSTEM_CATEGORY_ID.to_string(),
            exchange: super::super::domain::exchange::lookup(exchange_code),
            interest_bearing: false,
        };

        let refused = svc().update_asset(edit("XAMS")).await.unwrap_err();
        assert!(matches!(
            refused,
            AssetError::AssetAlreadyExists { existing_id, .. } if existing_id == "other"
        ));

        let kept = svc()
            .update_asset(edit("XNAS"))
            .await
            .expect("an asset is not the same as itself");
        assert_eq!(kept.kind, AssetKind::Listed);
    }

    // AST-039 — the other listings of an instrument are reported for each of its listings,
    // by exchange then currency; an archived listing is not one to point at, but is told
    // of the active ones.
    #[tokio::test]
    async fn ast_039_each_listing_is_told_of_the_other_active_listings_of_its_instrument() {
        let alone = Asset {
            isin: Some("IE00B53L3W79".to_string()),
            ..listed("alone", "XPAR", false)
        };
        let held = vec![
            listed("nasdaq", "XNAS", false),
            listed("amsterdam", "XAMS", false),
            listed("paris-archived", "XPAR", true),
            alone,
            make_asset("custom", false),
        ];
        let mut ar = MockAssetRepository::new();
        ar.expect_get_all_including_archived()
            .returning(move || Ok(held.clone()));
        let svc = make_svc(
            ar,
            MockAssetCategoryRepository::new(),
            MockAssetPriceRepository::new(),
        );

        let listings = svc.other_listings().await.expect("listings");

        let told: Vec<(&str, Vec<&str>)> = listings
            .iter()
            .map(|entry| {
                (
                    entry.asset_id.as_str(),
                    entry
                        .others
                        .iter()
                        .map(|other| other.asset_id.as_str())
                        .collect(),
                )
            })
            .collect();
        assert_eq!(
            told,
            vec![
                ("nasdaq", vec!["amsterdam"]),
                ("amsterdam", vec!["nasdaq"]),
                ("paris-archived", vec!["amsterdam", "nasdaq"]),
            ]
        );
        assert_eq!(listings[0].others[0].reference, "ASML");
        assert_eq!(listings[0].others[0].currency, "USD");
    }

    // AST-039 — the other listings come by exchange label then currency, a listing on no
    // exchange first.
    #[tokio::test]
    async fn ast_039_other_listings_come_by_exchange_then_currency() {
        let on = |id: &str, exchange_code: Option<&str>, currency: &str| Asset {
            exchange: exchange_code.and_then(super::super::domain::exchange::lookup),
            currency: currency.to_string(),
            ..listed(id, "XAMS", false)
        };
        let held = vec![
            on("me", Some("XPAR"), "EUR"),
            on("nasdaq-usd", Some("XNAS"), "USD"),
            on("amsterdam-usd", Some("XAMS"), "USD"),
            on("amsterdam-eur", Some("XAMS"), "EUR"),
            on("nowhere", None, "EUR"),
        ];
        let mut ar = MockAssetRepository::new();
        ar.expect_get_all_including_archived()
            .returning(move || Ok(held.clone()));
        let svc = make_svc(
            ar,
            MockAssetCategoryRepository::new(),
            MockAssetPriceRepository::new(),
        );

        let listings = svc.other_listings().await.expect("listings");

        let mine: Vec<&str> = listings
            .iter()
            .find(|entry| entry.asset_id == "me")
            .expect("my listings")
            .others
            .iter()
            .map(|other| other.asset_id.as_str())
            .collect();
        assert_eq!(
            mine,
            vec!["nowhere", "amsterdam-eur", "amsterdam-usd", "nasdaq-usd"]
        );
        assert_eq!(svc.propose_reference("Flat, Paris"), "FLAT-PARIS");
    }

    // AST-035 — the assets the rules would refuse today are reported, each with the first
    // rule it breaks; an asset in order is not.
    #[tokio::test]
    async fn ast_035_the_assets_the_rules_would_refuse_are_reported_with_their_problem() {
        let custom_on_an_exchange = Asset {
            exchange: super::super::domain::exchange::lookup("XPAR"),
            reference: "OLD".to_string(),
            ..make_asset("on-exchange", false)
        };
        let twin = |id: &str| Asset {
            reference: "TWIN".to_string(),
            ..make_asset(id, id == "twin-archived")
        };
        let in_order = Asset {
            reference: "FINE".to_string(),
            ..make_asset("fine", false)
        };
        let held = vec![
            custom_on_an_exchange,
            twin("twin-a"),
            twin("twin-archived"),
            in_order,
            make_cash_asset("system-cash-eur"),
        ];
        let mut ar = MockAssetRepository::new();
        ar.expect_get_all_including_archived()
            .returning(move || Ok(held.clone()));
        let svc = make_svc(
            ar,
            MockAssetCategoryRepository::new(),
            MockAssetPriceRepository::new(),
        );

        let to_settle = svc.assets_to_settle().await.expect("report");

        let reported: Vec<(&str, String)> = to_settle
            .iter()
            .map(|entry| {
                let problem = match &entry.problem {
                    KindProblem::SameAsAnother { other_id, .. } => other_id.clone(),
                    other => format!("{other:?}"),
                };
                (entry.asset.id.as_str(), problem)
            })
            .collect();
        assert_eq!(
            reported,
            vec![
                ("on-exchange", "ExchangeNotAllowed".to_string()),
                ("twin-a", "twin-archived".to_string()),
                ("twin-archived", "twin-a".to_string()),
            ]
        );
    }

    // AST-036 — an asset change written before kinds keeps the kind this device holds, or
    // takes the one its class and ISIN make it; a change that carries a kind keeps it.
    #[test]
    fn ast_036_an_asset_change_written_before_kinds_is_given_one() {
        let written_before_kinds = |asset: &Asset| {
            let mut written = serde_json::to_value(asset).expect("json");
            written.as_object_mut().expect("object").remove("kind");
            written
        };
        let incoming = listed("a1", "XAMS", false);
        let old_form = written_before_kinds(&incoming);

        let never_seen = asset_of_any_format(old_form.clone(), None).expect("read");
        assert_eq!(never_seen.kind, AssetKind::Listed);
        assert_eq!(never_seen.isin, incoming.isin);

        let held = serde_json::to_string(&Asset {
            kind: AssetKind::Custom,
            ..incoming.clone()
        })
        .expect("json");
        let known = asset_of_any_format(old_form, Some(&held)).expect("read");
        assert_eq!(known.kind, AssetKind::Custom);

        let current_form = serde_json::to_value(&incoming).expect("json");
        let carried = asset_of_any_format(current_form, Some(&held)).expect("read");
        assert_eq!(carried.kind, AssetKind::Listed);

        assert!(matches!(
            asset_of_any_format(serde_json::json!("not an asset"), None),
            Err(AssetError::DatabaseError)
        ));
        assert!(matches!(
            asset_identity_of(&serde_json::json!({ "name": "no id" })),
            Err(AssetError::DatabaseError)
        ));
    }

    // AST-032 / CLI-026 — a reference another asset has is allowed — one ticker, several
    // markets — and reported; a new reference is not.
    #[tokio::test]
    async fn cli_026_a_shared_reference_is_added_and_reported() {
        for (reference, shared) in [(" ref ", true), ("NEW", false)] {
            let mut ar = MockAssetRepository::new();
            ar.expect_get_all_including_archived().returning(|| {
                Ok(vec![Asset {
                    kind: AssetKind::Listed,
                    isin: Some("US0378331005".to_string()),
                    ..make_asset("old", true)
                }])
            });
            ar.expect_create().times(1).return_once(Ok);
            let mut cr = MockAssetCategoryRepository::new();
            cr.expect_get_by_id()
                .return_once(|_| Ok(Some(make_category())));
            let svc = make_svc(ar, cr, MockAssetPriceRepository::new());

            let added = svc
                .add_named_asset(NamedAsset {
                    isin: Some("IE00B53L3W79".to_string()),
                    ..named("Other listing", reference)
                })
                .await
                .expect("added");

            assert_eq!(added.reference_shared, shared, "{reference}");
        }
    }

    // CLI-026 — a category is found by its name and an exchange by its code, case ignored;
    // one that does not exist is refused.
    #[tokio::test]
    async fn cli_026_a_category_and_an_exchange_are_found_by_what_was_typed() {
        let svc_with = |category: Option<AssetCategory>| {
            let mut ar = MockAssetRepository::new();
            ar.expect_get_all_including_archived()
                .returning(|| Ok(vec![]));
            ar.expect_create().returning(Ok);
            let mut cr = MockAssetCategoryRepository::new();
            let found = category.clone();
            cr.expect_find_by_name()
                .withf(|name| name == "Tech")
                .returning(move |_| Ok(found.clone()));
            cr.expect_get_by_id()
                .returning(move |_| Ok(category.clone()));
            make_svc(ar, cr, MockAssetPriceRepository::new())
        };
        let tech = AssetCategory::from_storage("cat-tech".to_string(), "Tech".to_string());

        let asset = svc_with(Some(tech))
            .add_named_asset(NamedAsset {
                category_name: Some(" Tech ".to_string()),
                exchange_code: Some("xpar".to_string()),
                risk_level: Some(2),
                isin: Some("IE00B53L3W79".to_string()),
                ..named("World", "CW8")
            })
            .await
            .expect("added")
            .asset;
        assert_eq!(asset.category.id, "cat-tech");
        assert_eq!(
            asset.exchange.map(|exchange| exchange.code),
            Some("XPAR".to_string())
        );
        assert_eq!(asset.risk_level, 2);

        let unknown_category = svc_with(None)
            .add_named_asset(NamedAsset {
                category_name: Some("Tech".to_string()),
                ..named("World", "CW8")
            })
            .await
            .unwrap_err();
        assert!(matches!(
            unknown_category,
            AssetError::CategoryNameNotFound { name } if name == "Tech"
        ));

        let unknown_exchange = svc_with(None)
            .add_named_asset(NamedAsset {
                exchange_code: Some("nope".to_string()),
                ..named("World", "CW8")
            })
            .await
            .unwrap_err();
        assert!(matches!(
            unknown_exchange,
            AssetError::InvalidExchange { exchange_code } if exchange_code == "NOPE"
        ));
    }

    // R1 — empty name is rejected
    #[tokio::test]
    async fn test_create_asset_rejects_empty_name() {
        let mut cr = MockAssetCategoryRepository::new();
        cr.expect_get_by_id()
            .times(1)
            .return_once(|_| Ok(Some(make_category())));
        let svc = make_svc(
            MockAssetRepository::new(),
            cr,
            MockAssetPriceRepository::new(),
        );
        let err = svc
            .create_asset(CreateAssetDTO {
                name: "".to_string(),
                ..base_dto("ignored")
            })
            .await
            .unwrap_err();
        assert!(matches!(&err, AssetError::NameEmpty), "got: {err}");
    }

    // R1 — empty reference is rejected
    #[tokio::test]
    async fn test_create_asset_rejects_empty_reference() {
        let mut cr = MockAssetCategoryRepository::new();
        cr.expect_get_by_id()
            .times(1)
            .return_once(|_| Ok(Some(make_category())));
        let svc = make_svc(
            MockAssetRepository::new(),
            cr,
            MockAssetPriceRepository::new(),
        );
        let err = svc
            .create_asset(CreateAssetDTO {
                reference: "".to_string(),
                isin: None,
                ..base_dto("Bond")
            })
            .await
            .unwrap_err();
        assert!(matches!(&err, AssetError::ReferenceEmpty), "got: {err}");
    }

    // R1 — invalid currency is rejected
    #[tokio::test]
    async fn test_create_asset_rejects_invalid_currency() {
        let mut cr = MockAssetCategoryRepository::new();
        cr.expect_get_by_id()
            .times(1)
            .return_once(|_| Ok(Some(make_category())));
        let svc = make_svc(
            MockAssetRepository::new(),
            cr,
            MockAssetPriceRepository::new(),
        );
        let err = svc
            .create_asset(CreateAssetDTO {
                currency: "INVALID".to_string(),
                ..base_dto("Bond")
            })
            .await
            .unwrap_err();
        assert!(
            matches!(&err, AssetError::InvalidCurrency { .. }),
            "got: {err}"
        );
    }

    // R1 — risk level out of range is rejected
    #[tokio::test]
    async fn test_create_asset_rejects_invalid_risk_level() {
        let mut cr = MockAssetCategoryRepository::new();
        cr.expect_get_by_id()
            .times(1)
            .return_once(|_| Ok(Some(make_category())));
        let svc = make_svc(
            MockAssetRepository::new(),
            cr,
            MockAssetPriceRepository::new(),
        );
        let err = svc
            .create_asset(CreateAssetDTO {
                risk_level: 6,
                ..base_dto("Bond")
            })
            .await
            .unwrap_err();
        assert!(
            matches!(&err, AssetError::InvalidRiskLevel { .. }),
            "got: {err}"
        );
    }

    // R4 — service normalizes reference to uppercase before passing to asset_repo.create
    #[tokio::test]
    async fn test_create_asset_normalizes_reference_to_uppercase() {
        let mut ar = MockAssetRepository::new();
        ar.expect_get_all_including_archived()
            .returning(|| Ok(vec![]));
        ar.expect_create()
            .withf(|a| a.reference == "AAPL")
            .times(1)
            .return_once(Ok);
        let mut cr = MockAssetCategoryRepository::new();
        cr.expect_get_by_id()
            .times(1)
            .return_once(|_| Ok(Some(make_category())));
        let svc = make_svc(ar, cr, MockAssetPriceRepository::new());
        let asset = svc
            .create_asset(CreateAssetDTO {
                reference: "aapl".to_string(),
                isin: None,
                ..base_dto("Apple")
            })
            .await
            .unwrap();
        assert_eq!(asset.reference, "AAPL");
    }

    // R4 — service trims reference spaces before passing to asset_repo.create
    #[tokio::test]
    async fn test_create_asset_normalizes_reference_trims_spaces() {
        let mut ar = MockAssetRepository::new();
        ar.expect_get_all_including_archived()
            .returning(|| Ok(vec![]));
        ar.expect_create()
            .withf(|a| a.reference == "AAPL")
            .times(1)
            .return_once(Ok);
        let mut cr = MockAssetCategoryRepository::new();
        cr.expect_get_by_id()
            .times(1)
            .return_once(|_| Ok(Some(make_category())));
        let svc = make_svc(ar, cr, MockAssetPriceRepository::new());
        let asset = svc
            .create_asset(CreateAssetDTO {
                reference: "  AAPL  ".to_string(),
                isin: None,
                ..base_dto("Apple")
            })
            .await
            .unwrap();
        assert_eq!(asset.reference, "AAPL");
    }

    // AST-024 — create_asset passes the interest_bearing opt-in through to the
    // persisted aggregate.
    #[tokio::test]
    async fn test_create_asset_passes_interest_bearing_flag() {
        let mut ar = MockAssetRepository::new();
        ar.expect_get_all_including_archived()
            .returning(|| Ok(vec![]));
        ar.expect_create()
            .withf(|a| a.interest_bearing)
            .times(1)
            .return_once(Ok);
        let mut cr = MockAssetCategoryRepository::new();
        cr.expect_get_by_id()
            .times(1)
            .return_once(|_| Ok(Some(make_category())));
        let svc = make_svc(ar, cr, MockAssetPriceRepository::new());
        let asset = svc
            .create_asset(CreateAssetDTO {
                interest_bearing: true,
                ..base_dto("Euro Fund")
            })
            .await
            .unwrap();
        assert!(asset.interest_bearing);
    }

    // R5/R6 — updating an archived asset is rejected
    #[tokio::test]
    async fn test_update_archived_asset_is_rejected() {
        let mut ar = MockAssetRepository::new();
        ar.expect_get_by_id()
            .times(1)
            .return_once(|_| Ok(Some(make_asset("asset-id", true))));
        let mut cr = MockAssetCategoryRepository::new();
        cr.expect_get_by_id()
            .return_once(|_| Ok(Some(make_category())));
        let svc = make_svc(ar, cr, MockAssetPriceRepository::new());
        let err = svc
            .update_asset(UpdateAssetDTO {
                kind: None,
                asset_id: "asset-id".to_string(),
                name: "Apple Updated".to_string(),
                reference: "AAPL".to_string(),
                isin: None,
                class: AssetClass::Stocks,
                currency: "USD".to_string(),
                risk_level: 4,
                category_id: SYSTEM_CATEGORY_ID.to_string(),
                exchange: None,
                interest_bearing: false,
            })
            .await
            .unwrap_err();
        assert!(matches!(&err, AssetError::Archived), "got: {err}");
    }

    // R6 — service calls asset_repo.archive with the correct id
    #[tokio::test]
    async fn test_archive_asset_delegates_to_repo() {
        let mut ar = MockAssetRepository::new();
        ar.expect_get_by_id()
            .return_once(|_| Ok(Some(make_asset("asset-id", false))));
        ar.expect_archive()
            .withf(|id| id == "asset-id")
            .times(1)
            .return_once(|_| Ok(()));
        let svc = make_svc(
            ar,
            MockAssetCategoryRepository::new(),
            MockAssetPriceRepository::new(),
        );
        svc.archive_asset("asset-id").await.unwrap();
    }

    // R18 — service calls asset_repo.unarchive with the correct id
    #[tokio::test]
    async fn test_unarchive_asset_delegates_to_repo() {
        let mut ar = MockAssetRepository::new();
        ar.expect_get_by_id()
            .return_once(|_| Ok(Some(make_asset("asset-id", true))));
        ar.expect_unarchive()
            .withf(|id| id == "asset-id")
            .times(1)
            .return_once(|_| Ok(()));
        let svc = make_svc(
            ar,
            MockAssetCategoryRepository::new(),
            MockAssetPriceRepository::new(),
        );
        svc.unarchive_asset("asset-id").await.unwrap();
    }

    // MKT-156 — service calls asset_repo.block_price_refresh with the correct id
    #[tokio::test]
    async fn test_block_price_refresh_delegates_to_repo() {
        let mut ar = MockAssetRepository::new();
        ar.expect_get_by_id()
            .return_once(|_| Ok(Some(make_asset("asset-id", false))));
        ar.expect_block_price_refresh()
            .withf(|id| id == "asset-id")
            .times(1)
            .return_once(|_| Ok(()));
        let svc = make_svc(
            ar,
            MockAssetCategoryRepository::new(),
            MockAssetPriceRepository::new(),
        );
        svc.block_price_refresh("asset-id").await.unwrap();
    }

    // MKT-156 — service calls asset_repo.unblock_price_refresh with the correct id
    #[tokio::test]
    async fn test_unblock_price_refresh_delegates_to_repo() {
        let mut ar = MockAssetRepository::new();
        ar.expect_get_by_id()
            .return_once(|_| Ok(Some(make_asset("asset-id", false))));
        ar.expect_unblock_price_refresh()
            .withf(|id| id == "asset-id")
            .times(1)
            .return_once(|_| Ok(()));
        let svc = make_svc(
            ar,
            MockAssetCategoryRepository::new(),
            MockAssetPriceRepository::new(),
        );
        svc.unblock_price_refresh("asset-id").await.unwrap();
    }

    // MKT-154 / CSH-016 — service rejects locking the system Cash Asset; no repo write
    #[tokio::test]
    async fn test_block_price_refresh_rejects_cash_asset() {
        let mut ar = MockAssetRepository::new();
        ar.expect_get_by_id()
            .return_once(|_| Ok(Some(make_cash_asset("cash-usd"))));
        ar.expect_block_price_refresh().times(0);
        let svc = make_svc(
            ar,
            MockAssetCategoryRepository::new(),
            MockAssetPriceRepository::new(),
        );
        let err = svc.block_price_refresh("cash-usd").await.unwrap_err();
        assert!(matches!(err, AssetError::CashAssetNotEditable));
    }

    // R7 — get_all_assets delegates to asset_repo.get_all (not get_all_including_archived)
    #[tokio::test]
    async fn test_get_all_assets_excludes_archived() {
        let mut ar = MockAssetRepository::new();
        ar.expect_get_all()
            .times(1)
            .return_once(|| Ok(vec![make_asset("active-id", false)]));
        let svc = make_svc(
            ar,
            MockAssetCategoryRepository::new(),
            MockAssetPriceRepository::new(),
        );
        let result = svc.get_all_assets().await.unwrap();
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].id, "active-id");
    }

    // R19 — get_all_assets_with_archived delegates to asset_repo.get_all_including_archived
    #[tokio::test]
    async fn test_get_all_assets_with_archived_includes_both() {
        let active = make_asset("active-id", false);
        let archived = make_asset("archived-id", true);
        let mut ar = MockAssetRepository::new();
        ar.expect_get_all_including_archived()
            .times(1)
            .return_once(move || Ok(vec![active, archived]));
        let svc = make_svc(
            ar,
            MockAssetCategoryRepository::new(),
            MockAssetPriceRepository::new(),
        );
        let all = svc.get_all_assets_with_archived().await.unwrap();
        assert!(all.iter().any(|a| a.id == "active-id"));
        assert!(all.iter().any(|a| a.id == "archived-id"));
    }

    // Category tests

    // R1 — duplicate name, same case: service checks find_by_name before creating
    #[tokio::test]
    async fn test_create_category_rejects_duplicate_same_case() {
        let mut cr = MockAssetCategoryRepository::new();
        cr.expect_find_by_name().times(1).return_once(|_| {
            Ok(Some(AssetCategory::from_storage(
                "existing-id".to_string(),
                "Bonds".to_string(),
            )))
        });
        let svc = make_svc(
            MockAssetRepository::new(),
            cr,
            MockAssetPriceRepository::new(),
        );
        let err = svc.create_category("Bonds").await.unwrap_err();
        assert!(matches!(err, AssetError::DuplicateName), "got: {err:?}");
    }

    // R1 — duplicate name, different case: service checks find_by_name (case-insensitive lookup is the repo's concern)
    #[tokio::test]
    async fn test_create_category_rejects_duplicate_different_case() {
        let mut cr = MockAssetCategoryRepository::new();
        cr.expect_find_by_name().times(1).return_once(|_| {
            Ok(Some(AssetCategory::from_storage(
                "existing-id".to_string(),
                "Bonds".to_string(),
            )))
        });
        let svc = make_svc(
            MockAssetRepository::new(),
            cr,
            MockAssetPriceRepository::new(),
        );
        let err = svc.create_category("bonds").await.unwrap_err();
        assert!(matches!(err, AssetError::DuplicateName), "got: {err:?}");
    }

    // R2 — system category cannot be renamed (check moved into AssetCategory::update_from)
    #[tokio::test]
    async fn test_update_category_rejects_system_category() {
        let mut cr = MockAssetCategoryRepository::new();
        cr.expect_get_by_id().times(1).return_once(|_| {
            Ok(Some(AssetCategory::from_storage(
                SYSTEM_CATEGORY_ID.to_string(),
                "uncategorized".to_string(),
            )))
        });
        let svc = make_svc(
            MockAssetRepository::new(),
            cr,
            MockAssetPriceRepository::new(),
        );
        let err = svc
            .update_category(SYSTEM_CATEGORY_ID, "Renamed")
            .await
            .unwrap_err();
        assert!(matches!(err, AssetError::SystemReadonly), "got: {err:?}");
    }

    // R1 — update with name already taken by a different category
    #[tokio::test]
    async fn test_update_category_rejects_duplicate_name() {
        let mut cr = MockAssetCategoryRepository::new();
        cr.expect_get_by_id().times(1).return_once(|_| {
            Ok(Some(AssetCategory::from_storage(
                "cat2-id".to_string(),
                "Stocks".to_string(),
            )))
        });
        cr.expect_find_by_name().times(1).return_once(|_| {
            Ok(Some(AssetCategory::from_storage(
                "other-id".to_string(),
                "Bonds".to_string(),
            )))
        });
        let svc = make_svc(
            MockAssetRepository::new(),
            cr,
            MockAssetPriceRepository::new(),
        );
        let err = svc.update_category("cat2-id", "bonds").await.unwrap_err();
        assert!(matches!(err, AssetError::DuplicateName), "got: {err:?}");
    }

    // R2 — system category cannot be deleted (check moved into AssetCategory::ensure_deletable)
    #[tokio::test]
    async fn test_delete_category_rejects_system_category() {
        let mut cr = MockAssetCategoryRepository::new();
        cr.expect_get_by_id().times(1).return_once(|_| {
            Ok(Some(AssetCategory::from_storage(
                SYSTEM_CATEGORY_ID.to_string(),
                "uncategorized".to_string(),
            )))
        });
        let svc = make_svc(
            MockAssetRepository::new(),
            cr,
            MockAssetPriceRepository::new(),
        );
        let err = svc.delete_category(SYSTEM_CATEGORY_ID).await.unwrap_err();
        assert!(matches!(err, AssetError::SystemProtected), "got: {err:?}");
    }

    // R3 — service calls reassign_assets_and_delete with the category id and system fallback
    #[tokio::test]
    async fn test_delete_category_reassigns_assets_to_default() {
        let mut cr = MockAssetCategoryRepository::new();
        cr.expect_get_by_id().times(1).return_once(|_| {
            Ok(Some(AssetCategory::from_storage(
                "bonds-id".to_string(),
                "Bonds".to_string(),
            )))
        });
        cr.expect_reassign_assets_and_delete()
            .withf(|cat_id, fallback_id| cat_id == "bonds-id" && fallback_id == SYSTEM_CATEGORY_ID)
            .times(1)
            .return_once(|_, _| Ok(()));
        let svc = make_svc(
            MockAssetRepository::new(),
            cr,
            MockAssetPriceRepository::new(),
        );
        svc.delete_category("bonds-id").await.unwrap();
    }

    // MKT-043 — record_asset_price rejects unknown asset
    #[tokio::test]
    async fn test_record_asset_price_rejects_unknown_asset() {
        let mut ar = MockAssetRepository::new();
        ar.expect_get_by_id().times(1).return_once(|_| Ok(None));
        let svc = make_svc(
            ar,
            MockAssetCategoryRepository::new(),
            MockAssetPriceRepository::new(),
        );
        let err = svc
            .record_asset_price("nonexistent-id", "2026-01-01", 100.0)
            .await
            .unwrap_err();
        assert!(
            matches!(
                &err,
                AssetError::AssetNotFound { id }
                    if id == "nonexistent-id"
            ),
            "got: {err:?}"
        );
    }

    // AST-006 — record_asset_price rejects archived asset
    #[tokio::test]
    async fn test_record_asset_price_rejects_archived_asset() {
        let mut ar = MockAssetRepository::new();
        ar.expect_get_by_id()
            .times(1)
            .return_once(|_| Ok(Some(make_asset("archived-id", true))));
        let svc = make_svc(
            ar,
            MockAssetCategoryRepository::new(),
            MockAssetPriceRepository::new(),
        );
        let err = svc
            .record_asset_price("archived-id", "2026-01-01", 100.0)
            .await
            .unwrap_err();
        assert!(matches!(err, AssetError::Archived), "got: {err:?}");
    }

    // MKT-103 — an agent's price is written with the source Agent, and the latest write
    // wins: it is upserted whatever is at that date, never looked up first.
    #[tokio::test]
    async fn mkt_103_an_agents_price_is_upserted_with_the_source_agent() {
        let mut ar = MockAssetRepository::new();
        ar.expect_get_by_id()
            .times(1)
            .return_once(|_| Ok(Some(make_asset("asset-id", false))));
        let mut pr = MockAssetPriceRepository::new();
        pr.expect_get_by_asset_and_date().never();
        pr.expect_upsert()
            .times(1)
            .withf(|price| {
                price.source == AssetPriceSource::Agent
                    && price.date == "2019-12-31"
                    && price.price == 512_300_000
            })
            .returning(|_| Ok(()));
        let svc = make_svc(ar, MockAssetCategoryRepository::new(), pr);

        let recorded = svc
            .record_asset_price_by_agent("asset-id", "2019-12-31", 512_300_000)
            .await
            .expect("recorded");
        assert_eq!(
            (recorded.price, recorded.source),
            (512_300_000, AssetPriceSource::Agent)
        );
    }

    // MKT-103 — an agent's price goes through the rules of a price: an archived or unknown
    // asset, a price that is not above zero and a future date are refused, and nothing is
    // written.
    #[tokio::test]
    async fn mkt_103_an_agents_price_is_refused_like_any_price() {
        let mut ar = MockAssetRepository::new();
        ar.expect_get_by_id()
            .withf(|id| id == "archived-id")
            .returning(|_| Ok(Some(make_asset("archived-id", true))));
        ar.expect_get_by_id()
            .withf(|id| id == "asset-id")
            .returning(|_| Ok(Some(make_asset("asset-id", false))));
        ar.expect_get_by_id().returning(|_| Ok(None));
        let mut pr = MockAssetPriceRepository::new();
        pr.expect_upsert().never();
        let svc = make_svc(ar, MockAssetCategoryRepository::new(), pr);

        let refused = |asset: &'static str, date: &'static str, price: i64| {
            let svc = &svc;
            async move {
                svc.record_asset_price_by_agent(asset, date, price)
                    .await
                    .expect_err("refused")
            }
        };
        assert!(matches!(
            refused("archived-id", "2019-12-31", 1_000_000).await,
            AssetError::Archived
        ));
        assert!(matches!(
            refused("unknown-id", "2019-12-31", 1_000_000).await,
            AssetError::AssetNotFound { .. }
        ));
        assert!(matches!(
            refused("asset-id", "2019-12-31", 0).await,
            AssetError::NotPositive
        ));
        assert!(matches!(
            refused("asset-id", "2999-01-01", 1_000_000).await,
            AssetError::DateInFuture
        ));
    }

    // CLI-029 — a price the owner typed on the command line is the owner's own: source
    // Manual, replacing what was there (MKT-025).
    #[tokio::test]
    async fn cli_029_a_typed_price_in_micros_is_manual_and_replaces() {
        let mut ar = MockAssetRepository::new();
        ar.expect_get_by_id()
            .times(1)
            .return_once(|_| Ok(Some(make_asset("asset-id", false))));
        let mut pr = MockAssetPriceRepository::new();
        pr.expect_get_by_asset_and_date().never();
        pr.expect_upsert()
            .times(1)
            .withf(|price| price.source == AssetPriceSource::Manual && price.price == 512_300_000)
            .returning(|_| Ok(()));
        let svc = make_svc(ar, MockAssetCategoryRepository::new(), pr);
        let recorded = svc
            .record_asset_price_in_micros("asset-id", "2019-12-31", 512_300_000)
            .await
            .expect("recorded");
        assert_eq!(recorded.price, 512_300_000);
    }

    // MKT-021 — record_asset_price rejects price <= 0
    #[tokio::test]
    async fn test_record_asset_price_rejects_non_positive_price() {
        let mut ar = MockAssetRepository::new();
        ar.expect_get_by_id()
            .times(1)
            .return_once(|_| Ok(Some(make_asset("asset-id", false))));
        let svc = make_svc(
            ar,
            MockAssetCategoryRepository::new(),
            MockAssetPriceRepository::new(),
        );
        let err = svc
            .record_asset_price("asset-id", "2026-01-01", 0.0)
            .await
            .unwrap_err();
        assert!(matches!(err, AssetError::NotPositive), "got: {err:?}");
    }

    // MKT-022 — record_asset_price rejects a future date
    #[tokio::test]
    async fn test_record_asset_price_rejects_future_date() {
        let mut ar = MockAssetRepository::new();
        ar.expect_get_by_id()
            .times(1)
            .return_once(|_| Ok(Some(make_asset("asset-id", false))));
        let svc = make_svc(
            ar,
            MockAssetCategoryRepository::new(),
            MockAssetPriceRepository::new(),
        );
        let err = svc
            .record_asset_price("asset-id", "2099-12-31", 100.0)
            .await
            .unwrap_err();
        assert!(matches!(err, AssetError::DateInFuture), "got: {err:?}");
    }

    // MKT-025, MKT-026 — record_asset_price calls upsert with correct micros and publishes event
    #[tokio::test]
    async fn test_record_asset_price_upserts_and_publishes_event_on_success() {
        let bus = Arc::new(SideEffectEventBus::new());
        let mut rx = bus.subscribe();
        let mut ar = MockAssetRepository::new();
        ar.expect_get_by_id()
            .times(1)
            .return_once(|_| Ok(Some(make_asset("asset-id", false))));
        let mut pr = MockAssetPriceRepository::new();
        pr.expect_upsert()
            .withf(|p| p.asset_id == "asset-id" && p.date == "2026-01-01" && p.price == 150_500_000)
            .times(1)
            .return_once(|_| Ok(()));
        let svc = make_svc(ar, MockAssetCategoryRepository::new(), pr).with_event_bus(bus);
        svc.record_asset_price("asset-id", "2026-01-01", 150.5)
            .await
            .unwrap();
        let event = rx.drain().pop().expect("event not received within 200ms");
        assert_eq!(event, Event::AssetPriceUpdated);
    }

    // MKT-057 — notify_asset_price_updated publishes AssetPriceUpdated when a bus is configured
    #[tokio::test]
    async fn notify_asset_price_updated_publishes_event() {
        let bus = Arc::new(SideEffectEventBus::new());
        let mut rx = bus.subscribe();
        let svc = make_svc(
            MockAssetRepository::new(),
            MockAssetCategoryRepository::new(),
            MockAssetPriceRepository::new(),
        )
        .with_event_bus(bus);
        svc.notify_asset_price_updated();
        let event = rx.drain().pop().expect("event not received within 200ms");
        assert_eq!(event, Event::AssetPriceUpdated);
    }

    // MKT-031 — get_latest_price returns None when no price has been recorded
    #[tokio::test]
    async fn get_latest_price_returns_none_when_no_price_recorded() {
        let mut pr = MockAssetPriceRepository::new();
        pr.expect_get_latest().times(1).return_once(|_| Ok(None));
        let svc = make_svc(
            MockAssetRepository::new(),
            MockAssetCategoryRepository::new(),
            pr,
        );
        let result = svc.get_latest_price("asset-id").await.unwrap();
        assert!(result.is_none());
    }

    // MKT-031 — get_latest_price delegates to price_repo.get_latest and returns its result
    #[tokio::test]
    async fn get_latest_price_returns_latest_price_when_one_exists() {
        let mut pr = MockAssetPriceRepository::new();
        pr.expect_get_latest()
            .times(1)
            .return_once(|_| Ok(Some(make_price("asset-id", "2026-01-03", 120_000_000))));
        let svc = make_svc(
            MockAssetRepository::new(),
            MockAssetCategoryRepository::new(),
            pr,
        );
        let latest = svc.get_latest_price("asset-id").await.unwrap().unwrap();
        assert_eq!(latest.date, "2026-01-03");
        assert_eq!(latest.price, 120_000_000);
    }

    // -------------------------------------------------------------------------
    // get_asset_prices (MKT-072)
    // -------------------------------------------------------------------------

    // MKT-072 — get_asset_prices returns AssetNotFound for a nonexistent asset_id
    #[tokio::test]
    async fn test_get_asset_prices_rejects_unknown_asset() {
        let mut ar = MockAssetRepository::new();
        ar.expect_get_by_id().times(1).return_once(|_| Ok(None));
        let svc = make_svc(
            ar,
            MockAssetCategoryRepository::new(),
            MockAssetPriceRepository::new(),
        );
        let err = svc.get_asset_prices("nonexistent-id").await.unwrap_err();
        assert!(
            matches!(
                &err,
                AssetError::AssetNotFound { id }
                    if id == "nonexistent-id"
            ),
            "got: {err:?}"
        );
    }

    // AST-006 — archive blocks mutations only; reads stay available.
    #[tokio::test]
    async fn test_get_asset_prices_succeeds_for_archived_asset() {
        let mut ar = MockAssetRepository::new();
        ar.expect_get_by_id()
            .times(1)
            .return_once(|_| Ok(Some(make_asset("archived-id", true))));
        let mut pr = MockAssetPriceRepository::new();
        pr.expect_get_all_for_asset()
            .times(1)
            .return_once(|_| Ok(vec![make_price("archived-id", "2026-01-01", 100_000_000)]));
        let svc = make_svc(ar, MockAssetCategoryRepository::new(), pr);
        let prices = svc.get_asset_prices("archived-id").await.unwrap();
        assert_eq!(prices.len(), 1);
    }

    // MKT-072 — get_asset_prices returns an empty list when the asset exists but has no prices
    #[tokio::test]
    async fn test_get_asset_prices_returns_empty_list_when_no_prices() {
        let mut ar = MockAssetRepository::new();
        ar.expect_get_by_id()
            .times(1)
            .return_once(|_| Ok(Some(make_asset("asset-id", false))));
        let mut pr = MockAssetPriceRepository::new();
        pr.expect_get_all_for_asset()
            .times(1)
            .return_once(|_| Ok(vec![]));
        let svc = make_svc(ar, MockAssetCategoryRepository::new(), pr);
        let prices = svc.get_asset_prices("asset-id").await.unwrap();
        assert!(prices.is_empty());
    }

    // MKT-072 — get_asset_prices passes through whatever order price_repo returns
    #[tokio::test]
    async fn test_get_asset_prices_returns_all_records_sorted_date_descending() {
        let mut ar = MockAssetRepository::new();
        ar.expect_get_by_id()
            .times(1)
            .return_once(|_| Ok(Some(make_asset("asset-id", false))));
        let mut pr = MockAssetPriceRepository::new();
        pr.expect_get_all_for_asset().times(1).return_once(|_| {
            Ok(vec![
                make_price("asset-id", "2026-01-03", 130_000_000),
                make_price("asset-id", "2026-01-02", 120_000_000),
                make_price("asset-id", "2026-01-01", 100_000_000),
            ])
        });
        let svc = make_svc(ar, MockAssetCategoryRepository::new(), pr);
        let prices = svc.get_asset_prices("asset-id").await.unwrap();
        assert_eq!(prices.len(), 3);
        assert_eq!(prices[0].date, "2026-01-03");
        assert_eq!(prices[1].date, "2026-01-02");
        assert_eq!(prices[2].date, "2026-01-01");
        assert_eq!(prices[0].price, 130_000_000);
        assert_eq!(prices[1].price, 120_000_000);
        assert_eq!(prices[2].price, 100_000_000);
    }

    // MKT-072 — get_asset_prices calls price_repo with the requested asset_id
    #[tokio::test]
    async fn test_get_asset_prices_scoped_to_requested_asset() {
        let mut ar = MockAssetRepository::new();
        ar.expect_get_by_id()
            .withf(|id| id == "asset-a-id")
            .times(1)
            .return_once(|_| Ok(Some(make_asset("asset-a-id", false))));
        let mut pr = MockAssetPriceRepository::new();
        pr.expect_get_all_for_asset()
            .withf(|id| id == "asset-a-id")
            .times(1)
            .return_once(|_| Ok(vec![make_price("asset-a-id", "2026-01-01", 100_000_000)]));
        let svc = make_svc(ar, MockAssetCategoryRepository::new(), pr);
        let prices = svc.get_asset_prices("asset-a-id").await.unwrap();
        assert_eq!(prices.len(), 1);
        assert_eq!(prices[0].asset_id, "asset-a-id");
    }

    // -------------------------------------------------------------------------
    // update_asset_price (MKT-082, MKT-083, MKT-084, MKT-085)
    // -------------------------------------------------------------------------

    // MKT-082 — validation runs before any repo call; no mock expectations needed
    #[tokio::test]
    async fn test_update_asset_price_rejects_non_positive_price() {
        let svc = make_svc(
            MockAssetRepository::new(),
            MockAssetCategoryRepository::new(),
            MockAssetPriceRepository::new(),
        );
        let err = svc
            .update_asset_price("asset-id", "2026-01-01", "2026-01-01", 0.0)
            .await
            .unwrap_err();
        assert!(matches!(err, AssetError::NotPositive), "got: {err:?}");
    }

    // MKT-082 — non-finite check runs before micro conversion; no repo calls
    #[tokio::test]
    async fn test_update_asset_price_rejects_non_finite_price() {
        let svc = make_svc(
            MockAssetRepository::new(),
            MockAssetCategoryRepository::new(),
            MockAssetPriceRepository::new(),
        );
        let err = svc
            .update_asset_price("asset-id", "2026-01-01", "2026-01-01", f64::NAN)
            .await
            .unwrap_err();
        assert!(matches!(err, AssetError::NonFinite), "got: {err:?}");
    }

    // MKT-082 — future new_date rejected by AssetPrice::new before DB lookup
    #[tokio::test]
    async fn test_update_asset_price_rejects_future_date() {
        let svc = make_svc(
            MockAssetRepository::new(),
            MockAssetCategoryRepository::new(),
            MockAssetPriceRepository::new(),
        );
        let err = svc
            .update_asset_price("asset-id", "2026-01-01", "2099-12-31", 150.0)
            .await
            .unwrap_err();
        assert!(matches!(err, AssetError::DateInFuture), "got: {err:?}");
    }

    // AST-006 — update_asset_price rejects archived asset
    #[tokio::test]
    async fn test_update_asset_price_rejects_archived_asset() {
        let mut ar = MockAssetRepository::new();
        ar.expect_get_by_id()
            .times(1)
            .return_once(|_| Ok(Some(make_asset("archived-id", true))));
        let svc = make_svc(
            ar,
            MockAssetCategoryRepository::new(),
            MockAssetPriceRepository::new(),
        );
        let err = svc
            .update_asset_price("archived-id", "2026-01-01", "2026-01-01", 100.0)
            .await
            .unwrap_err();
        assert!(matches!(err, AssetError::Archived), "got: {err:?}");
    }

    // MKT-083 — returns NotFound when get_by_asset_and_date returns None
    #[tokio::test]
    async fn test_update_asset_price_returns_not_found_for_missing_record() {
        let mut pr = MockAssetPriceRepository::new();
        pr.expect_get_by_asset_and_date()
            .times(1)
            .return_once(|_, _| Ok(None));
        let svc = make_svc(
            ar_with_writable_asset("asset-id"),
            MockAssetCategoryRepository::new(),
            pr,
        );
        let err = svc
            .update_asset_price("asset-id", "2026-01-01", "2026-01-01", 100.0)
            .await
            .unwrap_err();
        assert!(
            matches!(
                &err,
                AssetError::PriceNotFound { asset_id, date }
                    if asset_id == "asset-id" && date == "2026-01-01"
            ),
            "got: {err:?}"
        );
    }

    // MKT-083 — same original_date and new_date: service calls upsert (not replace_atomic)
    #[tokio::test]
    async fn test_update_asset_price_same_date_updates_price_in_place() {
        let mut pr = MockAssetPriceRepository::new();
        pr.expect_get_by_asset_and_date()
            .times(1)
            .return_once(|_, _| Ok(Some(make_price("asset-id", "2026-01-01", 100_000_000))));
        pr.expect_upsert()
            .withf(|p| p.date == "2026-01-01" && p.price == 150_000_000)
            .times(1)
            .return_once(|_| Ok(()));
        let svc = make_svc(
            ar_with_writable_asset("asset-id"),
            MockAssetCategoryRepository::new(),
            pr,
        );
        svc.update_asset_price("asset-id", "2026-01-01", "2026-01-01", 150.0)
            .await
            .unwrap();
    }

    // MKT-084 — different dates: service calls replace_atomic with original_date and new price
    #[tokio::test]
    async fn test_update_asset_price_date_change_deletes_old_and_upserts_new() {
        let mut pr = MockAssetPriceRepository::new();
        pr.expect_get_by_asset_and_date()
            .times(1)
            .return_once(|_, _| Ok(Some(make_price("asset-id", "2026-01-01", 100_000_000))));
        pr.expect_replace_atomic()
            .withf(|id, orig, new_p| {
                id == "asset-id"
                    && orig == "2026-01-01"
                    && new_p.date == "2026-01-02"
                    && new_p.price == 110_000_000
            })
            .times(1)
            .return_once(|_, _, _| Ok(()));
        let svc = make_svc(
            ar_with_writable_asset("asset-id"),
            MockAssetCategoryRepository::new(),
            pr,
        );
        svc.update_asset_price("asset-id", "2026-01-01", "2026-01-02", 110.0)
            .await
            .unwrap();
    }

    // MKT-084 — date change always calls replace_atomic regardless of whether target date exists
    #[tokio::test]
    async fn test_update_asset_price_date_change_overwrites_existing_target_date() {
        let mut pr = MockAssetPriceRepository::new();
        pr.expect_get_by_asset_and_date()
            .times(1)
            .return_once(|_, _| Ok(Some(make_price("asset-id", "2026-01-01", 100_000_000))));
        pr.expect_replace_atomic()
            .withf(|id, orig, new_p| {
                id == "asset-id"
                    && orig == "2026-01-01"
                    && new_p.date == "2026-01-02"
                    && new_p.price == 200_000_000
            })
            .times(1)
            .return_once(|_, _, _| Ok(()));
        let svc = make_svc(
            ar_with_writable_asset("asset-id"),
            MockAssetCategoryRepository::new(),
            pr,
        );
        svc.update_asset_price("asset-id", "2026-01-01", "2026-01-02", 200.0)
            .await
            .unwrap();
    }

    // MKT-085 — publishes AssetPriceUpdated after a successful update
    #[tokio::test]
    async fn test_update_asset_price_publishes_asset_price_updated_event() {
        let bus = Arc::new(SideEffectEventBus::new());
        let mut rx = bus.subscribe();
        let mut pr = MockAssetPriceRepository::new();
        pr.expect_get_by_asset_and_date()
            .times(1)
            .return_once(|_, _| Ok(Some(make_price("asset-id", "2026-01-01", 100_000_000))));
        pr.expect_upsert().times(1).return_once(|_| Ok(()));
        let svc = make_svc(
            ar_with_writable_asset("asset-id"),
            MockAssetCategoryRepository::new(),
            pr,
        )
        .with_event_bus(bus);
        svc.update_asset_price("asset-id", "2026-01-01", "2026-01-01", 150.0)
            .await
            .unwrap();
        let event = rx.drain().pop().expect("event not received within 200ms");
        assert_eq!(event, Event::AssetPriceUpdated);
    }

    // -------------------------------------------------------------------------
    // delete_asset_price (MKT-090, MKT-091)
    // -------------------------------------------------------------------------

    // AST-006 — delete_asset_price rejects archived asset
    #[tokio::test]
    async fn test_delete_asset_price_rejects_archived_asset() {
        let mut ar = MockAssetRepository::new();
        ar.expect_get_by_id()
            .times(1)
            .return_once(|_| Ok(Some(make_asset("archived-id", true))));
        let svc = make_svc(
            ar,
            MockAssetCategoryRepository::new(),
            MockAssetPriceRepository::new(),
        );
        let err = svc
            .delete_asset_price("archived-id", "2026-01-01")
            .await
            .unwrap_err();
        assert!(matches!(err, AssetError::Archived), "got: {err:?}");
    }

    // MKT-090 — returns NotFound when get_by_asset_and_date returns None
    #[tokio::test]
    async fn delete_asset_price_returns_not_found_for_missing_record() {
        let mut pr = MockAssetPriceRepository::new();
        pr.expect_get_by_asset_and_date()
            .times(1)
            .return_once(|_, _| Ok(None));
        let svc = make_svc(
            ar_with_writable_asset("asset-id"),
            MockAssetCategoryRepository::new(),
            pr,
        );
        let err = svc
            .delete_asset_price("asset-id", "2026-01-01")
            .await
            .unwrap_err();
        assert!(
            matches!(
                &err,
                AssetError::PriceNotFound { asset_id, date }
                    if asset_id == "asset-id" && date == "2026-01-01"
            ),
            "got: {err:?}"
        );
    }

    // MKT-090 — calls price_repo.delete with the correct (asset_id, date) after existence check
    #[tokio::test]
    async fn delete_asset_price_removes_the_record() {
        let mut pr = MockAssetPriceRepository::new();
        pr.expect_get_by_asset_and_date()
            .times(1)
            .return_once(|_, _| Ok(Some(make_price("asset-id", "2026-01-01", 100_000_000))));
        pr.expect_delete()
            .withf(|id, date| id == "asset-id" && date == "2026-01-01")
            .times(1)
            .return_once(|_, _| Ok(()));
        let svc = make_svc(
            ar_with_writable_asset("asset-id"),
            MockAssetCategoryRepository::new(),
            pr,
        );
        svc.delete_asset_price("asset-id", "2026-01-01")
            .await
            .unwrap();
    }

    // MKT-091 — publishes AssetPriceUpdated after a successful delete
    #[tokio::test]
    async fn delete_asset_price_publishes_asset_price_updated_event() {
        let bus = Arc::new(SideEffectEventBus::new());
        let mut rx = bus.subscribe();
        let mut pr = MockAssetPriceRepository::new();
        pr.expect_get_by_asset_and_date()
            .times(1)
            .return_once(|_, _| Ok(Some(make_price("asset-id", "2026-01-01", 100_000_000))));
        pr.expect_delete().times(1).return_once(|_, _| Ok(()));
        let svc = make_svc(
            ar_with_writable_asset("asset-id"),
            MockAssetCategoryRepository::new(),
            pr,
        )
        .with_event_bus(bus);
        svc.delete_asset_price("asset-id", "2026-01-01")
            .await
            .unwrap();
        let event = rx.drain().pop().expect("event not received within 200ms");
        assert_eq!(event, Event::AssetPriceUpdated);
    }

    // -------------------------------------------------------------------------
    // Asset price — infra-translation coverage (gold rule)
    // -------------------------------------------------------------------------

    fn db_err() -> anyhow::Error {
        anyhow::anyhow!("simulated database failure")
    }

    // record_asset_price translates raw asset_repo failure → DatabaseError on the asset leaf
    #[tokio::test]
    async fn record_asset_price_translates_asset_repo_failure_to_database_error() {
        let mut ar = MockAssetRepository::new();
        ar.expect_get_by_id()
            .times(1)
            .return_once(|_| Err(db_err()));
        let svc = make_svc(
            ar,
            MockAssetCategoryRepository::new(),
            MockAssetPriceRepository::new(),
        );
        let err = svc
            .record_asset_price("asset-id", "2026-01-01", 100.0)
            .await
            .unwrap_err();
        assert!(matches!(err, AssetError::DatabaseError), "got: {err:?}");
    }

    // record_asset_price translates raw price_repo upsert failure → DatabaseError on the price leaf
    #[tokio::test]
    async fn record_asset_price_translates_price_repo_failure_to_database_error() {
        let mut ar = MockAssetRepository::new();
        ar.expect_get_by_id()
            .times(1)
            .return_once(|_| Ok(Some(make_asset("asset-id", false))));
        let mut pr = MockAssetPriceRepository::new();
        pr.expect_upsert().times(1).return_once(|_| Err(db_err()));
        let svc = make_svc(ar, MockAssetCategoryRepository::new(), pr);
        let err = svc
            .record_asset_price("asset-id", "2026-01-01", 150.0)
            .await
            .unwrap_err();
        assert!(matches!(err, AssetError::DatabaseError), "got: {err:?}");
    }

    // get_asset_prices translates raw price_repo get_all failure → DatabaseError
    #[tokio::test]
    async fn get_asset_prices_translates_price_repo_failure_to_database_error() {
        let mut ar = MockAssetRepository::new();
        ar.expect_get_by_id()
            .times(1)
            .return_once(|_| Ok(Some(make_asset("asset-id", false))));
        let mut pr = MockAssetPriceRepository::new();
        pr.expect_get_all_for_asset()
            .times(1)
            .return_once(|_| Err(db_err()));
        let svc = make_svc(ar, MockAssetCategoryRepository::new(), pr);
        let err = svc.get_asset_prices("asset-id").await.unwrap_err();
        assert!(matches!(err, AssetError::DatabaseError), "got: {err:?}");
    }

    // update_asset_price (different dates) translates raw replace_atomic failure → DatabaseError
    #[tokio::test]
    async fn update_asset_price_translates_replace_atomic_failure_to_database_error() {
        let mut pr = MockAssetPriceRepository::new();
        pr.expect_get_by_asset_and_date()
            .times(1)
            .return_once(|_, _| Ok(Some(make_price("asset-id", "2026-01-01", 100_000_000))));
        pr.expect_replace_atomic()
            .times(1)
            .return_once(|_, _, _| Err(db_err()));
        let svc = make_svc(
            ar_with_writable_asset("asset-id"),
            MockAssetCategoryRepository::new(),
            pr,
        );
        let err = svc
            .update_asset_price("asset-id", "2026-01-01", "2026-01-02", 110.0)
            .await
            .unwrap_err();
        assert!(matches!(err, AssetError::DatabaseError), "got: {err:?}");
    }

    // delete_asset_price translates raw price_repo delete failure → DatabaseError
    #[tokio::test]
    async fn delete_asset_price_translates_repo_failure_to_database_error() {
        let mut pr = MockAssetPriceRepository::new();
        pr.expect_get_by_asset_and_date()
            .times(1)
            .return_once(|_, _| Ok(Some(make_price("asset-id", "2026-01-01", 100_000_000))));
        pr.expect_delete()
            .times(1)
            .return_once(|_, _| Err(db_err()));
        let svc = make_svc(
            ar_with_writable_asset("asset-id"),
            MockAssetCategoryRepository::new(),
            pr,
        );
        let err = svc
            .delete_asset_price("asset-id", "2026-01-01")
            .await
            .unwrap_err();
        assert!(matches!(err, AssetError::DatabaseError), "got: {err:?}");
    }

    // update_asset_price surfaces InvalidDateFormat for a malformed new_date,
    // echoing the offending input on the wire (boyscout: previously surfaced as opaque Unknown).
    #[tokio::test]
    async fn update_asset_price_surfaces_invalid_date_format() {
        let svc = make_svc(
            MockAssetRepository::new(),
            MockAssetCategoryRepository::new(),
            MockAssetPriceRepository::new(),
        );
        let err = svc
            .update_asset_price("asset-id", "2026-01-01", "not-a-date", 100.0)
            .await
            .unwrap_err();
        assert!(
            matches!(
                &err,
                AssetError::InvalidDateFormat { date }
                    if date == "not-a-date"
            ),
            "got: {err:?}"
        );
    }

    // ── Mock-based unit tests for event bus branches and error paths ──────────

    #[tokio::test]
    async fn update_asset_returns_archived_error() {
        let archived_asset = make_asset("a-id", true);
        let mut ar = MockAssetRepository::new();
        ar.expect_get_by_id()
            .return_once(move |_| Ok(Some(archived_asset)));
        let mut cr = MockAssetCategoryRepository::new();
        cr.expect_get_by_id()
            .return_once(|_| Ok(Some(make_category())));
        let svc = make_svc(ar, cr, MockAssetPriceRepository::new());

        let err = svc
            .update_asset(UpdateAssetDTO {
                kind: None,
                asset_id: "a-id".to_string(),
                name: "New".to_string(),
                reference: "REF".to_string(),
                isin: None,
                class: AssetClass::Cash,
                currency: "USD".to_string(),
                risk_level: 1,
                category_id: SYSTEM_CATEGORY_ID.to_string(),
                exchange: None,
                interest_bearing: false,
            })
            .await
            .unwrap_err();

        assert!(
            matches!(&err, AssetError::Archived),
            "expected Archived, got: {err}"
        );
    }

    #[tokio::test]
    async fn update_asset_returns_category_not_found() {
        let active_asset = make_asset("a-id", false);
        let mut ar = MockAssetRepository::new();
        ar.expect_get_by_id()
            .return_once(move |_| Ok(Some(active_asset)));
        let mut cr = MockAssetCategoryRepository::new();
        cr.expect_get_by_id().return_once(|_| Ok(None));
        let svc = make_svc(ar, cr, MockAssetPriceRepository::new());

        let err = svc
            .update_asset(UpdateAssetDTO {
                kind: None,
                asset_id: "a-id".to_string(),
                name: "New".to_string(),
                reference: "REF".to_string(),
                isin: None,
                class: AssetClass::Cash,
                currency: "USD".to_string(),
                risk_level: 1,
                category_id: "missing-cat".to_string(),
                exchange: None,
                interest_bearing: false,
            })
            .await
            .unwrap_err();

        assert!(
            matches!(&err, AssetError::CategoryNotFound { .. }),
            "expected AssetError::CategoryNotFound, got: {err:?}"
        );
    }

    #[tokio::test]
    async fn test_archive_asset_emits_event_when_bus_present() {
        let mut ar = MockAssetRepository::new();
        ar.expect_get_by_id()
            .return_once(|_| Ok(Some(make_asset("a-id", false))));
        ar.expect_archive().times(1).return_once(|_| Ok(()));
        let bus = Arc::new(SideEffectEventBus::new());
        let mut rx = bus.subscribe();
        let svc = make_svc(
            ar,
            MockAssetCategoryRepository::new(),
            MockAssetPriceRepository::new(),
        )
        .with_event_bus(Arc::clone(&bus));

        svc.archive_asset("a-id").await.unwrap();

        let event = rx.drain().pop().expect("the event fired");
        assert_eq!(event, Event::AssetUpdated);
    }

    #[tokio::test]
    async fn test_unarchive_asset_emits_event_when_bus_present() {
        let mut ar = MockAssetRepository::new();
        ar.expect_get_by_id()
            .return_once(|_| Ok(Some(make_asset("a-id", true))));
        ar.expect_unarchive().times(1).return_once(|_| Ok(()));
        let bus = Arc::new(SideEffectEventBus::new());
        let mut rx = bus.subscribe();
        let svc = make_svc(
            ar,
            MockAssetCategoryRepository::new(),
            MockAssetPriceRepository::new(),
        )
        .with_event_bus(Arc::clone(&bus));

        svc.unarchive_asset("a-id").await.unwrap();

        let event = rx.drain().pop().expect("the event fired");
        assert_eq!(event, Event::AssetUpdated);
    }

    #[tokio::test]
    async fn test_delete_asset_emits_event_when_bus_present() {
        let mut ar = MockAssetRepository::new();
        ar.expect_get_by_id()
            .return_once(|_| Ok(Some(make_asset("a-id", false))));
        ar.expect_delete().times(1).return_once(|_| Ok(()));
        let bus = Arc::new(SideEffectEventBus::new());
        let mut rx = bus.subscribe();
        let svc = make_svc(
            ar,
            MockAssetCategoryRepository::new(),
            MockAssetPriceRepository::new(),
        )
        .with_event_bus(Arc::clone(&bus));

        svc.delete_asset("a-id").await.unwrap();

        let event = rx.drain().pop().expect("the event fired");
        assert_eq!(event, Event::AssetUpdated);
    }

    // CSH-016 — update_asset rejects a system Cash Asset
    #[tokio::test]
    async fn test_update_asset_rejects_cash_asset() {
        let mut ar = MockAssetRepository::new();
        ar.expect_get_by_id()
            .return_once(|_| Ok(Some(make_cash_asset("system-cash-USD"))));
        let mut cr = MockAssetCategoryRepository::new();
        cr.expect_get_by_id()
            .return_once(|_| Ok(Some(make_category())));
        let svc = make_svc(ar, cr, MockAssetPriceRepository::new());

        let err = svc
            .update_asset(UpdateAssetDTO {
                kind: None,
                asset_id: "system-cash-USD".to_string(),
                name: "Renamed".to_string(),
                reference: "USD".to_string(),
                isin: None,
                class: AssetClass::Cash,
                currency: "USD".to_string(),
                risk_level: 1,
                category_id: SYSTEM_CATEGORY_ID.to_string(),
                exchange: None,
                interest_bearing: false,
            })
            .await
            .unwrap_err();
        assert!(
            matches!(&err, AssetError::CashAssetNotEditable),
            "got: {err}"
        );
    }

    // CSH-016 — archive_asset rejects a system Cash Asset
    #[tokio::test]
    async fn test_archive_asset_rejects_cash_asset() {
        let mut ar = MockAssetRepository::new();
        ar.expect_get_by_id()
            .return_once(|_| Ok(Some(make_cash_asset("system-cash-USD"))));
        let svc = make_svc(
            ar,
            MockAssetCategoryRepository::new(),
            MockAssetPriceRepository::new(),
        );

        let err = svc.archive_asset("system-cash-USD").await.unwrap_err();
        assert!(
            matches!(&err, AssetError::CashAssetNotEditable),
            "got: {err}"
        );
    }

    // CSH-016 — unarchive_asset rejects a system Cash Asset
    #[tokio::test]
    async fn test_unarchive_asset_rejects_cash_asset() {
        let mut ar = MockAssetRepository::new();
        ar.expect_get_by_id()
            .return_once(|_| Ok(Some(make_cash_asset("system-cash-USD"))));
        let svc = make_svc(
            ar,
            MockAssetCategoryRepository::new(),
            MockAssetPriceRepository::new(),
        );

        let err = svc.unarchive_asset("system-cash-USD").await.unwrap_err();
        assert!(
            matches!(&err, AssetError::CashAssetNotEditable),
            "got: {err}"
        );
    }

    // CSH-016 — delete_asset rejects a system Cash Asset
    #[tokio::test]
    async fn test_delete_asset_rejects_cash_asset() {
        let mut ar = MockAssetRepository::new();
        ar.expect_get_by_id()
            .return_once(|_| Ok(Some(make_cash_asset("system-cash-USD"))));
        let svc = make_svc(
            ar,
            MockAssetCategoryRepository::new(),
            MockAssetPriceRepository::new(),
        );

        let err = svc.delete_asset("system-cash-USD").await.unwrap_err();
        assert!(
            matches!(&err, AssetError::CashAssetNotEditable),
            "got: {err}"
        );
    }

    // CSH-016 — archive_asset surfaces NotFound when the id is unknown
    #[tokio::test]
    async fn test_archive_asset_returns_not_found_for_unknown_id() {
        let mut ar = MockAssetRepository::new();
        ar.expect_get_by_id().return_once(|_| Ok(None));
        let svc = make_svc(
            ar,
            MockAssetCategoryRepository::new(),
            MockAssetPriceRepository::new(),
        );

        let err = svc.archive_asset("missing").await.unwrap_err();
        assert!(
            matches!(&err, AssetError::AssetNotFound { .. }),
            "got: {err}"
        );
    }

    #[tokio::test]
    async fn test_create_category_emits_event_when_bus_present() {
        let mut cr = MockAssetCategoryRepository::new();
        cr.expect_find_by_name().times(1).return_once(|_| Ok(None));
        cr.expect_create().times(1).return_once(Ok);
        let bus = Arc::new(SideEffectEventBus::new());
        let mut rx = bus.subscribe();
        let svc = make_svc(
            MockAssetRepository::new(),
            cr,
            MockAssetPriceRepository::new(),
        )
        .with_event_bus(Arc::clone(&bus));

        svc.create_category("NewCat").await.unwrap();

        let event = rx.drain().pop().expect("the event fired");
        assert_eq!(event, Event::CategoryUpdated);
    }

    #[tokio::test]
    async fn test_update_category_emits_event_when_bus_present() {
        let mut cr = MockAssetCategoryRepository::new();
        cr.expect_get_by_id().times(1).return_once(|_| {
            Ok(Some(AssetCategory::from_storage(
                "some-id".to_string(),
                "Old".to_string(),
            )))
        });
        cr.expect_find_by_name().times(1).return_once(|_| Ok(None));
        cr.expect_update().times(1).return_once(Ok);
        let bus = Arc::new(SideEffectEventBus::new());
        let mut rx = bus.subscribe();
        let svc = make_svc(
            MockAssetRepository::new(),
            cr,
            MockAssetPriceRepository::new(),
        )
        .with_event_bus(Arc::clone(&bus));

        svc.update_category("some-id", "Updated").await.unwrap();

        let event = rx.drain().pop().expect("the event fired");
        assert_eq!(event, Event::CategoryUpdated);
    }

    #[tokio::test]
    async fn test_delete_category_emits_event_when_bus_present() {
        let mut cr = MockAssetCategoryRepository::new();
        cr.expect_get_by_id().times(1).return_once(|_| {
            Ok(Some(AssetCategory::from_storage(
                "cat-id".to_string(),
                "Bonds".to_string(),
            )))
        });
        cr.expect_reassign_assets_and_delete()
            .times(1)
            .return_once(|_, _| Ok(()));
        let bus = Arc::new(SideEffectEventBus::new());
        let mut rx = bus.subscribe();
        let svc = make_svc(
            MockAssetRepository::new(),
            cr,
            MockAssetPriceRepository::new(),
        )
        .with_event_bus(Arc::clone(&bus));

        svc.delete_category("some-cat-id").await.unwrap();

        let event = rx.drain().pop().expect("the event fired");
        assert_eq!(event, Event::CategoryUpdated);
    }

    // -------------------------------------------------------------------------
    // Category CRUD typed-error coverage (PR 6 — first PR enforcing the new
    // gold infra-translation rule: per-BC `*ApplicationError::DatabaseError`
    // with no `hint` payload; full diagnostic preserved server-side via
    // `tracing::error!` only.)
    // -------------------------------------------------------------------------

    #[derive(Debug, thiserror::Error)]
    #[error("simulated DB failure")]
    struct SimulatedDbError;

    // PR 6 — create_category surfaces find_by_name repo failure as
    // AssetError::DatabaseError (no payload — diagnostic stays
    // in tracing). Exercises the typed-error contract for the uniqueness
    // pre-check failure path.
    #[tokio::test]
    async fn test_create_category_returns_database_error_when_find_by_name_fails() {
        let mut cr = MockAssetCategoryRepository::new();
        cr.expect_find_by_name()
            .times(1)
            .return_once(|_| Err(SimulatedDbError.into()));
        let svc = make_svc(
            MockAssetRepository::new(),
            cr,
            MockAssetPriceRepository::new(),
        );
        let err = svc.create_category("anything").await.unwrap_err();
        assert!(matches!(err, AssetError::DatabaseError), "got: {err:?}");
    }

    // PR 6 — update_category surfaces get_by_id Ok(None) as a typed
    // application-class NotFound carrying the requested ID. Distinct from the
    // get_by_id Err path (which becomes DatabaseError).
    #[tokio::test]
    async fn test_update_category_returns_not_found_when_aggregate_missing() {
        let mut cr = MockAssetCategoryRepository::new();
        cr.expect_get_by_id().times(1).return_once(|_| Ok(None));
        let svc = make_svc(
            MockAssetRepository::new(),
            cr,
            MockAssetPriceRepository::new(),
        );
        let err = svc
            .update_category("missing-id", "Anything")
            .await
            .unwrap_err();
        assert!(
            matches!(
                &err,
                AssetError::CategoryNotFound { id }
                    if id == "missing-id"
            ),
            "got: {err:?}"
        );
    }

    // PR 6 — delete_category surfaces reassign_assets_and_delete repo failure
    // as DatabaseError. Distinct from the get_by_id Ok(None) path (NotFound)
    // and the ensure_deletable path (Validation::SystemProtected).
    #[tokio::test]
    async fn test_delete_category_returns_database_error_when_reassign_fails() {
        let mut cr = MockAssetCategoryRepository::new();
        cr.expect_get_by_id().times(1).return_once(|_| {
            Ok(Some(AssetCategory::from_storage(
                "some-id".to_string(),
                "Bonds".to_string(),
            )))
        });
        cr.expect_reassign_assets_and_delete()
            .times(1)
            .return_once(|_, _| Err(SimulatedDbError.into()));
        let svc = make_svc(
            MockAssetRepository::new(),
            cr,
            MockAssetPriceRepository::new(),
        );
        let err = svc.delete_category("some-id").await.unwrap_err();
        assert!(matches!(err, AssetError::DatabaseError), "got: {err:?}");
    }

    // -------------------------------------------------------------------------
    // Asset CRUD typed-error coverage (PR 7)
    // -------------------------------------------------------------------------

    // create_asset surfaces asset_repo.create failure as DatabaseError after
    // category lookup succeeds. Distinct path from the category-side
    // DatabaseError covered above.
    #[tokio::test]
    async fn test_create_asset_returns_database_error_when_repo_create_fails() {
        let mut cr = MockAssetCategoryRepository::new();
        cr.expect_get_by_id()
            .return_once(|_| Ok(Some(make_category())));
        let mut ar = MockAssetRepository::new();
        ar.expect_get_all_including_archived()
            .returning(|| Ok(vec![]));
        ar.expect_create()
            .return_once(|_| Err(SimulatedDbError.into()));
        let svc = make_svc(ar, cr, MockAssetPriceRepository::new());
        let err = svc.create_asset(base_dto("Bond")).await.unwrap_err();
        assert!(matches!(err, AssetError::DatabaseError), "got: {err:?}");
    }

    // load_asset_for_crud surfaces Ok(None) as typed NotFound carrying the ID.
    // Exercised through archive_asset (the simplest write that hits the helper).
    #[tokio::test]
    async fn test_archive_asset_returns_not_found_with_id() {
        let mut ar = MockAssetRepository::new();
        ar.expect_get_by_id().return_once(|_| Ok(None));
        let svc = make_svc(
            ar,
            MockAssetCategoryRepository::new(),
            MockAssetPriceRepository::new(),
        );
        let err = svc.archive_asset("missing-id").await.unwrap_err();
        assert!(
            matches!(
                &err,
                AssetError::AssetNotFound { id }
                    if id == "missing-id"
            ),
            "got: {err:?}"
        );
    }

    // delete_asset surfaces asset_repo.delete failure as DatabaseError after
    // the ensure_user_managed invariant passes.
    #[tokio::test]
    async fn test_delete_asset_returns_database_error_when_repo_delete_fails() {
        let asset = make_asset("some-id", false);
        let mut ar = MockAssetRepository::new();
        ar.expect_get_by_id().return_once(move |_| Ok(Some(asset)));
        ar.expect_delete()
            .return_once(|_| Err(SimulatedDbError.into()));
        let svc = make_svc(
            ar,
            MockAssetCategoryRepository::new(),
            MockAssetPriceRepository::new(),
        );
        let err = svc.delete_asset("some-id").await.unwrap_err();
        assert!(matches!(err, AssetError::DatabaseError), "got: {err:?}");
    }

    // load_asset_for_crud surfaces a get_by_id repo error (distinct from
    // Ok(None) → NotFound) as DatabaseError. Exercised through archive_asset
    // (the simplest write that hits the helper).
    #[tokio::test]
    async fn test_archive_asset_returns_database_error_when_load_fails() {
        let mut ar = MockAssetRepository::new();
        ar.expect_get_by_id()
            .return_once(|_| Err(SimulatedDbError.into()));
        let svc = make_svc(
            ar,
            MockAssetCategoryRepository::new(),
            MockAssetPriceRepository::new(),
        );
        let err = svc.archive_asset("some-id").await.unwrap_err();
        assert!(matches!(err, AssetError::DatabaseError), "got: {err:?}");
    }

    // -------------------------------------------------------------------------
    // record_daily_closes (SPF-030/031/032/034)
    // -------------------------------------------------------------------------

    // SPF-034 — each DatedClose is upserted with source=YahooFinance; the
    // returned count matches the number of entries written.
    #[tokio::test]
    async fn record_daily_closes_upserts_each_entry_with_yahoo_finance_source() {
        let mut pr = MockAssetPriceRepository::new();
        pr.expect_upsert()
            .withf(|p| {
                p.asset_id == "asset-id"
                    && p.source == AssetPriceSource::YahooFinance
                    && (p.date == "2026-06-08" || p.date == "2026-06-09")
            })
            .times(2)
            .returning(|_| Ok(()));
        let svc = make_svc(
            MockAssetRepository::new(),
            MockAssetCategoryRepository::new(),
            pr,
        );
        let count = svc
            .record_daily_closes(
                "asset-id",
                vec![
                    DatedClose {
                        date: "2026-06-08".to_string(),
                        price: 290_000_000,
                    },
                    DatedClose {
                        date: "2026-06-09".to_string(),
                        price: 291_000_000,
                    },
                ],
            )
            .await
            .unwrap();
        assert_eq!(count, 2, "SPF-050 relies on this count for updated_count");
    }

    // MKT-021 / SYN-034 — a close past what every device reads is skipped, not stored, by
    // the daily closes and by the backfill; the others are written.
    #[tokio::test]
    async fn a_close_past_the_limit_is_skipped() {
        use crate::shared::domain::amount::LARGEST_AMOUNT;
        let closes = || {
            vec![
                DatedClose {
                    date: "2026-06-08".to_string(),
                    price: LARGEST_AMOUNT + 1,
                },
                DatedClose {
                    date: "2026-06-09".to_string(),
                    price: LARGEST_AMOUNT,
                },
            ]
        };
        let mut pr = MockAssetPriceRepository::new();
        pr.expect_get_all_for_asset().return_once(|_| Ok(vec![]));
        pr.expect_upsert()
            .withf(|p| p.date == "2026-06-09" && p.price == LARGEST_AMOUNT)
            .times(2)
            .returning(|_| Ok(()));
        let svc = make_svc(
            MockAssetRepository::new(),
            MockAssetCategoryRepository::new(),
            pr,
        );

        let daily = svc.record_daily_closes("asset-id", closes()).await;
        let filled = svc.record_missing_daily_closes("asset-id", closes()).await;

        assert_eq!(daily.expect("the daily closes"), 1);
        assert_eq!(filled.expect("the backfill").written, 1);
    }

    // SPF-032 — an empty series (all days absent — non-trading days) writes
    // nothing and returns Ok(0); this is not a skip or an error.
    #[tokio::test]
    async fn record_daily_closes_with_empty_series_writes_nothing() {
        let mut pr = MockAssetPriceRepository::new();
        pr.expect_upsert().times(0);
        let svc = make_svc(
            MockAssetRepository::new(),
            MockAssetCategoryRepository::new(),
            pr,
        );
        let count = svc.record_daily_closes("asset-id", vec![]).await.unwrap();
        assert_eq!(count, 0);
    }

    // A per-write repository failure surfaces as the typed DatabaseError.
    #[tokio::test]
    async fn record_daily_closes_surfaces_database_error_on_upsert_failure() {
        let mut pr = MockAssetPriceRepository::new();
        pr.expect_upsert()
            .return_once(|_| Err(SimulatedDbError.into()));
        let svc = make_svc(
            MockAssetRepository::new(),
            MockAssetCategoryRepository::new(),
            pr,
        );
        let err = svc
            .record_daily_closes(
                "asset-id",
                vec![DatedClose {
                    date: "2026-06-08".to_string(),
                    price: 290_000_000,
                }],
            )
            .await
            .unwrap_err();
        assert!(matches!(err, AssetError::DatabaseError), "got: {err:?}");
    }

    fn backfill_close(date: &str) -> DatedClose {
        DatedClose {
            date: date.to_string(),
            price: 100_000_000,
        }
    }

    // MKT-192/194 — only the dates with no recorded price are written, whatever the
    // recorded price's source; the others are counted as skipped.
    #[tokio::test]
    async fn record_missing_daily_closes_writes_only_the_dates_without_a_price() {
        let mut pr = MockAssetPriceRepository::new();
        pr.expect_get_all_for_asset().times(1).return_once(|_| {
            Ok(vec![AssetPrice::restore(
                "asset-id".to_string(),
                "2026-06-09".to_string(),
                50_000_000,
                AssetPriceSource::Manual,
            )])
        });
        pr.expect_upsert()
            .withf(|p| {
                p.asset_id == "asset-id"
                    && p.source == AssetPriceSource::YahooFinance
                    && (p.date == "2026-06-08" || p.date == "2026-06-10")
            })
            .times(2)
            .returning(|_| Ok(()));
        let svc = make_svc(
            MockAssetRepository::new(),
            MockAssetCategoryRepository::new(),
            pr,
        );

        let fill = svc
            .record_missing_daily_closes(
                "asset-id",
                vec![
                    backfill_close("2026-06-08"),
                    backfill_close("2026-06-09"),
                    backfill_close("2026-06-10"),
                ],
            )
            .await
            .unwrap();

        assert_eq!(
            fill,
            PriceHistoryBackfillOutcome {
                written: 2,
                already_priced: 1
            }
        );
    }

    // MKT-194 — a backfill that wrote at least one close publishes AssetPriceUpdated.
    #[tokio::test]
    async fn record_missing_daily_closes_publishes_when_a_close_was_written() {
        let bus = Arc::new(SideEffectEventBus::new());
        let mut rx = bus.subscribe();
        let mut pr = MockAssetPriceRepository::new();
        pr.expect_get_all_for_asset().return_once(|_| Ok(vec![]));
        pr.expect_upsert().times(1).returning(|_| Ok(()));
        let svc = make_svc(
            MockAssetRepository::new(),
            MockAssetCategoryRepository::new(),
            pr,
        )
        .with_event_bus(bus);

        svc.record_missing_daily_closes("asset-id", vec![backfill_close("2026-06-08")])
            .await
            .unwrap();

        let event = rx.drain().pop().expect("event not received within 200ms");
        assert_eq!(event, Event::AssetPriceUpdated);
    }

    // MKT-194 — a backfill that wrote nothing publishes nothing. The test above
    // proves the same bus wiring does deliver the event when a close is written.
    #[tokio::test]
    async fn record_missing_daily_closes_publishes_nothing_when_every_date_had_a_price() {
        let bus = Arc::new(SideEffectEventBus::new());
        let mut rx = bus.subscribe();
        let mut pr = MockAssetPriceRepository::new();
        pr.expect_get_all_for_asset().return_once(|_| {
            Ok(vec![AssetPrice::restore(
                "asset-id".to_string(),
                "2026-06-08".to_string(),
                50_000_000,
                AssetPriceSource::YahooFinance,
            )])
        });
        pr.expect_upsert().times(0);
        let svc = make_svc(
            MockAssetRepository::new(),
            MockAssetCategoryRepository::new(),
            pr,
        )
        .with_event_bus(bus);

        let fill = svc
            .record_missing_daily_closes("asset-id", vec![backfill_close("2026-06-08")])
            .await
            .unwrap();

        assert_eq!(
            fill,
            PriceHistoryBackfillOutcome {
                written: 0,
                already_priced: 1
            }
        );
        assert!(
            rx.drain().is_empty(),
            "no event may be published when nothing was written"
        );
    }

    // A price listing failure surfaces as DatabaseError before any write.
    #[tokio::test]
    async fn record_missing_daily_closes_surfaces_a_listing_failure() {
        let mut pr = MockAssetPriceRepository::new();
        pr.expect_get_all_for_asset()
            .return_once(|_| Err(SimulatedDbError.into()));
        pr.expect_upsert().times(0);
        let svc = make_svc(
            MockAssetRepository::new(),
            MockAssetCategoryRepository::new(),
            pr,
        );

        let err = svc
            .record_missing_daily_closes("asset-id", vec![backfill_close("2026-06-08")])
            .await
            .unwrap_err();

        assert!(matches!(err, AssetError::DatabaseError), "got: {err:?}");
    }

    // -------------------------------------------------------------------------
    // CFR-017 — apply entry points bypass entry guards
    // -------------------------------------------------------------------------

    use crate::shared::domain::{LogicalTimestamp, Origin, Rank, RecordKind};

    fn incoming_rank(device_id: &str, timestamp: u64) -> Rank {
        Rank {
            origin: Origin::User,
            logical_timestamp: LogicalTimestamp::new(timestamp),
            device_id: device_id.to_string(),
        }
    }

    // CFR-017 — apply_asset writes an archived incoming asset verbatim; no entry guard
    // (e.g. "cannot edit an archived asset") ever runs.
    /// A connection the apply entry points write through (SYN-065) — the repositories
    /// behind them are mocked, so the connection itself is never touched.
    async fn apply_conn() -> sqlx::pool::PoolConnection<sqlx::Sqlite> {
        sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .expect("test pool")
            .acquire()
            .await
            .expect("connection")
    }

    // CFR-017 — apply_asset writes the incoming content verbatim, archived flag included,
    // through the repository's apply write: no create/update guard runs.
    #[tokio::test]
    async fn apply_asset_writes_an_archived_asset_verbatim() {
        let mut ar = MockAssetRepository::new();
        ar.expect_apply_asset()
            .withf(|_, asset, rank| {
                asset.id == "asset-from-laptop" && asset.is_archived && rank.device_id == "laptop"
            })
            .times(1)
            .returning(|_, _, _| Ok(()));
        let svc = make_svc(
            ar,
            MockAssetCategoryRepository::new(),
            MockAssetPriceRepository::new(),
        );
        let content = serde_json::to_string(&make_asset("asset-from-laptop", true)).unwrap();
        svc.apply_asset(
            &mut *apply_conn().await,
            &content,
            incoming_rank("laptop", 100),
        )
        .await
        .expect("CFR-017: applying an archived asset must succeed, no re-validation");
    }

    // AST-033 — a change from another device is applied as it is: an asset its kind's rules
    // refuse (listed, no ISIN) is written without a check, and no read looks for the same
    // asset among those held.
    #[tokio::test]
    async fn ast_033_an_asset_its_kind_refuses_is_applied_as_it_is() {
        let incoming = Asset {
            isin: None,
            ..listed("from-laptop", "XAMS", false)
        };
        assert!(incoming.kind_problem().is_some());
        let mut ar = MockAssetRepository::new();
        ar.expect_get_all_including_archived().never();
        ar.expect_apply_asset()
            .withf(|_, asset, _| {
                asset.id == "from-laptop" && asset.kind == AssetKind::Listed && asset.isin.is_none()
            })
            .times(1)
            .returning(|_, _, _| Ok(()));
        let svc = make_svc(
            ar,
            MockAssetCategoryRepository::new(),
            MockAssetPriceRepository::new(),
        );

        svc.apply_asset(
            &mut *apply_conn().await,
            &serde_json::to_string(&incoming).expect("json"),
            incoming_rank("laptop", 100),
        )
        .await
        .expect("applied as it is");
    }

    // AST-036 — a change written before kinds keeps the kind this device holds for the
    // asset; the record it holds is read by the asset's identity.
    #[tokio::test]
    async fn ast_036_a_change_written_before_kinds_keeps_the_kind_held() {
        let incoming = listed("a1", "XAMS", false);
        let mut written = serde_json::to_value(&incoming).expect("json");
        written.as_object_mut().expect("object").remove("kind");
        let held = serde_json::to_string(&Asset {
            kind: AssetKind::Custom,
            ..incoming.clone()
        })
        .expect("json");
        let mut ar = MockAssetRepository::new();
        ar.expect_synced_record()
            .withf(|_, kind, identity| *kind == RecordKind::Asset && identity == "a1")
            .times(1)
            .return_once(move |_, _, _| {
                Ok(Some(SyncedRecord {
                    rank: None,
                    content: held,
                }))
            });
        ar.expect_apply_asset()
            .withf(|_, asset, _| asset.id == "a1" && asset.kind == AssetKind::Custom)
            .times(1)
            .returning(|_, _, _| Ok(()));
        let svc = make_svc(
            ar,
            MockAssetCategoryRepository::new(),
            MockAssetPriceRepository::new(),
        );

        svc.apply_asset(
            &mut *apply_conn().await,
            &written.to_string(),
            incoming_rank("laptop", 100),
        )
        .await
        .expect("applied with the kind held");
    }

    // CFR-017 — apply_category writes the incoming category verbatim.
    #[tokio::test]
    async fn apply_category_writes_incoming_category_verbatim() {
        let mut ar = MockAssetRepository::new();
        ar.expect_apply_category()
            .withf(|_, category, _| category.id == "cat-from-laptop" && category.name == "Tech")
            .times(1)
            .returning(|_, _, _| Ok(()));
        let svc = make_svc(
            ar,
            MockAssetCategoryRepository::new(),
            MockAssetPriceRepository::new(),
        );
        let content = r#"{"id":"cat-from-laptop","name":"Tech"}"#;
        svc.apply_category(
            &mut *apply_conn().await,
            content,
            incoming_rank("laptop", 100),
        )
        .await
        .expect("CFR-017: applying an incoming category must succeed");
    }

    // CFR-050 — apply_asset_price writes the observation the engine decided prevails; the
    // service itself runs no rank check.
    #[tokio::test]
    async fn apply_asset_price_merges_by_observation_rule() {
        let mut ar = MockAssetRepository::new();
        ar.expect_apply_asset_price()
            .withf(|_, price, _| price.asset_id == "asset-1" && price.price == 58_250_000)
            .times(1)
            .returning(|_, _, _| Ok(()));
        let svc = make_svc(
            ar,
            MockAssetCategoryRepository::new(),
            MockAssetPriceRepository::new(),
        );
        let content =
            r#"{"asset_id":"asset-1","date":"2026-08-21","price":58250000,"source":"Manual"}"#;
        svc.apply_asset_price(
            &mut *apply_conn().await,
            content,
            incoming_rank("laptop", 1_300),
        )
        .await
        .expect("CFR-050: an observation always applies by timestamp, no rank check");
    }

    // SYN-064 — applying an asset, a category, a price or a removal publishes nothing: the
    // sync run announces everything it applied with one SyncCompleted.
    #[tokio::test]
    async fn applied_writes_publish_no_event() {
        let mut ar = MockAssetRepository::new();
        ar.expect_apply_asset_price()
            .times(1)
            .returning(|_, _, _| Ok(()));
        ar.expect_remove_synced()
            .times(3)
            .returning(|_, _, _| Ok(()));
        let bus = Arc::new(SideEffectEventBus::new());
        let mut rx = bus.subscribe();
        let svc = make_svc(
            ar,
            MockAssetCategoryRepository::new(),
            MockAssetPriceRepository::new(),
        )
        .with_event_bus(Arc::clone(&bus));

        svc.apply_asset_price(
            &mut *apply_conn().await,
            r#"{"asset_id":"asset-1","date":"2026-08-21","price":58250000,"source":"Manual"}"#,
            incoming_rank("laptop", 1_300),
        )
        .await
        .expect("CFR-050: an incoming price must apply");
        for (kind, identity) in [
            (RecordKind::Asset, "asset-1"),
            (RecordKind::Category, "cat-1"),
            (RecordKind::AssetPrice, "asset-1|2026-08-21"),
        ] {
            svc.apply_removal(&mut *apply_conn().await, kind, identity)
                .await
                .expect("CFR-017: an incoming removal must apply");
        }

        assert!(
            rx.drain().is_empty(),
            "SYN-064: an applied write must not raise its own event"
        );
    }

    // CFR-017 — apply_removal of a category removes it through the repository's apply write.
    #[tokio::test]
    async fn apply_removal_of_a_category_succeeds() {
        let mut ar = MockAssetRepository::new();
        ar.expect_remove_synced()
            .withf(|_, kind, identity| *kind == RecordKind::Category && identity == "cat-1")
            .times(1)
            .returning(|_, _, _| Ok(()));
        let svc = make_svc(
            ar,
            MockAssetCategoryRepository::new(),
            MockAssetPriceRepository::new(),
        );
        svc.apply_removal(&mut *apply_conn().await, RecordKind::Category, "cat-1")
            .await
            .expect("CFR-017: an incoming category removal must apply");
    }

    #[tokio::test]
    async fn update_category_accepts_the_unchanged_label_even_when_it_already_clashes() {
        let mut cr = MockAssetCategoryRepository::new();
        cr.expect_get_by_id().returning(|_| {
            Ok(Some(AssetCategory::from_storage(
                "cat-1".to_string(),
                "Tech".to_string(),
            )))
        });
        cr.expect_find_by_name().returning(|_| {
            Ok(Some(AssetCategory::from_storage(
                "cat-clash".to_string(),
                "Tech".to_string(),
            )))
        });
        cr.expect_update().returning(Ok);
        let svc = make_svc(
            MockAssetRepository::new(),
            cr,
            MockAssetPriceRepository::new(),
        );

        let result = svc.update_category("cat-1", "Tech").await;
        assert!(
            result.is_ok(),
            "CFR-035: the unchanged label must be accepted despite the clash, got {result:?}"
        );
    }

    // CFR-035 — changing the label TO one another category already holds is still
    // rejected: the guard binds the label being set.
    #[tokio::test]
    async fn update_category_still_rejects_changing_the_label_to_one_another_category_holds() {
        let mut cr = MockAssetCategoryRepository::new();
        cr.expect_get_by_id().returning(|_| {
            Ok(Some(AssetCategory::from_storage(
                "cat-1".to_string(),
                "Old Label".to_string(),
            )))
        });
        cr.expect_find_by_name().returning(|_| {
            Ok(Some(AssetCategory::from_storage(
                "cat-2".to_string(),
                "Growth".to_string(),
            )))
        });
        let svc = make_svc(
            MockAssetRepository::new(),
            cr,
            MockAssetPriceRepository::new(),
        );

        let result = svc.update_category("cat-1", "Growth").await;
        assert!(matches!(result, Err(AssetError::DuplicateName)));
    }
}
