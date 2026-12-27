//! The demos (DEM-010, DEM-011): one invented portfolio per country, recorded through the
//! core's own services, so it is always written in the form of the version that opens it.
//! Every name and figure is invented.

mod france;
mod germany;
mod united_kingdom;

use crate::context::account::{AccountEntry, AmountPaid, EntryDate};
use std::collections::HashMap;
use std::sync::Arc;

use jiff::civil::Date;
use jiff::ToSpan;

use crate::context::asset::{AssetClass, AssetService, CreateAssetDTO, SYSTEM_CATEGORY_ID};
use crate::context::currency::CurrencyService;
use crate::core::cash::system_cash_asset_id;
use crate::shared::domain::quantity::from_surface;
use crate::use_cases::portfolio::account_creation::AccountCreationUseCase;
use crate::use_cases::transaction::cash::CashUseCase;
use crate::use_cases::transaction::income::IncomeUseCase;
use crate::use_cases::transaction::trade::{TradeFigures, TradeUseCase};

/// The demos shipped, one per country (DEM-011).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Demo {
    France,
    Germany,
    UnitedKingdom,
}

impl Demo {
    /// DEM-011 — the demo of `country` (ISO 3166-1 alpha-2), when one exists.
    pub(super) fn of_country(country: &str) -> Option<Self> {
        [Self::France, Self::Germany, Self::UnitedKingdom]
            .into_iter()
            .find(|demo| demo.country() == country)
    }

    /// DEM-011A — the demo of a computer's `language` (a BCP 47 tag), when one exists: of the
    /// English ones, the United Kingdom's alone.
    pub(super) fn of_language(language: &str) -> Option<Self> {
        let language = language.replace('_', "-").to_ascii_lowercase();
        let mut parts = language.split('-');
        match (parts.next(), parts.any(|part| part == "gb")) {
            (Some("fr"), _) => Some(Self::France),
            (Some("de"), _) => Some(Self::Germany),
            (Some("en"), true) => Some(Self::UnitedKingdom),
            _ => None,
        }
    }

    /// DEM-010A — the portfolio's country in this demo.
    fn country(self) -> &'static str {
        match self {
            Self::France => "FR",
            Self::Germany => "DE",
            Self::UnitedKingdom => "GB",
        }
    }

    /// DEM-010A — the reference currency in this demo, and its accounts' and assets'.
    fn currency(self) -> &'static str {
        match self {
            Self::France | Self::Germany => "EUR",
            Self::UnitedKingdom => "GBP",
        }
    }

    /// DEM-010, DEM-010A — records the demo, its settings included, into an empty portfolio.
    pub(super) async fn record(self, services: Recorders<'_>) -> anyhow::Result<()> {
        services
            .currency
            .set_portfolio_country(self.country())
            .await?;
        services
            .currency
            .set_reference_currency(self.currency())
            .await?;
        match self {
            Self::France => france::record(services).await,
            Self::Germany => germany::record(services).await,
            Self::UnitedKingdom => united_kingdom::record(services).await,
        }
    }
}

/// DEM-017 — the demos' date: their prices stop there, and every read is made as of it.
pub(super) fn demo_date() -> Date {
    day(2026, 6, 30)
}

/// The first month the demos hold prices for.
fn start_date() -> Date {
    day(2023, 1, 2)
}

const MICROS: i64 = 1_000_000;
const RATE_ONE: i64 = MICROS;
const FEES: f64 = 1.5;

/// One invented asset: its name, ticker, class, and its price at the start and at the
/// demo's date, in the demo's currency.
struct DemoAsset {
    name: &'static str,
    reference: &'static str,
    class: AssetClass,
    interest_bearing: bool,
    start_price: f64,
    end_price: f64,
}

const fn asset(
    name: &'static str,
    reference: &'static str,
    class: AssetClass,
    start_price: f64,
    end_price: f64,
) -> DemoAsset {
    DemoAsset {
        name,
        reference,
        class,
        interest_bearing: false,
        start_price,
        end_price,
    }
}

