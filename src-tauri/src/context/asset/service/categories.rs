//! The asset categories: listed, read, created, renamed and deleted.

use super::*;
use crate::shared::domain::name::same_name;

impl AssetService {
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
        // CAT-001 — a rename into another category's label is rejected. A stored label that
        // already clashes is accepted unchanged, so its category stays editable: two labels an
        // accented capital alone told apart could be stored before the comparison folded it.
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
