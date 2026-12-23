//! The French demo (DEM-010, DEM-011): an invented portfolio — a PEA, a securities account
//! and a life insurance contract — recorded through the core's own services, so it is
//! always written in the form of the version that opens it. Every name and figure is
//! invented.

use crate::shared::domain::iso_date::from_chrono;
use crate::shared::domain::quantity::from_surface;
use std::collections::HashMap;
use std::sync::Arc;

use chrono::{Datelike, Months, NaiveDate};

use crate::context::asset::{AssetClass, AssetService, CreateAssetDTO, SYSTEM_CATEGORY_ID};
use crate::use_cases::portfolio::account_creation::AccountCreationUseCase;
use crate::use_cases::transaction::cash::CashUseCase;
use crate::use_cases::transaction::holding_transaction::HoldingTransactionUseCase;

/// The country whose demo this is (DEM-011).
pub const COUNTRY: &str = "FR";

/// DEM-017 — the demo's date: its prices stop there, and every read of it is made as of it.
pub fn demo_date() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 6, 30).unwrap_or_default()
}

/// The first month the demo holds prices for.
fn start_date() -> NaiveDate {
    NaiveDate::from_ymd_opt(2023, 1, 2).unwrap_or_default()
}

const MICROS: i64 = 1_000_000;
const RATE_ONE: i64 = MICROS;
const FEES: f64 = 1.5;

/// One invented asset: its name, ticker, class, and its price at the start and at the
/// demo's date, in euros.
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

const ATLAS: DemoAsset = asset("Atlas Industries", "ATLS", AssetClass::Stocks, 42.0, 51.3);
const BELLERIVE: DemoAsset = asset("Bellerive Énergie", "BLRV", AssetClass::Stocks, 18.4, 21.9);
const CASSIOPEE: DemoAsset = asset("Cassiopée Santé", "CSPE", AssetClass::Stocks, 96.0, 88.5);
const MONDE: DemoAsset = asset("Monde Actions ETF", "MNDE", AssetClass::ETF, 24.1, 31.7);
const EUROPE: DemoAsset = asset("Europe 600 ETF", "EU60", AssetClass::ETF, 58.2, 66.0);
const DELTA: DemoAsset = asset("Delta Logistique", "DLTL", AssetClass::Stocks, 33.5, 40.2);
const PATRIMOINE: DemoAsset = asset(
    "Fonds Patrimoine Prudent",
    "FPPR",
    AssetClass::MutualFunds,
    112.0,
    121.4,
);
const EURO_FUND: DemoAsset = DemoAsset {
    interest_bearing: true,
    ..asset(
        "Fonds Euro Sérénité",
        "FEUR",
        AssetClass::MutualFunds,
        100.0,
        106.2,
    )
};

const ASSETS: &[&DemoAsset] = &[
    &ATLAS,
    &BELLERIVE,
    &CASSIOPEE,
    &MONDE,
    &EUROPE,
    &DELTA,
    &PATRIMOINE,
    &EURO_FUND,
];

/// An asset's invented price on `date`: a steady path from its start to its end price, with
/// a small wave so the charts are not straight lines.
fn price_on(asset: &DemoAsset, date: NaiveDate) -> f64 {
    let total = (demo_date() - start_date()).num_days().max(1);
    let elapsed = (date - start_date()).num_days().clamp(0, total) as f64;
    let progress = elapsed / total as f64;
    let base = asset.start_price + (asset.end_price - asset.start_price) * progress;
    let wave = (elapsed / 45.0).sin() * 0.03 * base * (1.0 - progress * 0.8);
    ((base + wave) * 100.0).round() / 100.0
}

fn micros(euros: f64) -> i64 {
    (euros * MICROS as f64).round() as i64
}

/// A quantity as a holding keeps it, in hundred-millionths of a unit.
fn units(quantity: f64) -> i64 {
    from_surface(micros(quantity))
}

fn day(year: i32, month: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(year, month, d).unwrap_or_default()
}

/// The services the demo is recorded through.
pub struct Recorders<'a> {
    /// Creates the demo's accounts, with their cash (ACC-025).
    pub creation: &'a AccountCreationUseCase,
    /// Records the demo's transactions.
    pub recorder: &'a HoldingTransactionUseCase,
    /// Records the demo's deposits.
    pub cash: &'a CashUseCase,
    /// Creates the demo's assets and records their prices.
    pub asset_service: &'a Arc<AssetService>,
}

