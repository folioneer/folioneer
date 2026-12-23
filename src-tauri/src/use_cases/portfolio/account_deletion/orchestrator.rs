use crate::context::account::{AccountError, AccountServiceContract, SplitMarkService};
use crate::core::logger::BACKEND;
use crate::shared::infrastructure::uow::TransactionManager;
use serde::Serialize;
use specta::Type;
use std::result::Result as StdResult;
use std::sync::Arc;

/// Pre-deletion counts for an account (ACC-020).
#[derive(Debug, Serialize, Type)]
pub struct AccountDeletionSummary {
    /// Number of active holdings (quantity > 0) in the account.
    pub holding_count: u32,
    /// Total number of transactions associated with the account.
    pub transaction_count: u32,
}

/// An account's deletion: its summary (ACC-020) and the deletion itself, the account and
/// everything it holds in one unit of work (ACC-005, ADR-006).
pub struct AccountDeletionUseCase {
    account_service: Arc<dyn AccountServiceContract>,
    transactions: Arc<dyn TransactionManager>,
    /// The accounts' split marks (MKT-238). Optional as the account service's own children
    /// are; an account deleted without them loses its split marks by the table's cascade.
    split_marks: Option<Arc<SplitMarkService>>,
}

impl AccountDeletionUseCase {
    /// Creates a new AccountDeletionUseCase.
    pub fn new(
        account_service: Arc<dyn AccountServiceContract>,
        transactions: Arc<dyn TransactionManager>,
    ) -> Self {
        Self {
            account_service,
            transactions,
            split_marks: None,
        }
    }

    /// The use case deleting the account's split marks with it (MKT-238).
    pub fn with_split_marks(mut self, split_marks: Arc<SplitMarkService>) -> Self {
        self.split_marks = Some(split_marks);
        self
    }

