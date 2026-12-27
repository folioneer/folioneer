use super::*;
use crate::context::account::entered;
use crate::context::account::{
    AccountService, SqliteAccountRepository, SqliteHoldingRepository, SqliteSplitMarkRepository,
    SqliteTransactionRepository,
};
use crate::context::asset::{
    AssetClass, AssetService, CreateAssetDTO, DatedSplitFactor, SqliteAssetCategoryRepository,
    SqliteAssetPriceRepository, SqliteAssetRepository, SYSTEM_CATEGORY_ID,
};
use crate::context::currency::{
    CurrencyService, MockCurrencyPairRepository, MockCurrencyRateRepository,
};
use crate::shared::domain::quantity::from_surface;
use crate::shared::infrastructure::uow::SqliteTransactionManager;
use crate::use_cases::portfolio::account_deletion::AccountDeletionUseCase;
use crate::use_cases::portfolio::account_details::HoldingDetail;
use sqlx::sqlite::SqlitePoolOptions;
use std::sync::Arc;

/// An account and an asset it holds since 2020, the asset reporting an 11-for-10 split on
/// `SPLIT_DAY` and a 2-for-1 one on `OTHER_DAY`, none recorded.
struct Fixture {
    pool: sqlx::Pool<sqlx::Sqlite>,
    accounts: Arc<AccountService>,
    split_marks: Arc<SplitMarkService>,
    uc: AccountDetailsUseCase,
    account_id: String,
    asset_id: String,
}

const SPLIT_DAY: &str = "2026-06-12";
const OTHER_DAY: &str = "2026-07-15";

fn day(text: &str) -> Date {
    text.parse().expect("a date")
}

async fn fixture() -> Fixture {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .expect("test pool");
    sqlx::migrate!("./migrations")
        .run(&pool)
        .await
        .expect("migrations");
    let accounts = Arc::new(AccountService::new(
        Box::new(SqliteAccountRepository::new(pool.clone())),
        Box::new(SqliteHoldingRepository::new(pool.clone())),
        Box::new(SqliteTransactionRepository::new(pool.clone())),
    ));
    let split_marks = Arc::new(SplitMarkService::new(Box::new(
        SqliteSplitMarkRepository::new(pool.clone()),
    )));
    let assets = Arc::new(AssetService::new(
        Box::new(SqliteAssetRepository::new(pool.clone())),
        Box::new(SqliteAssetCategoryRepository::new(pool.clone())),
        Box::new(SqliteAssetPriceRepository::new(pool.clone())),
    ));
    let account_id = new_account(&accounts, "PEA").await;
    let asset_id = assets
        .create_asset(CreateAssetDTO {
            kind: None,
            name: "ACME".to_string(),
            reference: "ACME".to_string(),
            isin: None,
            class: AssetClass::Stocks,
            currency: "EUR".to_string(),
            risk_level: 3,
            category_id: SYSTEM_CATEGORY_ID.to_string(),
            exchange: None,
            interest_bearing: false,
        })
        .await
        .expect("asset")
        .id;
    hold(&accounts, &account_id, &asset_id).await;
    assets
        .record_reported_splits(
            &asset_id,
            day("2000-01-01"),
            &[
                DatedSplitFactor {
                    date: day(SPLIT_DAY),
                    new: 11,
                    old: 10,
                },
                DatedSplitFactor {
                    date: day(OTHER_DAY),
                    new: 2,
                    old: 1,
                },
            ],
        )
        .await
        .expect("reported splits");
    let mut rates = MockCurrencyRateRepository::new();
    rates
        .expect_latest_rate_on_or_before()
        .times(0..)
        .returning(|_, _, _| Ok(None));
    let currencies = Arc::new(CurrencyService::new(
        Box::new(MockCurrencyPairRepository::new()),
        Box::new(rates),
    ));
    let uc = AccountDetailsUseCase::new(accounts.clone(), assets, currencies)
        .with_split_marks(Arc::clone(&split_marks));
    Fixture {
        pool,
        accounts,
        split_marks,
        uc,
        account_id,
        asset_id,
    }
}

async fn new_account(accounts: &AccountService, name: &str) -> String {
    accounts
        .create(name.to_string(), String::new(), "EUR".to_string(), false)
        .await
        .expect("account")
        .id
}

async fn hold(accounts: &AccountService, account_id: &str, asset_id: &str) {
    accounts
        .open_holding(
            account_id,
            asset_id.to_string(),
            entered("2020-01-02"),
            from_surface(10_000_000),
            1_000_000_000,
            1_000_000,
        )
        .await
        .expect("holding");
}

