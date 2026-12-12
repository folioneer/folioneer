use anyhow::Result;
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use specta::Type;

/// GPF-011 — the setting naming the currency the portfolio is reported in.
pub const REFERENCE_CURRENCY_SETTING: &str = "reference_currency";

/// GPF-011 — the reference currency of a portfolio that never chose one.
pub const DEFAULT_REFERENCE_CURRENCY: &str = "EUR";

/// ACC-041A — the setting naming the portfolio's country.
pub const PORTFOLIO_COUNTRY_SETTING: &str = "portfolio_country";

/// ACC-041A — the country of a portfolio that never set one.
pub const DEFAULT_PORTFOLIO_COUNTRY: &str = "FR";

/// ACC-041C — a portfolio's country is two upper-case letters (ISO 3166-1 alpha-2), as an
/// account's (ACC-041), which the account context checks the same way; whether the code is
/// assigned is not checked.
pub fn country_well_formed(country: &str) -> bool {
    country.len() == 2 && country.chars().all(|c| c.is_ascii_uppercase())
}

/// FXR-127 — the reference currency, with every ISO 4217 code it may be set to, in code order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct ReferenceCurrency {
    /// The currency the portfolio is reported in (GPF-011, FXR-122).
    pub currency: String,
    /// Every ISO 4217 code, in code order.
    pub choices: Vec<String>,
}

/// FXR-127 — every ISO 4217 code, in code order.
pub fn currency_codes() -> Vec<String> {
    use iso_currency::{Currency, IntoEnumIterator};
    let mut codes: Vec<String> = Currency::iter()
        .map(|currency| currency.code().to_string())
        .collect();
    codes.sort();
    codes.dedup();
    codes
}

/// A portfolio-wide setting, one per name (GPF-011).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortfolioSetting {
    /// The setting's name, its identity.
    pub name: String,
    /// Its value, as text.
    pub value: String,
}

/// Persistence of the portfolio settings.
#[cfg_attr(test, mockall::automock)]
#[async_trait]
pub trait PortfolioSettingRepository: Send + Sync {
    /// The value of the setting `name`, when one is stored.
    async fn get(&self, name: &str) -> Result<Option<String>>;

    /// Stores `setting`, in place of the value its name had.
    async fn set(&self, setting: &PortfolioSetting) -> Result<()>;
}
