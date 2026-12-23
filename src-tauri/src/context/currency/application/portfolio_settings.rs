//! The portfolio's settings the `currency` context keeps: its reference currency (GPF-011) and
//! its country (ACC-041A).

use std::result::Result as StdResult;

use super::CurrencyService;
use crate::context::currency::domain::currency_codes;
use crate::context::currency::domain::currency_pair::validate_iso4217;
use crate::context::currency::domain::{
    country_well_formed, PortfolioSetting, PortfolioSettingRepository, ReferenceCurrency,
    DEFAULT_PORTFOLIO_COUNTRY, DEFAULT_REFERENCE_CURRENCY, PORTFOLIO_COUNTRY_SETTING,
    REFERENCE_CURRENCY_SETTING,
};
use crate::context::currency::error::CurrencyError;
use crate::core::{Event, BACKEND};

impl CurrencyService {
    /// Attaches the portfolio settings (GPF-011); the application always does. Without
    /// them — a test's service only — the reference currency is the default, and storing a
    /// setting fails.
    pub fn with_setting_repo(mut self, setting_repo: Box<dyn PortfolioSettingRepository>) -> Self {
        self.setting_repo = Some(setting_repo);
        self
    }

    /// GPF-011 — the currency the portfolio is reported in: the one chosen, else EUR — also
    /// when the value stored is not an ISO 4217 code, so no total breaks on it.
    pub async fn reference_currency(&self) -> StdResult<String, CurrencyError> {
        let Some(repo) = &self.setting_repo else {
            return Ok(DEFAULT_REFERENCE_CURRENCY.to_string());
        };
        let chosen = repo.get(REFERENCE_CURRENCY_SETTING).await.map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "reference_currency: repository failure");
            CurrencyError::DatabaseError
        })?;
        Ok(match chosen {
            Some(chosen) if validate_iso4217(&chosen).is_ok() => chosen,
            Some(chosen) => {
                tracing::warn!(target: BACKEND, value = %chosen, "reference_currency: stored value is not ISO 4217; the default applies");
                DEFAULT_REFERENCE_CURRENCY.to_string()
            }
            None => DEFAULT_REFERENCE_CURRENCY.to_string(),
        })
    }

    /// GPF-011 — chooses the currency the portfolio is reported in, an ISO 4217 code.
    pub async fn set_reference_currency(&self, currency: &str) -> StdResult<(), CurrencyError> {
        validate_iso4217(currency)?;
        let Some(repo) = &self.setting_repo else {
            tracing::error!(target: BACKEND, "set_reference_currency: no settings attached");
            return Err(CurrencyError::DatabaseError);
        };
        repo.set(&PortfolioSetting {
            name: REFERENCE_CURRENCY_SETTING.to_string(),
            value: currency.to_string(),
        })
        .await
        .map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "set_reference_currency: repository failure");
            CurrencyError::DatabaseError
        })?;
        // FXR-126 — every total re-reads in the currency chosen.
        if let Some(bus) = &self.event_bus {
            bus.publish(Event::ReferenceCurrencyUpdated);
        }
        Ok(())
    }

    /// ACC-041A — the portfolio's country: the one set, else France.
    pub async fn portfolio_country(&self) -> StdResult<String, CurrencyError> {
        let chosen = self.chosen_portfolio_country().await?;
        Ok(chosen.unwrap_or_else(|| DEFAULT_PORTFOLIO_COUNTRY.to_string()))
    }

    /// ACC-041H, DEM-011A — the country chosen for the portfolio, none until one is. A value
    /// stored that is not two upper-case letters reads as France, so no account's country
    /// breaks on it.
    pub async fn chosen_portfolio_country(&self) -> StdResult<Option<String>, CurrencyError> {
        let Some(repo) = &self.setting_repo else {
            return Ok(None);
        };
        let set = repo.get(PORTFOLIO_COUNTRY_SETTING).await.map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "portfolio_country: repository failure");
            CurrencyError::DatabaseError
        })?;
        Ok(set.map(|set| {
            if country_well_formed(&set) {
                return set;
            }
            tracing::warn!(target: BACKEND, value = %set.chars().take(8).collect::<String>(), "portfolio_country: stored value is not a country code; France applies");
            DEFAULT_PORTFOLIO_COUNTRY.to_string()
        }))
    }

    /// ACC-041A to ACC-041D, ACC-041H — sets the portfolio's country, two upper-case letters;
    /// the country already chosen changes nothing.
    pub async fn set_portfolio_country(&self, country: &str) -> StdResult<(), CurrencyError> {
        if !country_well_formed(country) {
            return Err(CurrencyError::InvalidCountry {
                country: country.to_string(),
            });
        }
        if self.chosen_portfolio_country().await?.as_deref() == Some(country) {
            return Ok(());
        }
        let Some(repo) = &self.setting_repo else {
            tracing::error!(target: BACKEND, "set_portfolio_country: no settings attached");
            return Err(CurrencyError::DatabaseError);
        };
        repo.set(&PortfolioSetting {
            name: PORTFOLIO_COUNTRY_SETTING.to_string(),
            value: country.to_string(),
        })
        .await
        .map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "set_portfolio_country: repository failure");
            CurrencyError::DatabaseError
        })?;
        if let Some(bus) = &self.event_bus {
            bus.publish(Event::PortfolioCountryUpdated);
        }
        Ok(())
    }

    /// FXR-127 — the reference currency, with every code it may be set to.
    pub async fn reference_currency_choice(&self) -> StdResult<ReferenceCurrency, CurrencyError> {
        Ok(ReferenceCurrency {
            currency: self.reference_currency().await?,
            choices: currency_codes(),
        })
    }
}

#[cfg(test)]
#[path = "portfolio_settings_tests.rs"]
mod tests;