/// An asset's invented price on `date`: a steady path from its start to its end price, with
/// a small wave so the charts are not straight lines.
fn price_on(asset: &DemoAsset, date: Date) -> f64 {
    let total = (demo_date() - start_date()).get_days().max(1);
    let elapsed = f64::from((date - start_date()).get_days().clamp(0, total));
    let progress = elapsed / f64::from(total);
    let base = asset.start_price + (asset.end_price - asset.start_price) * progress;
    let wave = (elapsed / 45.0).sin() * 0.03 * base * (1.0 - progress * 0.8);
    ((base + wave) * 100.0).round() / 100.0
}

fn micros(amount: f64) -> i64 {
    (amount * MICROS as f64).round() as i64
}

/// A quantity as a holding keeps it, in hundred-millionths of a unit.
fn units(quantity: f64) -> i64 {
    from_surface(micros(quantity))
}

/// A date of the demo, entered on the day itself.
fn entered(date: Date) -> EntryDate {
    EntryDate::on_the_day(date)
}

fn day(year: i16, month: i8, d: i8) -> Date {
    Date::new(year, month, d).unwrap_or_default()
}

/// The `day` of each month from `first` to the demo's date.
fn monthly(first: Date) -> impl Iterator<Item = Date> {
    (0..)
        .map(move |months: i32| first.saturating_add(months.months()))
        .take_while(|date| *date <= demo_date())
}

/// The services a demo is recorded through.
pub(super) struct Recorders<'a> {
    /// Creates the demo's accounts, with their cash (ACC-025).
    pub creation: &'a AccountCreationUseCase,
    /// Records the demo's purchases and sales.
    pub trade: &'a TradeUseCase,
    /// Records the demo's dividends and interest.
    pub income: &'a IncomeUseCase,
    /// Records the demo's deposits.
    pub cash: &'a CashUseCase,
    /// Creates the demo's assets and records their prices.
    pub asset_service: &'a Arc<AssetService>,
    /// Sets the demo's country and reference currency (DEM-010A).
    pub currency: &'a CurrencyService,
}

/// A demo being recorded: its services, its assets once created.
struct Book<'a> {
    demo: Demo,
    services: Recorders<'a>,
    /// The assets' ids, by ticker.
    ids: HashMap<&'static str, String>,
}

impl<'a> Book<'a> {
    /// Creates `assets` with their prices: the first business day of each month, and the
    /// demo's date.
    async fn open(
        demo: Demo,
        services: Recorders<'a>,
        assets: &[&DemoAsset],
    ) -> anyhow::Result<Self> {
        let mut ids = HashMap::new();
        for asset in assets {
            let created = services
                .asset_service
                .create_asset(CreateAssetDTO {
                    kind: None,
                    name: asset.name.to_string(),
                    reference: asset.reference.to_string(),
                    isin: None,
                    class: asset.class.clone(),
                    currency: demo.currency().to_string(),
                    risk_level: asset.class.default_risk(),
                    category_id: SYSTEM_CATEGORY_ID.to_string(),
                    exchange: None,
                    interest_bearing: asset.interest_bearing,
                })
                .await
                .map_err(|e| anyhow::anyhow!("demo asset {}: {e:?}", asset.reference))?;
            ids.insert(asset.reference, created.id);
        }
        let book = Self {
            demo,
            services,
            ids,
        };
        for month in monthly(start_date()) {
            for asset in assets {
                book.price(asset, month, price_on(asset, month)).await?;
            }
        }
        for asset in assets {
            book.price(asset, demo_date(), asset.end_price).await?;
        }
        Ok(book)
    }