impl Fixture {
    async fn holding(&self, account_id: &str) -> HoldingDetail {
        self.uc
            .get_account_details(account_id, None)
            .await
            .expect("details")
            .holdings
            .into_iter()
            .find(|holding| holding.asset_id == self.asset_id)
            .expect("ACME is held")
    }

    async fn mark(&self, date: &str) -> Result<(), AccountError> {
        self.uc
            .add_split_mark(&self.account_id, &self.asset_id, day(date))
            .await
    }

    async fn restore(&self, date: &str) -> Result<(), AccountError> {
        self.uc
            .remove_split_mark(&self.account_id, &self.asset_id, day(date))
            .await
    }
}

fn dates(splits: &[UnrecordedSplit]) -> Vec<String> {
    splits.iter().map(|split| split.date.to_string()).collect()
}

fn split(day: &str) -> UnrecordedSplit {
    UnrecordedSplit {
        date: crate::shared::domain::iso_date::day(day),
        new: 11,
        old: 10,
    }
}

// MKT-235 / MKT-238 — a mark names the asset and the day, whatever the factor: it sorts
// that split aside, and no other asset's or day's.
#[test]
fn a_mark_sorts_its_split_aside_only() {
    let marks: Marks = [("asset-1".to_string(), "2026-06-12".parse().expect("date"))]
        .into_iter()
        .collect();
    let raw = vec![split("2026-06-12"), split("2026-06-13")];

    let (unrecorded, handled) = sort_by_marks("asset-1", raw.clone(), &marks);
    assert_eq!(unrecorded, vec![split("2026-06-13")]);
    assert_eq!(handled, vec![split("2026-06-12")]);

    let (unrecorded, handled) = sort_by_marks("asset-2", raw.clone(), &marks);
    assert_eq!(unrecorded, raw);
    assert!(handled.is_empty());
}
// MKT-S1 — free shares delivered more than 5 days after the split leave it unrecorded
// (MKT-231); marked as handled in that account, it is no longer unrecorded there and is
// listed among the holding's marked splits with the reported factor (MKT-235); the other
// account holding the asset still shows it unrecorded.
#[tokio::test]
async fn mkt_s1_free_shares_delivered_late_are_marked_as_handled_in_their_account_only() {
    let f = fixture().await;
    let broker = new_account(&f.accounts, "Broker").await;
    hold(&f.accounts, &broker, &f.asset_id).await;
    f.accounts
        .record_free_shares(
            &broker,
            f.asset_id.clone(),
            entered("2026-06-26"),
            1_000_000,
            None,
        )
        .await
        .expect("free shares recorded");
    let late = f.holding(&broker).await;
    assert_eq!(dates(&late.unrecorded_splits), vec![SPLIT_DAY, OTHER_DAY]);

    f.uc.add_split_mark(&broker, &f.asset_id, day(SPLIT_DAY))
        .await
        .expect("marked");

    let marked = f.holding(&broker).await;
    assert_eq!(dates(&marked.unrecorded_splits), vec![OTHER_DAY]);
    assert_eq!(
        marked.marked_splits,
        vec![UnrecordedSplit {
            date: crate::shared::domain::iso_date::day(SPLIT_DAY),
            new: 11,
            old: 10,
        }]
    );
    let untouched = f.holding(&f.account_id).await;
    assert_eq!(
        dates(&untouched.unrecorded_splits),
        vec![SPLIT_DAY, OTHER_DAY]
    );
    assert!(untouched.marked_splits.is_empty());
}

// MKT-235 — the marked splits list a split only while the split would be unrecorded
// without it: once the split is recorded, it is in neither list.
#[tokio::test]
async fn mkt_235_a_mark_on_a_split_recorded_since_is_listed_nowhere() {
    let f = fixture().await;
    f.mark(SPLIT_DAY).await.expect("marked");
    f.accounts
        .record_split(
            &f.account_id,
            f.asset_id.clone(),
            entered(SPLIT_DAY),
            1_100_000,
            None,
        )
        .await
        .expect("split recorded");

    let holding = f.holding(&f.account_id).await;
    assert_eq!(dates(&holding.unrecorded_splits), vec![OTHER_DAY]);
    assert!(holding.marked_splits.is_empty());
}

