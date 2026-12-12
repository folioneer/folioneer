use std::str::FromStr;
use std::sync::Arc;

use super::super::domain::{
    exchange, Asset, AssetCategory, AssetClass, AssetKind, AssetRepository,
};
use crate::core::logger::BACKEND;
use crate::shared::domain::{
    ChangeDraft, LogicalTimestamp, Operation, Origin, Rank, RecordIdentity, RecordKind,
};
use crate::shared::infrastructure::change_recorder::{
    ChangeRecorder, NoopChangeRecorder, RankColumns,
};
use crate::shared::infrastructure::uow::{begin_write, UnitOfWork};
use anyhow::{Context, Result};
use sqlx::{Pool, Sqlite, SqliteConnection};

#[derive(sqlx::FromRow)]
struct AssetRow {
    id: String,
    kind: String,
    name: String,
    reference: String,
    isin: Option<String>,
    asset_class: String,
    currency: String,
    risk_level: i64,
    category_id: Option<String>,
    category_name: Option<String>,
    is_archived: bool,
    exchange_code: Option<String>,
    price_refresh_blocked: bool,
    interest_bearing: bool,
}

impl From<AssetRow> for Asset {
    fn from(row: AssetRow) -> Self {
        let asset_class = AssetClass::from_str(&row.asset_class).unwrap_or_default();
        let kind = AssetKind::from_str(&row.kind).unwrap_or_else(|_| {
            tracing::warn!(
                target: BACKEND,
                value = %row.kind,
                "unknown asset kind value, falling back to the kind its class and ISIN make it"
            );
            AssetKind::of(&asset_class, row.isin.as_deref())
        });
        let exchange = row.exchange_code.as_deref().and_then(exchange::lookup);
        // CFR-030 — an asset whose category stands removed is shown in the default category,
        // derived on read; the stored category id is left as it is.
        let category = match (row.category_id, row.category_name) {
            (Some(id), Some(name)) => AssetCategory::from_storage(id, name),
            _ => AssetCategory::default(),
        };
        Asset::restore(
            row.id,
            kind,
            row.name,
            asset_class,
            category,
            row.currency,
            row.risk_level.try_into().unwrap_or(0),
            row.reference,
            row.isin,
            row.is_archived,
            exchange,
            row.price_refresh_blocked,
            row.interest_bearing,
        )
    }
}

/// Loads one asset by id on the given connection, whatever its deleted or archived state —
/// the full record state a change's content carries (SYN-020).
pub(super) async fn fetch_asset(conn: &mut SqliteConnection, id: &str) -> Result<Option<Asset>> {
    let row = sqlx::query_as!(
        AssetRow,
        r#"
        SELECT
            a.id, a.kind, a.name, a.reference, a.isin, a.asset_class, a.currency, a.risk_level,
            c.id as "category_id?: String",
            c.name as "category_name?: String",
            a.is_archived as "is_archived: bool",
            a.exchange_code,
            a.price_refresh_blocked as "price_refresh_blocked: bool",
            a.interest_bearing as "interest_bearing: bool"
        FROM assets a
        LEFT JOIN categories c ON a.category_id = c.id AND c.is_deleted = 0
        WHERE a.id = ?
        "#,
        id
    )
    .fetch_optional(conn)
    .await
    .with_context(|| format!("Failed to fetch asset with id: {}", id))?;
    Ok(row.map(Asset::from))
}

/// Stamps the CFR-014 rank columns on one asset row.
pub(super) async fn stamp_asset_rank(
    conn: &mut SqliteConnection,
    id: &str,
    rank: Rank,
) -> Result<()> {
    let columns = RankColumns::from(rank);
    sqlx::query!(
        r#"UPDATE assets SET sync_logical_timestamp = ?, sync_origin = ?, sync_device_id = ? WHERE id = ?"#,
        columns.logical_timestamp,
        columns.origin,
        columns.device_id,
        id
    )
    .execute(conn)
    .await
    .with_context(|| format!("Failed to stamp rank on asset with id: {}", id))?;
    Ok(())
}

