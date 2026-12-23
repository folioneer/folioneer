use std::sync::Arc;

use super::*;
use crate::context::currency::domain::{
    MockCurrencyPairRepository, MockCurrencyRateRepository, MockPortfolioSettingRepository,
};
use crate::core::SideEffectEventBus;

fn make_service(
    pair_repo: MockCurrencyPairRepository,
    rate_repo: MockCurrencyRateRepository,
) -> CurrencyService {
    CurrencyService::new(Box::new(pair_repo), Box::new(rate_repo))
}

// GPF-011 / FXR-122–123 — a portfolio that never chose is reported in EUR; a chosen code is
// read back; a code that is not ISO 4217 is refused and nothing is stored; a stored value
// that is not one reads as the default.
#[tokio::test]
async fn gpf_011_the_reference_currency_defaults_to_eur_and_refuses_a_bad_code() {
    let bare = make_service(
        MockCurrencyPairRepository::new(),
        MockCurrencyRateRepository::new(),
    );
    assert_eq!(
        bare.reference_currency()
            .await
            .expect("the reference currency reads"),
        "EUR"
    );

    let mut settings = MockPortfolioSettingRepository::new();
    settings
        .expect_get()
        .returning(|_| Ok(Some("CHF".to_string())));
    settings.expect_set().times(0);
    let chosen = make_service(
        MockCurrencyPairRepository::new(),
        MockCurrencyRateRepository::new(),
    )
    .with_setting_repo(Box::new(settings));
    assert_eq!(
        chosen
            .reference_currency()
            .await
            .expect("the reference currency reads"),
        "CHF"
    );
    assert!(matches!(
        chosen.set_reference_currency("XYZ").await,
        Err(CurrencyError::InvalidCurrency { .. })
    ));

    let mut unreadable = MockPortfolioSettingRepository::new();
    unreadable
        .expect_get()
        .returning(|_| Ok(Some("not-a-code".to_string())));
    let malformed = make_service(
        MockCurrencyPairRepository::new(),
        MockCurrencyRateRepository::new(),
    )
    .with_setting_repo(Box::new(unreadable));
    assert_eq!(
        malformed
            .reference_currency()
            .await
            .expect("the reference currency reads"),
        "EUR"
    );
}

/// A service over portfolio settings that hold `stored` as the portfolio's country, each
/// write expected `writes` times.
fn with_country(stored: Option<&'static str>, writes: usize) -> CurrencyService {
    let mut settings = MockPortfolioSettingRepository::new();
    settings
        .expect_get()
        .returning(move |_| Ok(stored.map(str::to_string)));
    settings.expect_set().times(writes).returning(|_| Ok(()));
    make_service(
        MockCurrencyPairRepository::new(),
        MockCurrencyRateRepository::new(),
    )
    .with_setting_repo(Box::new(settings))
}

// ACC-041A — France until one is set; a malformed stored country reads as France.
#[tokio::test]
async fn acc_041a_the_portfolio_country_reads_france_until_one_is_set() {
    let read = |svc: CurrencyService| async move { svc.portfolio_country().await.ok() };
    assert_eq!(read(with_country(None, 0)).await, Some("FR".to_string()));
    assert_eq!(
        read(with_country(Some("DE"), 0)).await,
        Some("DE".to_string())
    );
    assert_eq!(
        read(with_country(Some("fr"), 0)).await,
        Some("FR".to_string())
    );
}

// ACC-041B — a new country is stored and announced.
#[tokio::test]
async fn acc_041b_a_new_portfolio_country_is_stored_and_announced() {
    let bus = Arc::new(SideEffectEventBus::new());
    let mut rx = bus.subscribe();
    let svc = with_country(Some("FR"), 1).with_event_bus(Arc::clone(&bus));
    let set = svc.set_portfolio_country("DE").await;
    assert!(set.is_ok(), "{set:?}");
    assert_eq!(rx.drain(), vec![Event::PortfolioCountryUpdated]);
}

// ACC-041D — the same country again stores and announces nothing.
#[tokio::test]
async fn acc_041d_the_same_portfolio_country_again_changes_nothing() {
    let bus = Arc::new(SideEffectEventBus::new());
    let mut rx = bus.subscribe();
    let svc = with_country(Some("DE"), 0).with_event_bus(Arc::clone(&bus));
    let set = svc.set_portfolio_country("DE").await;
    assert!(set.is_ok(), "{set:?}");
    assert!(rx.drain().is_empty());
}

// ACC-041C — anything but two upper-case letters is refused, and nothing is announced.
#[tokio::test]
async fn acc_041c_a_malformed_portfolio_country_is_refused() {
    let bus = Arc::new(SideEffectEventBus::new());
    let mut rx = bus.subscribe();
    let refused = with_country(None, 0).with_event_bus(Arc::clone(&bus));
    for bad in ["de", "DEU", "", "D1", " DE"] {
        let refusal = refused.set_portfolio_country(bad).await;
        assert!(
            matches!(&refusal, Err(CurrencyError::InvalidCountry { country }) if country == bad),
            "{bad}: {refusal:?}"
        );
    }
    assert!(rx.drain().is_empty());
}

// FXR-126 — choosing the reference currency announces it, so every total re-reads.
#[tokio::test]
async fn fxr_126_setting_the_reference_currency_publishes_reference_currency_updated() {
    let mut settings = MockPortfolioSettingRepository::new();
    settings.expect_set().times(1).returning(|_| Ok(()));
    let bus = Arc::new(SideEffectEventBus::new());
    let mut rx = bus.subscribe();
    let svc = make_service(
        MockCurrencyPairRepository::new(),
        MockCurrencyRateRepository::new(),
    )
    .with_setting_repo(Box::new(settings))
    .with_event_bus(Arc::clone(&bus));

    svc.set_reference_currency("CHF")
        .await
        .expect("a valid code is stored");

    let event = rx
        .drain()
        .pop()
        .expect("ReferenceCurrencyUpdated published");
    assert_eq!(event, Event::ReferenceCurrencyUpdated);
}

// FXR-127 — the read gives the reference currency and every ISO 4217 code to choose from,
// in code order.
#[tokio::test]
async fn fxr_127_the_reference_currency_comes_with_every_code_to_choose_from() {
    let mut settings = MockPortfolioSettingRepository::new();
    settings
        .expect_get()
        .returning(|_| Ok(Some("CHF".to_string())));
    let svc = make_service(
        MockCurrencyPairRepository::new(),
        MockCurrencyRateRepository::new(),
    )
    .with_setting_repo(Box::new(settings));

    let choice = svc.reference_currency_choice().await.expect("read");
    assert_eq!(choice.currency, "CHF");
    assert!(choice.choices.len() > 150, "every ISO 4217 code is offered");
    assert!(["CHF", "EUR", "GBP", "USD"]
        .iter()
        .all(|code| choice.choices.iter().any(|choice| choice == code)));
    let mut sorted = choice.choices.clone();
    sorted.sort();
    assert_eq!(choice.choices, sorted);
}

// ACC-041H — France chosen first is stored and announced: the country counts as chosen.
#[tokio::test]
async fn acc_041h_a_first_choice_of_france_is_stored_and_announced() {
    let bus = Arc::new(SideEffectEventBus::new());
    let mut rx = bus.subscribe();
    let svc = with_country(None, 1).with_event_bus(Arc::clone(&bus));
    assert_eq!(svc.chosen_portfolio_country().await.ok(), Some(None));
    let set = svc.set_portfolio_country("FR").await;
    assert!(set.is_ok(), "{set:?}");
    assert_eq!(rx.drain(), vec![Event::PortfolioCountryUpdated]);
}
