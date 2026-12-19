use super::*;
use crate::shared::infrastructure::uow::{SqliteTransactionManager, TransactionManager};
use sqlx::sqlite::SqlitePoolOptions;

async fn make_pool() -> Pool<Sqlite> {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .expect("test pool");
    sqlx::migrate!("./migrations")
        .run(&pool)
        .await
        .expect("migrations");
    sqlx::query!(
        "INSERT INTO accounts (id, name, bank_name, currency, management_fees_enabled)
         VALUES ('acc-1', 'Test Account', '', 'EUR', 1),
                ('acc-2', 'Other Account', '', 'EUR', 1)"
    )
    .execute(&pool)
    .await
    .expect("seed accounts");
    sqlx::query!(
        "INSERT INTO assets (id, name, reference, asset_class, currency, risk_level, category_id, is_archived)
         VALUES ('asset-1', 'Test Asset', 'REF', 'Stocks', 'EUR', 3, 'default-uncategorized', 0)"
    )
    .execute(&pool)
    .await
    .expect("seed asset");
    pool
}

fn mark(account_id: &str, date: &str) -> SplitMark {
    SplitMark::new(account_id, "asset-1", date.parse().expect("date"))
}

async fn marks_of(repo: &SqliteSplitMarkRepository, account_id: &str) -> Vec<SplitMark> {
    repo.get_for_account(account_id).await.expect("marks read")
}

// MKT-235 / MKT-236 — a split mark is kept once, read back by its account only, and
// removed once.
#[tokio::test]
async fn a_split_mark_is_kept_read_and_removed() {
    let repo = SqliteSplitMarkRepository::new(make_pool().await);
    let kept = mark("acc-1", "2026-06-12");
    repo.keep(&kept).await.expect("kept");
    repo.keep(&kept).await.expect("kept again");

    assert_eq!(marks_of(&repo, "acc-1").await, vec![kept.clone()]);
    assert!(marks_of(&repo, "acc-2").await.is_empty());

    let removed = repo.remove(&kept).await.expect("removed");
    let removed_again = repo.remove(&kept).await.expect("nothing to remove");
    assert!(removed);
    assert!(!removed_again);
    assert!(marks_of(&repo, "acc-1").await.is_empty());
}

// ACC-006A — every split mark of the account, and no other's, is removed inside the unit.
#[tokio::test]
async fn delete_all_of_account_in_removes_each_split_mark() {
    let pool = make_pool().await;
    let repo = SqliteSplitMarkRepository::new(pool.clone());
    for account in ["acc-1", "acc-2"] {
        repo.keep(&mark(account, "2026-06-12")).await.expect("kept");
    }
    let mut unit = SqliteTransactionManager::new(pool.clone())
        .begin()
        .await
        .expect("unit");

    repo.delete_all_of_account_in(&mut unit, "acc-1")
        .await
        .expect("deleted");
    unit.commit().await.expect("committed");

    assert!(marks_of(&repo, "acc-1").await.is_empty());
    assert_eq!(marks_of(&repo, "acc-2").await.len(), 1);
}