/// CFR-011 — the logical timestamp of the asset's current state, the `based_on` of the next
/// local change to it; `None` while absent or never ranked.
pub(super) async fn current_asset_timestamp(
    conn: &mut SqliteConnection,
    id: &str,
) -> Result<Option<LogicalTimestamp>> {
    let stored = sqlx::query_scalar!(
        r#"SELECT sync_logical_timestamp AS "sync_logical_timestamp?: String" FROM assets WHERE id = ?"#,
        id
    )
    .fetch_optional(conn)
    .await
    .with_context(|| format!("Failed to read the rank of asset with id: {}", id))?;
    Ok(stored
        .flatten()
        .and_then(|timestamp| LogicalTimestamp::from_wire(&timestamp)))
}

pub(super) fn asset_identity(id: &str) -> RecordIdentity {
    RecordIdentity::canonical(RecordKind::Asset, &[id])
}

/// SQLite implementation of the AssetRepository.
#[derive(Clone)]
pub struct SqliteAssetRepository {
    pool: Pool<Sqlite>,
    change_recorder: Arc<dyn ChangeRecorder>,
}

impl SqliteAssetRepository {
    /// Creates a new SqliteAssetRepository.
    pub fn new(pool: Pool<Sqlite>) -> Self {
        Self {
            pool,
            change_recorder: Arc::new(NoopChangeRecorder),
        }
    }

    /// Attaches the change recorder every write appends through (SYN-020).
    pub fn with_change_recorder(mut self, change_recorder: Arc<dyn ChangeRecorder>) -> Self {
        self.change_recorder = change_recorder;
        self
    }

    async fn record_asset_state(
        &self,
        conn: &mut SqliteConnection,
        asset: &Asset,
        operation: Operation,
        based_on: Option<LogicalTimestamp>,
    ) -> Result<()> {
        let draft = ChangeDraft::new(
            RecordKind::Asset,
            asset_identity(&asset.id),
            operation,
            Origin::User,
            based_on,
            Some(serde_json::to_string(asset)?),
        );
        let rank = self.change_recorder.record(conn, draft).await?;
        if let Some(rank) = rank {
            stamp_asset_rank(conn, &asset.id, rank).await?;
        }
        Ok(())
    }

    /// Re-reads the asset an id-only update touched and records it as Updated, based on the
    /// state the update found (CFR-011); a statement that matched no row records nothing
    /// (SYN-020).
    async fn record_updated_by_id(
        &self,
        conn: &mut SqliteConnection,
        id: &str,
        based_on: Option<LogicalTimestamp>,
        rows_affected: u64,
    ) -> Result<()> {
        if rows_affected == 0 {
            return Ok(());
        }
        if let Some(asset) = fetch_asset(conn, id).await? {
            self.record_asset_state(conn, &asset, Operation::Updated, based_on)
                .await?;
        }
        Ok(())
    }

    /// Inserts a new asset on `conn` and records its creation (CFR-014).
    async fn insert_on(&self, conn: &mut SqliteConnection, asset: Asset) -> Result<Asset> {
        let asset_class_str = asset.class.to_string();
        let kind = asset.kind.to_string();
        let exchange_code = asset.exchange.as_ref().map(|e| e.code.clone());
        sqlx::query!(
            r#"INSERT INTO assets (id, kind, name, reference, isin, asset_class, currency, risk_level, is_deleted, is_archived, category_id, exchange_code, interest_bearing) VALUES (?, ?, ?, ?, ?, ?, ?, ?, 0, 0, ?, ?, ?)"#,
            asset.id,
            kind,
            asset.name,
            asset.reference,
            asset.isin,
            asset_class_str,
            asset.currency,
            asset.risk_level,
            asset.category.id,
            exchange_code,
            asset.interest_bearing
        )
        .execute(&mut *conn)
        .await
        .with_context(|| format!("Failed to create asset: {}", asset.name))?;
        self.record_asset_state(conn, &asset, Operation::Created, None)
            .await?;
        Ok(asset)
    }

