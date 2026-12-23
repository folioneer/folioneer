//! The French demo: a PEA, a securities account and a life insurance contract.

use chrono::Datelike;

use super::*;

const ATLAS: DemoAsset = asset("Atlas Industries", "ATLS", AssetClass::Stocks, 42.0, 51.3);
const BELLERIVE: DemoAsset = asset("Bellerive Énergie", "BLRV", AssetClass::Stocks, 18.4, 21.9);
const CASSIOPEE: DemoAsset = asset("Cassiopée Santé", "CSPE", AssetClass::Stocks, 96.0, 88.5);
const WORLD: DemoAsset = asset("Monde Actions ETF", "MNDE", AssetClass::ETF, 24.1, 31.7);
const EUROPE: DemoAsset = asset("Europe 600 ETF", "EU60", AssetClass::ETF, 58.2, 66.0);
const DELTA: DemoAsset = asset("Delta Logistique", "DLTL", AssetClass::Stocks, 33.5, 40.2);
const CAUTIOUS: DemoAsset = asset(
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
    &ATLAS, &BELLERIVE, &CASSIOPEE, &WORLD, &EUROPE, &DELTA, &CAUTIOUS, &EURO_FUND,
];

/// DEM-010 — records the French demo into an empty portfolio.
pub(super) async fn record(services: Recorders<'_>) -> anyhow::Result<()> {
    let book = Book::open(Demo::France, services, ASSETS).await?;
    let pea = book
        .account("PEA", "Banque Horizon", Some("fr_pea"))
        .await?;
    let securities = book
        .account("Compte-titres", "Banque Horizon", None)
        .await?;
    let life = book
        .account("Assurance vie", "Mutuelle Azur", Some("fr_assurance_vie"))
        .await?;

    // PEA: three stocks, then a monthly saving plan into two ETFs.
    book.deposit(&pea, day(2023, 1, 3), 15_000.0).await?;
    book.buy(&pea, &ATLAS, day(2023, 1, 16), 120.0).await?;
    book.buy(&pea, &BELLERIVE, day(2023, 2, 13), 250.0).await?;
    book.buy(&pea, &CASSIOPEE, day(2023, 3, 14), 40.0).await?;
    for month in monthly(day(2023, 4, 5)) {
        book.deposit(&pea, month, 400.0).await?;
        book.buy(&pea, &WORLD, month, 10.0).await?;
        if month.month().is_multiple_of(3) {
            book.buy(&pea, &EUROPE, month, 3.0).await?;
        }
    }
    for year in [2023, 2024, 2025, 2026] {
        book.dividend(&pea, &ATLAS, day(year, 5, 20), 120.0 * 1.35)
            .await?;
        book.dividend(&pea, &BELLERIVE, day(year, 6, 12), 250.0 * 0.62)
            .await?;
    }
    book.sell(&pea, &CASSIOPEE, day(2025, 9, 15), 15.0).await?;

    // Securities account: a few stocks, one partly sold with a gain.
    book.deposit(&securities, day(2023, 2, 1), 20_000.0).await?;
    book.buy(&securities, &DELTA, day(2023, 2, 6), 200.0)
        .await?;
    book.buy(&securities, &EUROPE, day(2023, 5, 9), 120.0)
        .await?;
    book.buy(&securities, &ATLAS, day(2024, 1, 10), 80.0)
        .await?;
    for year in [2023, 2024, 2025] {
        book.dividend(&securities, &DELTA, day(year, 7, 8), 200.0 * 0.9)
            .await?;
    }
    book.sell(&securities, &DELTA, day(2025, 11, 4), 60.0)
        .await?;

    // Life insurance: a euro fund and a diversified fund, topped up each year.
    for (year, amount) in [
        (2023, 20_000.0),
        (2024, 5_000.0),
        (2025, 5_000.0),
        (2026, 3_000.0),
    ] {
        let date = day(year, 1, 20);
        book.deposit(&life, date, amount).await?;
        book.buy_for(&life, &EURO_FUND, date, amount * 0.6).await?;
        book.buy_for(&life, &CAUTIOUS, date, amount * 0.39).await?;
    }
    Ok(())
}