    fn id_of(&self, asset: &DemoAsset) -> anyhow::Result<String> {
        self.ids
            .get(asset.reference)
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("demo asset {} not created", asset.reference))
    }

    async fn price(&self, asset: &DemoAsset, date: Date, price: f64) -> anyhow::Result<()> {
        self.services
            .asset_service
            .record_asset_price(&self.id_of(asset)?, date, price)
            .await
            .map_err(|e| anyhow::anyhow!("demo price {} {date}: {e:?}", asset.reference))
    }

    async fn account(
        &self,
        name: &str,
        bank: &str,
        wrapper: Option<&str>,
    ) -> anyhow::Result<String> {
        self.services
            .creation
            .create_with_method(
                AccountEntry {
                    name: name.to_string(),
                    bank_name: bank.to_string(),
                    currency: self.demo.currency().to_string(),
                    management_fees_enabled: false,
                    country: Some(self.demo.country().to_string()),
                    wrapper: wrapper.map(str::to_string),
                },
                None,
                None,
                None,
            )
            .await
            .map(|account| account.id)
            .map_err(|e| anyhow::anyhow!("demo account {name}: {e:?}"))
    }

    async fn deposit(&self, account: &str, date: Date, amount: f64) -> anyhow::Result<()> {
        self.services
            .cash
            .record_deposit(account, entered(date), micros(amount), None)
            .await
            .map(|_| ())
            .map_err(|e| anyhow::anyhow!("demo deposit {date}: {e:?}"))
    }

    async fn buy(
        &self,
        account: &str,
        asset: &DemoAsset,
        date: Date,
        quantity: f64,
    ) -> anyhow::Result<()> {
        self.services
            .trade
            .buy_holding(
                account,
                TradeFigures {
                    asset_id: self.id_of(asset)?,
                    date: entered(date),
                    quantity: units(quantity),
                    unit_price: micros(price_on(asset, date)),
                    exchange_rate: Some(RATE_ONE),
                    fees: micros(FEES),
                    total_amount: None,
                    note: None,
                },
            )
            .await
            .map(|_| ())
            .map_err(|e| anyhow::anyhow!("demo purchase {} {date}: {e:?}", asset.reference))
    }

    /// Buys what `amount` pays of `asset`, in hundredths of a unit.
    async fn buy_for(
        &self,
        account: &str,
        asset: &DemoAsset,
        date: Date,
        amount: f64,
    ) -> anyhow::Result<()> {
        let quantity = (amount / price_on(asset, date) * 100.0).floor() / 100.0;
        self.buy(account, asset, date, quantity).await
    }

    async fn sell(
        &self,
        account: &str,
        asset: &DemoAsset,
        date: Date,
        quantity: f64,
    ) -> anyhow::Result<()> {
        self.services
            .trade
            .sell_holding(
                account,
                TradeFigures {
                    asset_id: self.id_of(asset)?,
                    date: entered(date),
                    quantity: units(quantity),
                    unit_price: micros(price_on(asset, date)),
                    exchange_rate: Some(RATE_ONE),
                    fees: micros(FEES),
                    total_amount: None,
                    note: None,
                },
            )
            .await
            .map(|_| ())
            .map_err(|e| anyhow::anyhow!("demo sale {} {date}: {e:?}", asset.reference))
    }

    async fn dividend(
        &self,
        account: &str,
        asset: &DemoAsset,
        date: Date,
        amount: f64,
    ) -> anyhow::Result<()> {
        self.services
            .income
            .record_dividend(
                account,
                self.id_of(asset)?,
                entered(date),
                AmountPaid::new(micros(amount), None, Some(RATE_ONE)),
                None,
            )
            .await
            .map(|_| ())
            .map_err(|e| anyhow::anyhow!("demo dividend {} {date}: {e:?}", asset.reference))
    }

    /// Interest of `amount` credited on the account's cash (INT-023).
    async fn cash_interest(&self, account: &str, date: Date, amount: f64) -> anyhow::Result<()> {
        self.services
            .income
            .record_interest(
                account,
                system_cash_asset_id(self.demo.currency()),
                entered(date),
                None,
                Some(micros(amount)),
                None,
            )
            .await
            .map(|_| ())
            .map_err(|e| anyhow::anyhow!("demo interest {date}: {e:?}"))
    }
}

#[cfg(test)]
#[path = "mod_tests.rs"]
mod tests;
