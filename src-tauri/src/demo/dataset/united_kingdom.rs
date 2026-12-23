//! The British demo: a Stocks & Shares ISA, a SIPP and a General Investment Account, in
//! pounds sterling.

use super::*;

const GLOBAL: DemoAsset = asset("Global Shares ETF", "GLSH", AssetClass::ETF, 62.5, 84.9);
const UK_LARGE: DemoAsset = asset("UK Large Companies ETF", "UKLC", AssetClass::ETF, 7.2, 8.9);
const RETIREMENT: DemoAsset = asset(
    "Steady Retirement Fund",
    "STRF",
    AssetClass::MutualFunds,
    146.0,
    171.3,
);
const THORNFIELD: DemoAsset = asset("Thornfield Foods", "THRN", AssetClass::Stocks, 14.8, 17.6);
const PENHALLOW: DemoAsset = asset("Penhallow Marine", "PNHL", AssetClass::Stocks, 38.2, 33.9);

/// DEM-010 — records the British demo into an empty portfolio.
pub(super) async fn record(services: Recorders<'_>) -> anyhow::Result<()> {
    let assets = [&GLOBAL, &UK_LARGE, &RETIREMENT, &THORNFIELD, &PENHALLOW];
    let book = Book::open(Demo::UnitedKingdom, services, &assets).await?;
    let isa = book
        .account("Stocks & Shares ISA", "Harbour & Wells", Some("brokerage"))
        .await?;
    let sipp = book
        .account("SIPP", "Oakhurst Pensions", Some("pension"))
        .await?;
    let general = book
        .account(
            "General Investment Account",
            "Harbour & Wells",
            Some("brokerage"),
        )
        .await?;

    // ISA: a sum once each tax year, then a monthly purchase.
    for year in [2023, 2024, 2025, 2026] {
        let paid_in = day(year, 4, 11);
        book.deposit(&isa, paid_in, 6_000.0).await?;
        book.buy_for(&isa, &GLOBAL, paid_in, 4_500.0).await?;
        book.buy_for(&isa, &UK_LARGE, paid_in, 1_400.0).await?;
    }
    for month in monthly(day(2023, 5, 3)) {
        book.deposit(&isa, month, 250.0).await?;
        book.buy_for(&isa, &GLOBAL, month, 245.0).await?;
    }

    // SIPP: one fund, topped up every month.
    book.deposit(&sipp, day(2023, 1, 12), 18_000.0).await?;
    book.buy_for(&sipp, &RETIREMENT, day(2023, 1, 16), 17_900.0)
        .await?;
    for month in monthly(day(2023, 2, 6)) {
        book.deposit(&sipp, month, 400.0).await?;
        book.buy_for(&sipp, &RETIREMENT, month, 395.0).await?;
    }

    // General Investment Account: two stocks, one partly sold with a gain.
    book.deposit(&general, day(2023, 2, 1), 9_000.0).await?;
    book.buy(&general, &THORNFIELD, day(2023, 2, 7), 300.0)
        .await?;
    book.buy(&general, &PENHALLOW, day(2023, 3, 21), 100.0)
        .await?;
    for year in [2023, 2024, 2025] {
        book.dividend(&general, &THORNFIELD, day(year, 7, 14), 300.0 * 0.52)
            .await?;
        book.dividend(&general, &PENHALLOW, day(year, 9, 22), 100.0 * 1.1)
            .await?;
    }
    book.sell(&general, &THORNFIELD, day(2025, 11, 18), 120.0)
        .await?;
    Ok(())
}
