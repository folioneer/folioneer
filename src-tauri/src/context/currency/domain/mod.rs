/// Cross-rate computation from EUR-base snapshots (FXR-080/082/083).
pub mod cross_rate;
/// CurrencyPair aggregate, repository trait, and CurrencyPairSummary.
pub mod currency_pair;
/// CurrencyRate aggregate, repository trait, and CurrencyRateSource.
pub mod currency_rate;
/// Portfolio-wide settings and their repository trait (GPF-011).
pub mod portfolio_setting;
/// RateProvider trait and EurSnapshot (ADR-009, FXR-070).
pub mod rate_provider;

pub use currency_pair::{CurrencyPair, CurrencyPairRepository, CurrencyPairSummary};
pub(crate) use currency_rate::latest_on_or_before;
pub use currency_rate::{date_entered, CurrencyRate, CurrencyRateRepository, CurrencyRateSource};
pub use portfolio_setting::{
    country_well_formed, currency_codes, PortfolioSetting, PortfolioSettingRepository,
    ReferenceCurrency, DEFAULT_PORTFOLIO_COUNTRY, DEFAULT_REFERENCE_CURRENCY,
    PORTFOLIO_COUNTRY_SETTING, REFERENCE_CURRENCY_SETTING,
};
pub use rate_provider::{EurSnapshot, RateHistoryProvider, RateProvider};

#[cfg(test)]
pub use currency_pair::MockCurrencyPairRepository;
#[cfg(test)]
pub use currency_rate::MockCurrencyRateRepository;
#[cfg(test)]
pub use portfolio_setting::MockPortfolioSettingRepository;
