//! The market data theme: the use cases that fetch, backfill and read the prices and the
//! currency rates from the providers, and what they share.

/// Asset price auto-fetch: retrieves prices from the build's External provider on launch and user demand (MKT-100+).
pub mod asset_price_fetch;
/// Asset Web Lookup: OpenFIGI search to pre-fill the Add Asset form (WEB).
pub mod asset_web_lookup;
/// What this build can do, read by the interface (MKT-211).
pub mod capabilities;
/// A price recorded, previewed and read by its asset's name (CLI-029, AGT-062, AGT-071).
pub mod named_price;
/// Why this installation's last fetch left each asset unpriced (MKT-221).
pub mod price_fetch_failures;
/// Price freshness: newest price date among held assets and the last fetch on this device (MKT-200–203).
pub mod price_freshness;
/// Price history backfill of one holding over the period the account held it (MKT-190–199).
pub mod price_history_backfill;
/// The External provider chosen on this computer (MKT-214).
pub mod price_provider_choice;
/// Historical exchange-rate backfill for every persisted pair (FXR-110–114).
pub mod rate_history_backfill;
/// Launch rate refresh for every persisted pair, in every build (FXR-075).
pub mod rate_refresh;
/// Scheduled Price Fetch: daily download of closing prices and exchange rates, even while the app is closed (SPF spec).
pub mod scheduled_fetch;
/// What the theme's use cases share.
pub mod shared;
