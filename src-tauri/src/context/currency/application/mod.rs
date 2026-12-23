/// The portfolio's settings: its reference currency and its country.
mod portfolio_settings;
/// Application layer: the `CurrencyService` that orchestrates the aggregates.
pub mod service;

pub use service::{CurrencyService, ResolvedRate};
