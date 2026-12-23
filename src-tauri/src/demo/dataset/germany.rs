//! The German demo: a Depot with an ETF savings plan, and a cash account that earns interest.

use chrono::Datelike;

use super::*;

const WORLD: DemoAsset = asset("Welt Aktien ETF", "WLTA", AssetClass::ETF, 71.4, 98.6);
const EMERGING: DemoAsset = asset("Schwellenländer ETF", "SWLE", AssetClass::ETF, 27.8, 33.1);
const RHEINWERK: DemoAsset = asset(
    "Rheinwerk Maschinen",
    "RHWK",
    AssetClass::Stocks,
    64.0,
    79.5,
);
const NORDLICHT: DemoAsset = asset("Nordlicht Energie", "NLCH", AssetClass::Stocks, 22.6, 19.3);

/// DEM-010 — records the German demo into an empty portfolio.
pub(super) async fn record(services: Recorders<'_>) -> anyhow::Result<()> {
    let assets = [&WORLD, &EMERGING, &RHEINWERK, &NORDLICHT];
    let book = Book::open(Demo::Germany, services, &assets).await?;
    let depot = book
        .account("Depot", "Bank Morgenstern", Some("de_depot"))
        .await?;
    let savings = book
        .account("Tagesgeld", "Sparbank Lindenau", Some("savings"))
        .await?;

    // Depot: two stocks, then a savings plan into two ETFs, every month.
    book.deposit(&depot, day(2023, 1, 9), 12_000.0).await?;
    book.buy(&depot, &RHEINWERK, day(2023, 1, 16), 90.0).await?;
    book.buy(&depot, &NORDLICHT, day(2023, 2, 14), 180.0)
        .await?;
    for month in monthly(day(2023, 3, 1)) {
        book.deposit(&depot, month, 500.0).await?;
        book.buy_for(&depot, &WORLD, month, 350.0).await?;
        book.buy_for(&depot, &EMERGING, month, 145.0).await?;
    }
    for year in [2023, 2024, 2025, 2026] {
        book.dividend(&depot, &RHEINWERK, day(year, 5, 16), 90.0 * 1.8)
            .await?;
        // A third of Nordlicht is sold in October 2025: the next dividend is paid on the rest.
        let shares = if year > 2025 { 120.0 } else { 180.0 };
        book.dividend(&depot, &NORDLICHT, day(year, 6, 6), shares * 0.45)
            .await?;
    }
    book.sell(&depot, &NORDLICHT, day(2025, 10, 21), 60.0)
        .await?;

    // Cash account: topped up each year, its interest credited at the end of each quarter.
    let mut balance = 15_000.0;
    book.deposit(&savings, day(2023, 1, 9), balance).await?;
    for month in monthly(day(2023, 1, 28)) {
        if month.month() == 1 && month.year() > 2023 {
            book.deposit(&savings, month, 2_000.0).await?;
            balance += 2_000.0;
        }
        if month.month().is_multiple_of(3) {
            // 2 % a year, paid by quarter.
            let interest = (balance * 0.5).round() / 100.0;
            book.cash_interest(&savings, month, interest).await?;
            balance += interest;
        }
    }
    Ok(())
}
