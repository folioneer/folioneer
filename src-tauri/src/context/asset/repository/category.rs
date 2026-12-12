use std::sync::Arc;

use super::super::domain::{AssetCategory, AssetCategoryRepository};
use super::asset::{asset_identity, current_asset_timestamp, fetch_asset, stamp_asset_rank};
use crate::shared::domain::name::same_name;
use crate::shared::domain::{
    ChangeDraft, LogicalTimestamp, Operation, Origin, RecordIdentity, RecordKind,
};
use crate::shared::infrastructure::change_recorder::{
    ChangeRecorder, NoopChangeRecorder, RankColumns,
};
use crate::shared::infrastructure::uow::{begin_write, UnitOfWork};
use anyhow::{Context, Result};
use sqlx::{Pool, Sqlite, SqliteConnection, Transaction};

#[derive(sqlx::FromRow)]
struct CategoryRow {
    id: String,
    name: String,
}

impl From<CategoryRow> for AssetCategory {
    fn from(row: CategoryRow) -> Self {
        AssetCategory::from_storage(row.id, row.name)
    }
}

/// SQLite implementation of the AssetCategoryRepository.
#[derive(Clone)]
pub struct SqliteAssetCategoryRepository {
    pool: Pool<Sqlite>,
    change_recorder: Arc<dyn ChangeRecorder>,
}

impl SqliteAssetCategoryRepository {
    /// Creates a new SqliteAssetCategoryRepository.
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

    /// Inserts a new category on `conn` and records its creation (CFR-014).
    async fn insert_on(
        &self,
        conn: &mut SqliteConnection,
        category: AssetCategory,
    ) -> Result<AssetCategory> {
        sqlx::query!(
            r#"INSERT INTO categories (id, name, is_deleted) VALUES (?, ?, 0)"#,
            category.id,
            category.name,
        )
        .execute(&mut *conn)
        .await
        .with_context(|| format!("Failed to create category: {}", category.name))?;
        self.record_category_state(conn, &category, Operation::Created, None)
            .await?;
        Ok(category)
    }

    async fn record_category_state(
        &self,
        conn: &mut SqliteConnection,
        category: &AssetCategory,
        operation: Operation,
        based_on: Option<LogicalTimestamp>,
    ) -> Result<()> {
        let draft = ChangeDraft::new(
            RecordKind::Category,
            category_identity(&category.id),
            operation,
            Origin::User,
            based_on,
            Some(serde_json::to_string(category)?),
        );
        let rank = self.change_recorder.record(conn, draft).await?;
        if let Some(rank) = rank {
            let columns = RankColumns::from(rank);
            sqlx::query!(
                r#"UPDATE categories SET sync_logical_timestamp = ?, sync_origin = ?, sync_device_id = ? WHERE id = ?"#,
                columns.logical_timestamp,
                columns.origin,
                columns.device_id,
                category.id
            )
            .execute(conn)
            .await
            .with_context(|| format!("Failed to stamp rank on category: {}", category.id))?;
        }
        Ok(())
    }
}

fn category_identity(id: &str) -> RecordIdentity {
    RecordIdentity::canonical(RecordKind::Category, &[id])
}

/// CFR-011 — the logical timestamp of the category's current state, the `based_on` of the
/// next local change to it; `None` while absent or never ranked.
async fn current_category_timestamp(
    conn: &mut SqliteConnection,
    id: &str,
) -> Result<Option<LogicalTimestamp>> {
    let stored = sqlx::query_scalar!(
        r#"SELECT sync_logical_timestamp AS "sync_logical_timestamp?: String" FROM categories WHERE id = ?"#,
        id
    )
    .fetch_optional(conn)
    .await
    .with_context(|| format!("Failed to read the rank of category {}", id))?;
    Ok(stored
        .flatten()
        .and_then(|timestamp| LogicalTimestamp::from_wire(&timestamp)))
}

/// `AssetCategoryRepository::get_by_id` on `executor` — the pool, or a unit of work's connection.
async fn category_by_id<'e>(
    executor: impl sqlx::Executor<'e, Database = Sqlite>,
    id: &str,
) -> Result<Option<AssetCategory>> {
    let row = sqlx::query_as!(
        CategoryRow,
        r#"
            SELECT id, name
            FROM categories 
            WHERE id = ? AND is_deleted = 0
            "#,
        id
    )
    .fetch_optional(executor)
    .await
    .with_context(|| format!("Failed to fetch category with id {}", id))?;

    Ok(row.map(AssetCategory::from))
}