/// The demo's asset ids, by ticker.
struct Ids(HashMap<&'static str, String>);

impl Ids {
    fn of(&self, asset: &DemoAsset) -> anyhow::Result<String> {
        self.0
            .get(asset.reference)
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("demo asset {} not created", asset.reference))
    }
}

/// DEM-010 — records the French demo into an empty portfolio.
pub async fn record_french_demo(r: Recorders<'_>) -> anyhow::Result<()> {
    let ids = assets(&r).await?;
    prices(&r, &ids).await?;
    let pea = account(&r, "PEA", "Banque Horizon", Some("fr_pea")).await?;
    let securities = account(&r, "Compte-titres", "Banque Horizon", None).await?;
    let life = account(
        &r,
        "Assurance vie",
        "Mutuelle Azur",
        Some("fr_assurance_vie"),
    )
    .await?;

    // PEA: three stocks, then a monthly saving plan into two ETFs.
    deposit(&r, &pea, day(2023, 1, 3), 15_000.0).await?;
    buy(&r, &pea, &ids, &ATLAS, day(2023, 1, 16), 120.0).await?;
    buy(&r, &pea, &ids, &BELLERIVE, day(2023, 2, 13), 250.0).await?;
    buy(&r, &pea, &ids, &CASSIOPEE, day(2023, 3, 14), 40.0).await?;
    let mut month = day(2023, 4, 5);
    while month <= demo_date() {
        deposit(&r, &pea, month, 400.0).await?;
        buy(&r, &pea, &ids, &MONDE, month, 10.0).await?;
        if month.month().is_multiple_of(3) {
            buy(&r, &pea, &ids, &EUROPE, month, 3.0).await?;
        }
        month = month + Months::new(1);
    }
    for year in [2023, 2024, 2025, 2026] {
        dividend(&r, &pea, &ids, &ATLAS, day(year, 5, 20), 120.0 * 1.35).await?;
        dividend(&r, &pea, &ids, &BELLERIVE, day(year, 6, 12), 250.0 * 0.62).await?;
    }
    sell(&r, &pea, &ids, &CASSIOPEE, day(2025, 9, 15), 15.0).await?;

    // Securities account: a few stocks, one partly sold with a gain.
    deposit(&r, &securities, day(2023, 2, 1), 20_000.0).await?;
    buy(&r, &securities, &ids, &DELTA, day(2023, 2, 6), 200.0).await?;
    buy(&r, &securities, &ids, &EUROPE, day(2023, 5, 9), 120.0).await?;
    buy(&r, &securities, &ids, &ATLAS, day(2024, 1, 10), 80.0).await?;
    for year in [2023, 2024, 2025] {
        dividend(&r, &securities, &ids, &DELTA, day(year, 7, 8), 200.0 * 0.9).await?;
    }
    sell(&r, &securities, &ids, &DELTA, day(2025, 11, 4), 60.0).await?;

    // Life insurance: a euro fund and a diversified fund, topped up each year.
    for (year, amount) in [
        (2023, 20_000.0),
        (2024, 5_000.0),
        (2025, 5_000.0),
        (2026, 3_000.0),
    ] {
        let date = day(year, 1, 20);
        deposit(&r, &life, date, amount).await?;
        let euro_units = amount * 0.6 / price_on(&EURO_FUND, date);
        let diversified_units = amount * 0.39 / price_on(&PATRIMOINE, date);
        buy(
            &r,
            &life,
            &ids,
            &EURO_FUND,
            date,
            (euro_units * 100.0).floor() / 100.0,
        )
        .await?;
        buy(
            &r,
            &life,
            &ids,
            &PATRIMOINE,
            date,
            (diversified_units * 100.0).floor() / 100.0,
        )
        .await?;
    }
    Ok(())
}

