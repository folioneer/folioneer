//! A portfolio for the integration tests: the services the application builds, over an
//! in-memory database, and the data a person would have recorded through them.
#![allow(dead_code)] // each test binary compiles this file and uses its own part of it

use folioneer_lib::context::account::EntryDate;
use folioneer_lib::use_cases::transaction::trade::TradeFigures;
use std::sync::Arc;

use folioneer_lib::context::asset::{AssetClass, AssetKind, CreateAssetDTO};
use folioneer_lib::context::currency::{RateHistoryProvider, RateProvider};
use folioneer_lib::core::SideEffectEventBus;
use folioneer_lib::shared::domain::quantity::from_surface;
use folioneer_lib::shared::infrastructure::container::AppContainer;
use folioneer_lib::use_cases::transaction::correction::CorrectionUseCase;
use folioneer_lib::use_cases::transaction::split::SplitUseCase;
use folioneer_lib::use_cases::transaction::trade::TradeUseCase;

pub struct Portfolio {
    pub services: AppContainer,
    pub pool: sqlx::SqlitePool,
}

/// What the services reach outside the database; none unless a test gives one.
#[derive(Default)]
pub struct Outside {
    pub rates: Option<Arc<dyn RateProvider>>,
    pub rate_history: Option<Arc<dyn RateHistoryProvider>>,
    pub bus: Option<Arc<SideEffectEventBus>>,
}

impl Portfolio {
    pub async fn new() -> Self {
        Self::reaching(Outside::default()).await
    }

    pub async fn reaching(outside: Outside) -> Self {
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .expect("test pool");
        sqlx::migrate!("./migrations")
            .run(&pool)
            .await
            .expect("migrations");
        Self {
            services: AppContainer::build(
                pool.clone(),
                outside.rates,
                outside.rate_history,
                outside.bus,
            ),
            pool,
        }
    }

    /// An account of the profile in use; its id.
    pub async fn account(&self, name: &str, currency: &str) -> String {
        self.services
            .account_service
            .create(name.into(), String::new(), currency.into(), false)
            .await
            .expect("account")
            .id
    }

    /// A stock known by `reference`; its id.
    pub async fn stock(&self, reference: &str, currency: &str) -> String {
        self.asset(AssetClass::Stocks, reference, currency).await
    }

    /// A crypto asset known by `symbol`; its id.
    pub async fn crypto(&self, symbol: &str, currency: &str) -> String {
        self.asset(AssetClass::DigitalAsset, symbol, currency).await
    }

    async fn asset(&self, class: AssetClass, reference: &str, currency: &str) -> String {
        self.services
            .asset_service
            .create_asset(CreateAssetDTO {
                kind: Some(AssetKind::of(&class, None)),
                name: reference.into(),
                reference: reference.into(),
                isin: None,
                class,
                currency: currency.into(),
                risk_level: 3,
                exchange: None,
                interest_bearing: false,
            })
            .await
            .expect("asset")
            .id
    }

    /// `units` of the asset brought into the account at `price` each, in whole units.
    pub async fn opened(&self, account: &str, asset: &str, date: &str, units: i64, price: i64) {
        self.services
            .account_service
            .open_holding(
                account,
                asset.into(),
                EntryDate::on_the_day(date.parse().expect("a date written YYYY-MM-DD")),
                from_surface(units * 1_000_000),
                units * price * 1_000_000,
                1_000_000,
            )
            .await
            .expect("opening balance");
    }

    /// `units` of the asset bought at `price` each, in whole units, with the money paid in for
    /// it the same day.
    pub async fn bought(&self, account: &str, asset: &str, date: &str, units: i64, price: i64) {
        let date = EntryDate::on_the_day(date.parse().expect("a date written YYYY-MM-DD"));
        let paid = units * price * 1_000_000;
        self.services
            .account_service
            .record_deposit(account, date, paid, None)
            .await
            .expect("deposit");
        self.trade()
            .buy_holding(
                account,
                TradeFigures {
                    asset_id: asset.into(),
                    date,
                    quantity: from_surface(units * 1_000_000),
                    unit_price: price * 1_000_000,
                    exchange_rate: Some(1_000_000),
                    fees: 0,
                    total_amount: None,
                    note: None,
                },
            )
            .await
            .expect("purchase");
    }

    /// `units` of the asset sold at `price` each, in whole units.
    pub async fn sold(&self, account: &str, asset: &str, date: &str, units: i64, price: i64) {
        self.trade()
            .sell_holding(
                account,
                TradeFigures {
                    asset_id: asset.into(),
                    date: EntryDate::on_the_day(date.parse().expect("a date written YYYY-MM-DD")),
                    quantity: from_surface(units * 1_000_000),
                    unit_price: price * 1_000_000,
                    exchange_rate: Some(1_000_000),
                    fees: 0,
                    total_amount: None,
                    note: None,
                },
            )
            .await
            .expect("sale");
    }

    /// The use case a person records an opening balance, a purchase or a sale through.
    pub fn trade(&self) -> TradeUseCase {
        TradeUseCase::new(
            Arc::clone(&self.services.account_service),
            Arc::clone(&self.services.asset_service) as _,
        )
    }

    /// The use case a person splits a holding through.
    pub fn splits(&self) -> SplitUseCase {
        SplitUseCase::new(
            Arc::clone(&self.services.account_service),
            Arc::clone(&self.services.asset_service) as _,
        )
    }

    /// The use case a person corrects a transaction through.
    pub fn recording(&self) -> CorrectionUseCase {
        CorrectionUseCase::new(
            Arc::clone(&self.services.account_service),
            Arc::clone(&self.services.asset_service) as _,
        )
    }

    /// The asset's price on a day.
    pub async fn priced(&self, asset: &str, date: &str, price: f64) {
        self.services
            .asset_service
            .record_asset_price(
                asset,
                date.parse().expect("a date written YYYY-MM-DD"),
                price,
            )
            .await
            .expect("price");
    }

    /// The days the asset has a price on, the first first.
    pub async fn price_days(&self, asset: &str) -> Vec<String> {
        let prices = self.services.asset_service.get_asset_prices(asset).await;
        let mut days: Vec<String> = prices
            .expect("prices")
            .into_iter()
            .map(|price| price.date.to_string())
            .collect();
        days.sort();
        days
    }

    /// Every read and write of `table` fails from now on, as on a damaged file.
    pub async fn damaged(&self, table: &str) {
        self.run(&format!("ALTER TABLE {table} RENAME TO {table}_gone"))
            .await;
    }

    /// The transactions of this account alone cannot be read any more.
    pub async fn garbled(&self, account: &str) {
        self.run(&format!(
            "UPDATE transactions SET date = '?' WHERE account_id = '{account}'"
        ))
        .await;
    }

    /// Every new row of `table` for this asset is refused from now on, as on a full disk.
    pub async fn unwritable(&self, table: &str, asset: &str) {
        self.run(&format!(
            "CREATE TRIGGER unwritable_{table} BEFORE INSERT ON {table} \
             WHEN NEW.asset_id = '{asset}' BEGIN SELECT RAISE(ABORT, 'disk full'); END"
        ))
        .await;
    }

    async fn run(&self, statement: &str) {
        sqlx::query(sqlx::AssertSqlSafe(statement.to_string()))
            .execute(&self.pool)
            .await
            .expect("the database is changed");
    }
}