// MKT-S2 — restoring the mark shows the split unrecorded again (MKT-236).
#[tokio::test]
async fn mkt_s2_a_restored_split_is_unrecorded_again() {
    let f = fixture().await;
    f.mark(SPLIT_DAY).await.expect("marked");

    f.restore(SPLIT_DAY).await.expect("restored");

    let holding = f.holding(&f.account_id).await;
    assert_eq!(
        dates(&holding.unrecorded_splits),
        vec![SPLIT_DAY, OTHER_DAY]
    );
    assert!(holding.marked_splits.is_empty());
}

// MKT-237 — marking a split that is not unrecorded in the account (none reported that day, a
// split recorded, one marked already) and restoring one not marked are refused, each with
// its error; an unknown account is not found.
#[tokio::test]
async fn mkt_237_marks_and_restores_out_of_place_are_refused() {
    let f = fixture().await;
    assert!(matches!(
        f.mark("2026-06-20").await,
        Err(AccountError::SplitNotUnrecorded)
    ));
    assert!(matches!(
        f.restore(SPLIT_DAY).await,
        Err(AccountError::SplitNotMarked)
    ));
    f.mark(SPLIT_DAY).await.expect("marked");
    assert!(matches!(
        f.mark(SPLIT_DAY).await,
        Err(AccountError::SplitNotUnrecorded)
    ));
    f.accounts
        .record_split(
            &f.account_id,
            f.asset_id.clone(),
            entered(OTHER_DAY),
            2_000_000,
            None,
        )
        .await
        .expect("split recorded");
    assert!(matches!(
        f.mark(OTHER_DAY).await,
        Err(AccountError::SplitNotUnrecorded)
    ));
    assert!(matches!(
        f.uc.add_split_mark("no-such-account", &f.asset_id, day(SPLIT_DAY))
            .await,
        Err(AccountError::AccountNotFound { .. })
    ));
}

/// What a later reading reports for the asset instead of what the fixture did.
async fn read_again(f: &Fixture, date: &str, new: i64, old: i64) {
    AssetService::new(
        Box::new(SqliteAssetRepository::new(f.pool.clone())),
        Box::new(SqliteAssetCategoryRepository::new(f.pool.clone())),
        Box::new(SqliteAssetPriceRepository::new(f.pool.clone())),
    )
    .record_reported_splits(
        &f.asset_id,
        day("2000-01-01"),
        &[DatedSplitFactor {
            date: day(date),
            new,
            old,
        }],
    )
    .await
    .expect("read again");
}

// MKT-S3 — a mark names the day, whatever the factor: a later reading that corrects the
// factor keeps the split handled, listed with the factor reported now (MKT-238).
#[tokio::test]
async fn mkt_s3_a_corrected_factor_keeps_the_split_handled() {
    let f = fixture().await;
    f.mark(SPLIT_DAY).await.expect("marked");

    read_again(&f, SPLIT_DAY, 21, 20).await;

    let holding = f.holding(&f.account_id).await;
    assert!(holding.unrecorded_splits.is_empty());
    assert_eq!(
        holding.marked_splits,
        vec![UnrecordedSplit {
            date: crate::shared::domain::iso_date::day(SPLIT_DAY),
            new: 21,
            old: 20,
        }]
    );
}

// MKT-S4 — a later reading that moves the split to another day shows a split unrecorded
// again, on its new day; the mark applies to none (MKT-238).
#[tokio::test]
async fn mkt_s4_a_moved_date_is_unrecorded_again_on_its_new_day() {
    let f = fixture().await;
    f.mark(SPLIT_DAY).await.expect("marked");

    read_again(&f, "2026-06-13", 11, 10).await;

    let holding = f.holding(&f.account_id).await;
    assert_eq!(dates(&holding.unrecorded_splits), vec!["2026-06-13"]);
    assert!(holding.marked_splits.is_empty());
}

// MKT-238 / ACC-006A — deleting the account deletes its split marks, in the same unit.
#[tokio::test]
async fn mkt_238_deleting_the_account_deletes_its_split_marks() {
    let f = fixture().await;
    f.mark(SPLIT_DAY).await.expect("marked");
    let services = crate::shared::infrastructure::container::AppContainer::build(
        f.pool.clone(),
        None,
        None,
        None,
    );
    let deletion = AccountDeletionUseCase::new(
        f.accounts.clone(),
        Arc::new(SqliteTransactionManager::new(f.pool.clone())),
        services.fee_schedules,
        services.holding_notes,
    )
    .with_split_marks(Arc::clone(&f.split_marks));

    deletion
        .delete_account(&f.account_id)
        .await
        .expect("deleted");

    let left = f
        .split_marks
        .of_account(&f.account_id)
        .await
        .expect("marks read");
    assert!(left.is_empty());
}
