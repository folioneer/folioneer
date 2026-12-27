//! What the market data use cases share — owned by none of them, so no use case has to
//! import from another (B18): among them the computer's price fetch log (ddd-divergences #14).

/// The External provider this computer chose (MKT-214), which every fetching use case goes
/// through and whose choice `price_provider_choice` changes.
pub mod chosen_price_provider;
/// Why this installation's last fetch could not price an asset (MKT-220), written by
/// `asset_price_fetch` and `scheduled_fetch`, read by `price_fetch_failures`.
pub mod price_fetch_failures;
/// This installation's price fetch log (MKT-201), written by `asset_price_fetch` and
/// `scheduled_fetch`, read by `price_freshness`.
pub mod price_fetch_log;
/// Price Movement report arithmetic (PMV spec) — pure, synchronous.
pub mod price_movement;
/// Shared fetch-scope builder (SPF-040) reused by `asset_price_fetch` and `scheduled_fetch`.
pub mod scope;