    /// ACC-006A — deletes the account, its transactions, holding notes, fee schedules,
    /// catch-up positions and split marks together: a failure midway leaves the account whole.
    pub async fn delete_account(&self, account_id: &str) -> StdResult<(), AccountError> {
        // ACC-061 — asked before the unit of work, which holds the only connection that writes.
        self.account_service.ensure_not_archived(account_id).await?;
        // An account that does not exist, or another profile's (PFL-051B): nothing to delete.
        if self.account_service.get_by_id(account_id).await?.is_none() {
            return Ok(());
        }
        let mut unit = self.transactions.begin().await.map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "delete_account: unit of work not begun");
            AccountError::DatabaseError
        })?;
        if let Some(split_marks) = self.split_marks.as_deref() {
            split_marks
                .delete_all_of_account_in(&mut unit, account_id)
                .await?;
        }
        self.account_service
            .delete_in(&mut unit, account_id)
            .await?;
        unit.commit().await.map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "delete_account: unit of work not committed");
            AccountError::DatabaseError
        })?;
        self.account_service.notify_account_updated();
        Ok(())
    }

    /// Returns holding and transaction counts for the given account (ACC-020).
    pub async fn get_summary(
        &self,
        account_id: &str,
    ) -> StdResult<AccountDeletionSummary, AccountError> {
        let (holding_count, transaction_count) = self
            .account_service
            .get_deletion_summary(account_id)
            .await?;
        Ok(AccountDeletionSummary {
            holding_count,
            transaction_count,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::account::{
        AccountService, SqliteAccountRepository, SqliteHoldingRepository,
        SqliteTransactionRepository,
    };
    use crate::context::asset::{
        AssetClass, AssetService, CreateAssetDTO, SqliteAssetCategoryRepository,
        SqliteAssetPriceRepository, SqliteAssetRepository, SYSTEM_CATEGORY_ID,
    };
    use crate::shared::domain::iso_date::day;
    use crate::shared::domain::quantity::from_surface;
    use sqlx::sqlite::SqlitePoolOptions;

    async fn setup_pool() -> sqlx::Pool<sqlx::Sqlite> {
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

    fn make_account_service(pool: &sqlx::Pool<sqlx::Sqlite>) -> Arc<AccountService> {
        Arc::new(AccountService::new(
            Box::new(SqliteAccountRepository::new(pool.clone())),
            Box::new(SqliteHoldingRepository::new(pool.clone())),
            Box::new(SqliteTransactionRepository::new(pool.clone())),
        ))
    }

    /// The units of work over `pool`.
    fn unit_manager(pool: &sqlx::Pool<sqlx::Sqlite>) -> Arc<dyn TransactionManager> {
        Arc::new(crate::shared::infrastructure::uow::SqliteTransactionManager::new(pool.clone()))
    }

    /// How many rows of `table` the account has.
    async fn rows_of(pool: &sqlx::Pool<sqlx::Sqlite>, table: &str, account_id: &str) -> i64 {
        sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT COUNT(*) FROM {table} WHERE account_id = ?"
        )))
        .bind(account_id)
        .fetch_one(pool)
        .await
        .expect("counted")
    }

    /// An EUR account funded with one deposit.
    async fn funded_account(pool: &sqlx::Pool<sqlx::Sqlite>) -> (Arc<AccountService>, String) {
        let account_svc = make_account_service(pool);
        make_asset_service(pool)
            .seed_cash_asset("EUR")
            .await
            .unwrap();
        let account = account_svc
            .create("Gone".to_string(), String::new(), "EUR".to_string(), false)
            .await
            .unwrap();
        account_svc
            .record_deposit(&account.id, day("2020-01-01"), 1_000_000, None)
            .await
            .unwrap();
        (account_svc, account.id)
    }

    // ACC-005 / ACC-006 — the account is deleted with its holdings and its transactions; the
    // assets stay.
    #[tokio::test]
    async fn acc_005_acc_006_an_account_is_deleted_with_its_holdings_and_transactions() {
        let pool = setup_pool().await;
        let (account_svc, account_id) = funded_account(&pool).await;
        let uc = AccountDeletionUseCase::new(account_svc.clone(), unit_manager(&pool));

        uc.delete_account(&account_id).await.unwrap();

        let found = account_svc.get_by_id(&account_id).await.unwrap();
        assert!(found.is_none());
        assert_eq!(rows_of(&pool, "transactions", &account_id).await, 0);
        assert_eq!(rows_of(&pool, "holdings", &account_id).await, 0);
        let cash: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM assets WHERE reference = 'EUR'")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(cash, 1, "the cash asset stays");
    }

    // ACC-006A / ADR-006 — a deletion that fails midway removes nothing: the account keeps
    // its transactions and its holdings.
    #[tokio::test]
    async fn acc_006a_a_deletion_that_fails_midway_leaves_the_account_whole() {
        let pool = setup_pool().await;
        let (account_svc, account_id) = funded_account(&pool).await;
        sqlx::query(
            "CREATE TRIGGER refuse_account_delete BEFORE DELETE ON accounts \
             BEGIN SELECT RAISE(ABORT, 'refused'); END",
        )
        .execute(&pool)
        .await
        .unwrap();
        let uc = AccountDeletionUseCase::new(account_svc.clone(), unit_manager(&pool));

        let err = uc.delete_account(&account_id).await.unwrap_err();

        assert!(matches!(err, AccountError::DatabaseError), "{err:?}");
        let found = account_svc.get_by_id(&account_id).await.unwrap();
        assert!(found.is_some());
        assert_eq!(
            rows_of(&pool, "transactions", &account_id).await,
            1,
            "nothing removed"
        );
        assert_eq!(
            rows_of(&pool, "holdings", &account_id).await,
            1,
            "nothing removed"
        );
    }

    fn make_asset_service(pool: &sqlx::Pool<sqlx::Sqlite>) -> Arc<AssetService> {
        Arc::new(AssetService::new(
            Box::new(SqliteAssetRepository::new(pool.clone())),
            Box::new(SqliteAssetCategoryRepository::new(pool.clone())),
            Box::new(SqliteAssetPriceRepository::new(pool.clone())),
        ))
    }

    fn base_asset_dto() -> CreateAssetDTO {
        CreateAssetDTO {
            kind: None,
            name: "Test Asset".to_string(),
            reference: "TST".to_string(),
            isin: None,
            class: AssetClass::Stocks,
            currency: "USD".to_string(),
            risk_level: 1,
            category_id: SYSTEM_CATEGORY_ID.to_string(),
            exchange: None,
            interest_bearing: false,
        }
    }

    // ACC-020 — empty account returns zero counts
    #[tokio::test]
    async fn test_get_summary_empty_account_returns_zero_counts() {
        let pool = setup_pool().await;
        let account_svc = make_account_service(&pool);
        let account = account_svc
            .create(
                "Empty Account".to_string(),
                String::new(),
                "EUR".to_string(),
                false,
            )
            .await
            .unwrap();

        let uc = AccountDeletionUseCase::new(account_svc, unit_manager(&pool));
        let summary = uc.get_summary(&account.id).await.unwrap();

        assert_eq!(summary.holding_count, 0);
        assert_eq!(summary.transaction_count, 0);
    }

    // ACC-020 — account with one buy returns holding_count=1, transaction_count=1
    #[tokio::test]
    async fn test_get_summary_one_buy_returns_one_holding_one_transaction() {
        let pool = setup_pool().await;
        let account_svc = make_account_service(&pool);
        let asset_svc = make_asset_service(&pool);

        let asset = asset_svc.create_asset(base_asset_dto()).await.unwrap();
        let account = account_svc
            .create(
                "Test Account".to_string(),
                String::new(),
                "EUR".to_string(),
                false,
            )
            .await
            .unwrap();
        // Cash is now a Holding (CSH-090): seed it before any purchase so CSH-041 holds.
        asset_svc.seed_cash_asset("EUR").await.unwrap();
        account_svc
            .record_deposit(&account.id, day("2020-01-01"), 1_000_000_000_000, None)
            .await
            .unwrap();
        account_svc
            .buy_holding(
                &account.id,
                asset.id.clone(),
                day("2026-01-01"),
                from_surface(1_000_000),
                10_000_000,
                1_000_000,
                0,
                None,
                None,
            )
            .await
            .unwrap();

        let uc = AccountDeletionUseCase::new(account_svc, unit_manager(&pool));
        let summary = uc.get_summary(&account.id).await.unwrap();

        // 2 holdings (asset + cash), 2 transactions (Purchase + Deposit) — Cash is a Holding too.
        assert_eq!(summary.holding_count, 2);
        assert_eq!(summary.transaction_count, 2);
    }

    // ACC-020 — closed holding (qty=0) does not count as active
    #[tokio::test]
    async fn test_get_summary_closed_holding_not_counted_as_active() {
        let pool = setup_pool().await;
        let account_svc = make_account_service(&pool);
        let asset_svc = make_asset_service(&pool);

        let asset = asset_svc.create_asset(base_asset_dto()).await.unwrap();
        let account = account_svc
            .create(
                "Test Account".to_string(),
                String::new(),
                "EUR".to_string(),
                false,
            )
            .await
            .unwrap();
        // Cash is now a Holding (CSH-090): seed it before any purchase so CSH-041 holds.
        asset_svc.seed_cash_asset("EUR").await.unwrap();
        account_svc
            .record_deposit(&account.id, day("2020-01-01"), 1_000_000_000_000, None)
            .await
            .unwrap();
        account_svc
            .buy_holding(
                &account.id,
                asset.id.clone(),
                day("2026-01-01"),
                from_surface(1_000_000),
                10_000_000,
                1_000_000,
                0,
                None,
                None,
            )
            .await
            .unwrap();
        account_svc
            .sell_holding(
                &account.id,
                asset.id.clone(),
                day("2026-01-02"),
                from_surface(1_000_000),
                12_000_000,
                1_000_000,
                0,
                None,
                None,
            )
            .await
            .unwrap();

        let uc = AccountDeletionUseCase::new(account_svc, unit_manager(&pool));
        let summary = uc.get_summary(&account.id).await.unwrap();

        // Asset holding closed (qty=0) — Cash Holding still active.
        assert_eq!(summary.holding_count, 1);
        // 3 transactions: Deposit + Purchase + Sell.
        assert_eq!(summary.transaction_count, 3);
    }

    // get_summary translates raw repo failure to AccountError::DatabaseError.
    #[tokio::test]
    async fn get_summary_translates_repo_failure_to_database_error() {
        use crate::context::account::{
            Account, MockAccountRepository, MockHoldingRepository, MockTransactionRepository,
        };

        let mut mock_ar = MockAccountRepository::new();
        mock_ar.expect_get_by_id().returning(|_| {
            Account::new("Test".into(), String::new(), "EUR".into(), false)
                .map(Some)
                .map_err(Into::into)
        });
        let mut mock_hr = MockHoldingRepository::new();
        mock_hr
            .expect_count_active_for_account()
            .returning(|_| Err(anyhow::anyhow!("simulated holding-repo failure")));
        let mut mock_tr = MockTransactionRepository::new();
        mock_tr
            .expect_count_by_account()
            .returning(|_| Err(anyhow::anyhow!("simulated transaction-repo failure")));
        let svc = Arc::new(AccountService::new(
            Box::new(mock_ar),
            Box::new(mock_hr),
            Box::new(mock_tr),
        ));
        let uc = AccountDeletionUseCase::new(svc, unit_manager(&setup_pool().await));
        let err = uc.get_summary("any-id").await.unwrap_err();
        assert!(matches!(err, AccountError::DatabaseError), "got: {err:?}");
    }
}