    /// One id-only column update (archive, unarchive, block, unblock), recorded as an
    /// Updated change of the asset's full state.
    async fn update_flag(&self, id: &str, statement: &'static str, what: &str) -> Result<()> {
        let mut tx = begin_write(&self.pool)
            .await
            .with_context(|| format!("Failed to begin asset {what}"))?;
        let based_on = current_asset_timestamp(&mut tx, id).await?;
        let written = sqlx::query(statement)
            .bind(id)
            .execute(&mut *tx)
            .await
            .with_context(|| format!("Failed to {what} asset with id: {}", id))?;
        self.record_updated_by_id(&mut tx, id, based_on, written.rows_affected())
            .await?;
        tx.commit()
            .await
            .with_context(|| format!("Failed to commit asset {what}"))?;
        Ok(())
    }
}

/// `AssetRepository::get_by_id` on `executor` — the pool, or a unit of work's connection.
async fn asset_by_id<'e>(
    executor: impl sqlx::Executor<'e, Database = Sqlite>,
    id: &str,
) -> Result<Option<Asset>> {
    let row = sqlx::query_as!(
        AssetRow,
        r#"
            SELECT
                a.id, a.kind, a.name, a.reference, a.isin, a.asset_class, a.currency, a.risk_level,
                c.id as "category_id?: String",
                c.name as "category_name?: String",
                a.is_archived as "is_archived: bool",
                a.exchange_code,
                a.price_refresh_blocked as "price_refresh_blocked: bool",
                a.interest_bearing as "interest_bearing: bool"
            FROM assets a
            LEFT JOIN categories c ON a.category_id = c.id AND c.is_deleted = 0
            WHERE a.id = ? AND a.is_deleted = 0
            "#,
        id
    )
    .fetch_optional(executor)
    .await
    .with_context(|| format!("Failed to fetch asset with id: {}", id))?;

    Ok(row.map(Asset::from))
}

#[async_trait::async_trait]
impl AssetRepository for SqliteAssetRepository {
    async fn get_all(&self) -> Result<Vec<Asset>> {
        let rows = sqlx::query_as!(
            AssetRow,
            r#"
            SELECT
                a.id, a.kind, a.name, a.reference, a.isin, a.asset_class, a.currency, a.risk_level,
                c.id as "category_id?: String",
                c.name as "category_name?: String",
                a.is_archived as "is_archived: bool",
                a.exchange_code,
                a.price_refresh_blocked as "price_refresh_blocked: bool",
                a.interest_bearing as "interest_bearing: bool"
            FROM assets a
            LEFT JOIN categories c ON a.category_id = c.id AND c.is_deleted = 0
            WHERE a.is_deleted = 0 AND a.is_archived = 0
            "#
        )
        .fetch_all(&self.pool)
        .await
        .with_context(|| "Failed to fetch assets from database")?;

        Ok(rows.into_iter().map(Asset::from).collect())
    }

    async fn get_all_including_archived(&self) -> Result<Vec<Asset>> {
        let rows = sqlx::query_as!(
            AssetRow,
            r#"
            SELECT
                a.id, a.kind, a.name, a.reference, a.isin, a.asset_class, a.currency, a.risk_level,
                c.id as "category_id?: String",
                c.name as "category_name?: String",
                a.is_archived as "is_archived: bool",
                a.exchange_code,
                a.price_refresh_blocked as "price_refresh_blocked: bool",
                a.interest_bearing as "interest_bearing: bool"
            FROM assets a
            LEFT JOIN categories c ON a.category_id = c.id AND c.is_deleted = 0
            WHERE a.is_deleted = 0
            "#
        )
        .fetch_all(&self.pool)
        .await
        .with_context(|| "Failed to fetch assets including archived from database")?;

        Ok(rows.into_iter().map(Asset::from).collect())
    }

    async fn get_by_id(&self, id: &str) -> Result<Option<Asset>> {
        asset_by_id(&self.pool, id).await
    }

    async fn get_by_id_in(&self, unit: &mut UnitOfWork, id: &str) -> Result<Option<Asset>> {
        asset_by_id(unit.connection(), id).await
    }

    async fn create(&self, asset: Asset) -> Result<Asset> {
        let mut tx = begin_write(&self.pool)
            .await
            .context("Failed to begin asset create")?;
        let asset = self.insert_on(&mut tx, asset).await?;
        tx.commit().await.context("Failed to commit asset create")?;
        Ok(asset)
    }