async fn assets(r: &Recorders<'_>) -> anyhow::Result<Ids> {
    let mut ids = HashMap::new();
    for asset in ASSETS {
        let created = r
            .asset_service
            .create_asset(CreateAssetDTO {
                kind: None,
                name: asset.name.to_string(),
                reference: asset.reference.to_string(),
                isin: None,
                class: asset.class.clone(),
                currency: "EUR".to_string(),
                risk_level: asset.class.default_risk(),
                category_id: SYSTEM_CATEGORY_ID.to_string(),
                exchange: None,
                interest_bearing: asset.interest_bearing,
            })
            .await
            .map_err(|e| anyhow::anyhow!("demo asset {}: {e:?}", asset.reference))?;
        ids.insert(asset.reference, created.id);
    }
    Ok(Ids(ids))
}

/// The prices: the first business day of each month, and the demo's date.
async fn prices(r: &Recorders<'_>, ids: &Ids) -> anyhow::Result<()> {
    let mut month = start_date();
    while month < demo_date() {
        for asset in ASSETS {
            record_price(r, &ids.of(asset)?, month, price_on(asset, month)).await?;
        }
        month = month + Months::new(1);
    }
    for asset in ASSETS {
        record_price(r, &ids.of(asset)?, demo_date(), asset.end_price).await?;
    }
    Ok(())
}

async fn account(
    r: &Recorders<'_>,
    name: &str,
    bank: &str,
    wrapper: Option<&str>,
) -> anyhow::Result<String> {
    r.creation
        .create_with_method(
            name.to_string(),
            bank.to_string(),
            "EUR".to_string(),
            false,
            Some(COUNTRY.to_string()),
            wrapper.map(str::to_string),
            None,
            None,
            None,
        )
        .await
        .map(|account| account.id)
        .map_err(|e| anyhow::anyhow!("demo account {name}: {e:?}"))
}

fn text(date: NaiveDate) -> String {
    date.format("%Y-%m-%d").to_string()
}

async fn record_price(
    r: &Recorders<'_>,
    asset_id: &str,
    date: NaiveDate,
    price: f64,
) -> anyhow::Result<()> {
    r.asset_service
        .record_asset_price(asset_id, &text(date), price)
        .await
        .map_err(|e| anyhow::anyhow!("demo price {asset_id} {date}: {e:?}"))
}

async fn deposit(
    r: &Recorders<'_>,
    account_id: &str,
    date: NaiveDate,
    euros: f64,
) -> anyhow::Result<()> {
    r.cash
        .record_deposit(account_id, from_chrono(date), micros(euros), None)
        .await
        .map(|_| ())
        .map_err(|e| anyhow::anyhow!("demo deposit {date}: {e:?}"))
}

async fn buy(
    r: &Recorders<'_>,
    account_id: &str,
    ids: &Ids,
    asset: &DemoAsset,
    date: NaiveDate,
    quantity: f64,
) -> anyhow::Result<()> {
    r.recorder
        .buy_holding(
            account_id,
            ids.of(asset)?,
            from_chrono(date),
            units(quantity),
            micros(price_on(asset, date)),
            RATE_ONE,
            micros(FEES),
            None,
            None,
        )
        .await
        .map(|_| ())
        .map_err(|e| anyhow::anyhow!("demo purchase {} {date}: {e:?}", asset.reference))
}

async fn sell(
    r: &Recorders<'_>,
    account_id: &str,
    ids: &Ids,
    asset: &DemoAsset,
    date: NaiveDate,
    quantity: f64,
) -> anyhow::Result<()> {
    r.recorder
        .sell_holding(
            account_id,
            ids.of(asset)?,
            from_chrono(date),
            units(quantity),
            micros(price_on(asset, date)),
            RATE_ONE,
            micros(FEES),
            None,
            None,
        )
        .await
        .map(|_| ())
        .map_err(|e| anyhow::anyhow!("demo sale {} {date}: {e:?}", asset.reference))
}

async fn dividend(
    r: &Recorders<'_>,
    account_id: &str,
    ids: &Ids,
    asset: &DemoAsset,
    date: NaiveDate,
    euros: f64,
) -> anyhow::Result<()> {
    r.recorder
        .record_dividend(
            account_id,
            ids.of(asset)?,
            from_chrono(date),
            micros(euros),
            RATE_ONE,
            None,
        )
        .await
        .map(|_| ())
        .map_err(|e| anyhow::anyhow!("demo dividend {date}: {e:?}"))
}
