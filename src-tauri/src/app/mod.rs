//! The Tauri shell: the window's assembly, its demo guard and its price-fetching paths.

/// The invoke guard of the demo (DEM-020 to DEM-023A).
mod demo_guard;
/// The price-fetching paths of the composition root (MKT-210, SPF-070).
mod price_fetching;
/// The assembly of the window (`run()`).
mod run;

pub use run::run;