    async fn create_in(&self, unit: &mut UnitOfWork, asset: Asset) -> Result<Asset> {
        self.insert_on(unit.connection(), asset).await
    }

    async fn update(&self, asset: Asset) -> Result<Asset> {
        let asset_class_str = asset.class.to_string();
        let kind = asset.kind.to_string();
        let exchange_code = asset.exchange.as_ref().map(|e| e.code.clone());
        let mut tx = begin_write(&self.pool)
            .await
            .context("Failed to begin asset update")?;
        let based_on = current_asset_timestamp(&mut tx, &asset.id).await?;
        let written = sqlx::query!(
            r#"UPDATE assets SET kind = ?, name = ?, reference = ?, isin = ?, asset_class = ?, currency = ?, risk_level = ?, category_id = ?, exchange_code = ?, interest_bearing = ? WHERE id = ? AND is_archived = 0"#,
            kind,
            asset.name,
            asset.reference,
            asset.isin,
            asset_class_str,
            asset.currency,
            asset.risk_level,
            asset.category.id,
            exchange_code,
            asset.interest_bearing,
            asset.id
        )
        .execute(&mut *tx)
        .await
        .with_context(|| format!("Failed to update asset with id: {}", asset.id))?;
        if written.rows_affected() > 0 {
            self.record_asset_state(&mut tx, &asset, Operation::Updated, based_on)
                .await?;
        }
        tx.commit().await.context("Failed to commit asset update")?;
        Ok(asset)
    }