#[async_trait::async_trait]
impl AssetCategoryRepository for SqliteAssetCategoryRepository {
    async fn get_all(&self) -> Result<Vec<AssetCategory>> {
        let categories = sqlx::query_as!(
            CategoryRow,
            r#"
            SELECT id, name
            FROM categories 
            WHERE is_deleted = 0
            "#
        )
        .fetch_all(&self.pool)
        .await
        .with_context(|| "Failed to fetch all categories")?;

        Ok(categories.into_iter().map(AssetCategory::from).collect())
    }

    async fn find_by_name(&self, name: &str) -> Result<Option<AssetCategory>> {
        // CAT-001 — compared here, the case ignored for every letter.
        let rows = sqlx::query_as!(
            CategoryRow,
            r#"
            SELECT id, name
            FROM categories
            WHERE is_deleted = 0
            ORDER BY id
            "#
        )
        .fetch_all(&self.pool)
        .await
        .with_context(|| format!("Failed to find category by name: {}", name))?;

        Ok(rows
            .into_iter()
            .find(|row| same_name(&row.name, name))
            .map(AssetCategory::from))
    }

    async fn get_by_id(&self, id: &str) -> Result<Option<AssetCategory>> {
        category_by_id(&self.pool, id).await
    }

    async fn get_by_id_in(&self, unit: &mut UnitOfWork, id: &str) -> Result<Option<AssetCategory>> {
        category_by_id(unit.connection(), id).await
    }

    async fn create(&self, category: AssetCategory) -> Result<AssetCategory> {
        let mut tx = begin_write(&self.pool)
            .await
            .context("Failed to begin category create")?;
        let category = self.insert_on(&mut tx, category).await?;
        tx.commit()
            .await
            .context("Failed to commit category create")?;

        Ok(category)
    }

    async fn create_in(
        &self,
        unit: &mut UnitOfWork,
        category: AssetCategory,
    ) -> Result<AssetCategory> {
        self.insert_on(unit.connection(), category).await
    }

    async fn update(&self, category: AssetCategory) -> Result<AssetCategory> {
        let mut tx = begin_write(&self.pool)
            .await
            .context("Failed to begin category update")?;
        let based_on = current_category_timestamp(&mut tx, &category.id).await?;
        let written = sqlx::query!(
            r#"UPDATE categories SET name = ? WHERE id = ?"#,
            category.name,
            category.id
        )
        .execute(&mut *tx)
        .await
        .with_context(|| format!("Failed to update category: {}", category.id))?;
        if written.rows_affected() > 0 {
            self.record_category_state(&mut tx, &category, Operation::Updated, based_on)
                .await?;
        }
        tx.commit()
            .await
            .context("Failed to commit category update")?;

        Ok(category)
    }

    async fn reassign_assets_and_delete(&self, category_id: &str, fallback_id: &str) -> Result<()> {
        let mut tx: Transaction<Sqlite> = begin_write(&self.pool).await?;

        let reassigned_asset_ids: Vec<String> = sqlx::query_scalar!(
            r#"SELECT id FROM assets WHERE category_id = ? AND is_deleted = 0"#,
            category_id
        )
        .fetch_all(&mut *tx)
        .await
        .with_context(|| format!("Failed to list assets of category: {}", category_id))?;

        sqlx::query!(
            r#"UPDATE assets SET category_id = ? WHERE category_id = ? AND is_deleted = 0"#,
            fallback_id,
            category_id
        )
        .execute(&mut *tx)
        .await
        .with_context(|| format!("Failed to reassign assets from category: {}", category_id))?;

        // CFR-030 — every reassigned asset is its own Updated change.
        for asset_id in &reassigned_asset_ids {
            let based_on = current_asset_timestamp(&mut tx, asset_id).await?;
            if let Some(asset) = fetch_asset(&mut tx, asset_id).await? {
                let draft = ChangeDraft::new(
                    RecordKind::Asset,
                    asset_identity(&asset.id),
                    Operation::Updated,
                    Origin::User,
                    based_on,
                    Some(serde_json::to_string(&asset)?),
                );
                let rank = self.change_recorder.record(&mut tx, draft).await?;
                if let Some(rank) = rank {
                    stamp_asset_rank(&mut tx, &asset.id, rank).await?;
                }
            }
        }

        let based_on = current_category_timestamp(&mut tx, category_id).await?;
        let deleted = sqlx::query!(
            r#"UPDATE categories SET is_deleted = 1 WHERE id = ?"#,
            category_id
        )
        .execute(&mut *tx)
        .await
        .with_context(|| format!("Failed to delete category: {}", category_id))?;
        if deleted.rows_affected() > 0 {
            let draft = ChangeDraft::new(
                RecordKind::Category,
                category_identity(category_id),
                Operation::Removed,
                Origin::User,
                based_on,
                None,
            );
            self.change_recorder.record(&mut tx, draft).await?;
        }

        tx.commit().await?;
        Ok(())
    }
}
