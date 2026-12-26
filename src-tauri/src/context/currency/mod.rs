/// External API and Tauri command handlers (boundary, BC root per B39).
#[cfg(feature = "app")]
pub mod api;
/// Application layer (the `CurrencyService` orchestrator).
pub mod application;
/// Core business entities and repository traits.
pub mod domain;
/// Flat BC error enum (`CurrencyError`).
pub mod error;
/// The free functions the agent calls (AGT-103 to AGT-105).
mod headless_api;
/// Data persistence implementations.
pub mod infrastructure;

// Glob re-export mirrors the asset/account BCs: `collect_commands!` in
// specta_builder.rs resolves each command via `currency::<cmd>`, which needs the
// `#[specta::specta]`-generated companion items re-exported alongside the fns.
// The boundary helper `rate_f64_to_micros` is private, so only the six commands
// surface here.
#[cfg(feature = "app")]
pub use api::*;
pub use application::{CurrencyService, ResolvedRate};
pub(crate) use domain::latest_on_or_before;
pub use domain::{
    CurrencyPair, CurrencyPairRepository, CurrencyPairSummary, CurrencyRate,
    CurrencyRateRepository, CurrencyRateSource, EurSnapshot, PortfolioSetting,
    PortfolioSettingRepository, RateHistoryProvider, RateProvider, ReferenceCurrency,
    DEFAULT_PORTFOLIO_COUNTRY, DEFAULT_REFERENCE_CURRENCY, REFERENCE_CURRENCY_SETTING,
};
pub use error::CurrencyError;
pub use headless_api::{rate_on, rates_of_period, record_rate_by_agent};
pub use infrastructure::{
    ChainedRateProvider, ReqwestEcbClient, ReqwestFrankfurterClient, SqliteCurrencyPairRepository,
    SqliteCurrencyRateRepository, SqlitePortfolioSettingRepository,
};

#[cfg(test)]
pub use domain::rate_provider::MockRateHistoryProvider;
#[cfg(test)]
pub use domain::{
    MockCurrencyPairRepository, MockCurrencyRateRepository, MockPortfolioSettingRepository,
};