    async fn delete(&self, id: &str) -> Result<()> {
        let mut tx = begin_write(&self.pool)
            .await
            .context("Failed to begin asset delete")?;
        let based_on = current_asset_timestamp(&mut tx, id).await?;
        let deleted = sqlx::query!(r#"UPDATE assets SET is_deleted = 1 WHERE id = ?"#, id)
            .execute(&mut *tx)
            .await
            .with_context(|| format!("Failed to soft delete asset with id: {}", id))?;
        if deleted.rows_affected() > 0 {
            let draft = ChangeDraft::new(
                RecordKind::Asset,
                asset_identity(id),
                Operation::Removed,
                Origin::User,
                based_on,
                None,
            );
            self.change_recorder.record(&mut tx, draft).await?;
        }
        tx.commit().await.context("Failed to commit asset delete")?;
        Ok(())
    }

    async fn archive(&self, id: &str) -> Result<()> {
        self.update_flag(
            id,
            "UPDATE assets SET is_archived = 1 WHERE id = ? AND is_deleted = 0",
            "archive",
        )
        .await
    }

    async fn unarchive(&self, id: &str) -> Result<()> {
        self.update_flag(
            id,
            "UPDATE assets SET is_archived = 0 WHERE id = ? AND is_deleted = 0",
            "unarchive",
        )
        .await
    }

    async fn block_price_refresh(&self, id: &str) -> Result<()> {
        self.update_flag(
            id,
            "UPDATE assets SET price_refresh_blocked = 1 WHERE id = ? AND is_deleted = 0",
            "price-refresh block",
        )
        .await
    }

    async fn unblock_price_refresh(&self, id: &str) -> Result<()> {
        self.update_flag(
            id,
            "UPDATE assets SET price_refresh_blocked = 0 WHERE id = ? AND is_deleted = 0",
            "price-refresh unblock",
        )
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::sqlite::SqlitePoolOptions;

    async fn setup_pool() -> Pool<Sqlite> {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .expect("test pool");
        sqlx::migrate!("./migrations")
            .run(&pool)
            .await
            .expect("migrations");
        pool
    }

    /// Inserts a minimal active asset (FK-satisfied by the migration-seeded
    /// `default-uncategorized` category) so the column-update methods have a row.
    async fn seed_asset(pool: &Pool<Sqlite>, id: &str) {
        sqlx::query!(
            "INSERT INTO assets (id, name, reference, asset_class, currency, risk_level, category_id, is_archived)
             VALUES (?, 'Test Asset', 'REF', 'Stocks', 'USD', 3, 'default-uncategorized', 0)",
            id,
        )
        .execute(pool)
        .await
        .expect("seed asset");
    }

    // AST-030 — the kind is stored with the asset and read back, on creation and on edit.
    #[tokio::test]
    async fn ast_030_the_kind_is_stored_and_read_back() {
        let pool = setup_pool().await;
        let repo = SqliteAssetRepository::new(pool.clone());
        let listed = Asset::new(
            AssetKind::Listed,
            "ASML".to_string(),
            AssetClass::Stocks,
            AssetCategory::default(),
            "EUR".to_string(),
            4,
            "ASML".to_string(),
            Some("US0378331005".to_string()),
            None,
            false,
        )
        .expect("listed");
        let created = repo.create(listed).await.expect("create");
        let stored = repo
            .get_by_id(&created.id)
            .await
            .expect("read")
            .expect("found");
        assert_eq!(stored.kind, AssetKind::Listed);

        let as_custom = Asset {
            kind: AssetKind::Custom,
            isin: None,
            ..stored
        };
        repo.update(as_custom).await.expect("update");
        let edited = repo
            .get_by_id(&created.id)
            .await
            .expect("read")
            .expect("found");
        assert_eq!(edited.kind, AssetKind::Custom);
    }

    // AST-034 — an asset stored without a kind column value reads as custom, and a stored
    // value this build does not know reads as the kind the class and the ISIN make it.
    #[tokio::test]
    async fn ast_034_a_stored_kind_this_build_does_not_know_falls_back_to_the_decided_one() {
        let pool = setup_pool().await;
        seed_asset(&pool, "plain").await;
        sqlx::query("UPDATE assets SET kind = 'Unheard', isin = 'US0378331005' WHERE id = 'plain'")
            .execute(&pool)
            .await
            .expect("drift");
        let repo = SqliteAssetRepository::new(pool.clone());
        let read = repo.get_by_id("plain").await.expect("read").expect("found");
        assert_eq!(read.kind, AssetKind::Listed);
    }

    // MKT-150 — block_price_refresh sets the flag; get_by_id reflects it.
    #[tokio::test]
    async fn block_price_refresh_sets_flag_and_round_trips() {
        let pool = setup_pool().await;
        seed_asset(&pool, "a1").await;
        let repo = SqliteAssetRepository::new(pool);

        let before = repo.get_by_id("a1").await.unwrap().unwrap();
        assert!(
            !before.price_refresh_blocked,
            "seeded asset starts unlocked"
        );

        repo.block_price_refresh("a1").await.unwrap();

        let after = repo.get_by_id("a1").await.unwrap().unwrap();
        assert!(after.price_refresh_blocked);
    }

    /// Builds an active asset for the round-trip tests, FK-satisfied by the
    /// migration-seeded `default-uncategorized` category.
    fn asset_with_interest_bearing(id: &str, interest_bearing: bool) -> Asset {
        Asset::restore(
            id.to_string(),
            AssetKind::Custom,
            "Euro Fund".to_string(),
            AssetClass::MutualFunds,
            AssetCategory::from_storage(
                "default-uncategorized".to_string(),
                "Uncategorized".to_string(),
            ),
            "EUR".to_string(),
            2,
            "EUROFUND".to_string(),
            None,
            false,
            None,
            false,
            interest_bearing,
        )
    }

    // AST-024 — interest_bearing round-trips through create → get_by_id → update.
    #[tokio::test]
    async fn interest_bearing_round_trips_through_create_and_update() {
        let pool = setup_pool().await;
        let repo = SqliteAssetRepository::new(pool);

        repo.create(asset_with_interest_bearing("a1", true))
            .await
            .unwrap();
        let created = repo.get_by_id("a1").await.unwrap().unwrap();
        assert!(created.interest_bearing);

        repo.update(asset_with_interest_bearing("a1", false))
            .await
            .unwrap();
        let updated = repo.get_by_id("a1").await.unwrap().unwrap();
        assert!(!updated.interest_bearing);
    }

    // AST-024 — a raw seeded row (no interest_bearing column value) loads with
    // the migration default of false.
    #[tokio::test]
    async fn seeded_asset_defaults_to_not_interest_bearing() {
        let pool = setup_pool().await;
        seed_asset(&pool, "a1").await;
        let repo = SqliteAssetRepository::new(pool);

        let loaded = repo.get_by_id("a1").await.unwrap().unwrap();
        assert!(!loaded.interest_bearing);
    }

    // MKT-156 — unblock_price_refresh clears the flag set by block.
    #[tokio::test]
    async fn unblock_price_refresh_clears_flag() {
        let pool = setup_pool().await;
        seed_asset(&pool, "a1").await;
        let repo = SqliteAssetRepository::new(pool);

        repo.block_price_refresh("a1").await.unwrap();
        repo.unblock_price_refresh("a1").await.unwrap();

        let after = repo.get_by_id("a1").await.unwrap().unwrap();
        assert!(!after.price_refresh_blocked);
    }

    // -------------------------------------------------------------------------
    // CFR-030 — an asset whose category stands removed (tombstoned by another device's
    // merge) resolves to the default category on read, instead of disappearing under an
    // INNER JOIN. `get_all`, `get_all_including_archived`, and `get_by_id` all read
    // `categories` through `JOIN … WHERE c.is_deleted = 0` today, which drops the asset
    // entirely once its category is tombstoned — the fix is a `LEFT JOIN` resolving to
    // `SYSTEM_CATEGORY_ID`, derived on read, nothing rewritten.
    // -------------------------------------------------------------------------

    use crate::context::asset::SYSTEM_CATEGORY_ID;

    async fn seed_asset_in_a_removed_category(pool: &Pool<Sqlite>, asset_id: &str) {
        sqlx::query(
            "INSERT INTO categories (id, name, is_deleted) VALUES ('cat-removed', 'Tech', 0)",
        )
        .execute(pool)
        .await
        .expect("seed category");
        sqlx::query(
            "INSERT INTO assets (id, name, reference, asset_class, currency, risk_level, category_id, is_archived)
             VALUES (?, 'Orphaned Asset', 'REF', 'Stocks', 'USD', 3, 'cat-removed', 0)",
        )
        .bind(asset_id)
        .execute(pool)
        .await
        .expect("seed asset");
        // Simulates the category's tombstone having applied on this device (CFR-030)
        // before the asset row itself was ever visited — the state a joining/syncing
        // device can genuinely be in between applying the two changes.
        sqlx::query("UPDATE categories SET is_deleted = 1 WHERE id = 'cat-removed'")
            .execute(pool)
            .await
            .expect("mark category removed");
    }

    // CFR-030 — get_all must still return the asset, with the default category resolved.
    #[tokio::test]
    async fn get_all_resolves_a_removed_category_to_the_default_instead_of_dropping_the_asset() {
        let pool = setup_pool().await;
        seed_asset_in_a_removed_category(&pool, "asset-orphaned").await;
        let repo = SqliteAssetRepository::new(pool);

        let assets = repo.get_all().await.unwrap();
        let orphaned = assets
            .iter()
            .find(|asset| asset.id == "asset-orphaned")
            .expect("CFR-030: the asset must not disappear when its category is tombstoned");
        assert_eq!(orphaned.category.id, SYSTEM_CATEGORY_ID);
    }

    // CFR-030 — get_all_including_archived must likewise resolve, not drop.
    #[tokio::test]
    async fn get_all_including_archived_resolves_a_removed_category() {
        let pool = setup_pool().await;
        seed_asset_in_a_removed_category(&pool, "asset-orphaned").await;
        let repo = SqliteAssetRepository::new(pool);

        let assets = repo.get_all_including_archived().await.unwrap();
        let orphaned = assets
            .iter()
            .find(|asset| asset.id == "asset-orphaned")
            .expect("CFR-030: the asset must not disappear when its category is tombstoned");
        assert_eq!(orphaned.category.id, SYSTEM_CATEGORY_ID);
    }

    // CFR-030 — get_by_id must likewise resolve, not return None.
    #[tokio::test]
    async fn get_by_id_resolves_a_removed_category() {
        let pool = setup_pool().await;
        seed_asset_in_a_removed_category(&pool, "asset-orphaned").await;
        let repo = SqliteAssetRepository::new(pool);

        let asset = repo
            .get_by_id("asset-orphaned")
            .await
            .unwrap()
            .expect("CFR-030: the asset must still be found by id");
        assert_eq!(asset.category.id, SYSTEM_CATEGORY_ID);
    }
}
