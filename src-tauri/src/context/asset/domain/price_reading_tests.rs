use jiff::civil::date;

use super::*;
use crate::context::asset::AssetPriceSource;
use crate::shared::domain::iso_date::day;

fn price(on: &str) -> AssetPrice {
    AssetPrice::restore(
        "a1".to_string(),
        day(on),
        1_000_000,
        AssetPriceSource::Manual,
    )
}

fn dates(page: &PricePage) -> Vec<String> {
    page.prices
        .iter()
        .map(|price| price.date.to_string())
        .collect()
}

// AGT-071 — today when no date is asked for, today itself accepted, the day after refused.
#[test]
fn agt_071_a_price_is_read_at_a_date_that_is_not_in_the_future() {
    let today = date(2026, 3, 10);

    assert_eq!(date_to_read(None, today).ok(), Some(today));
    assert_eq!(date_to_read(Some(today), today).ok(), Some(today));
    assert!(matches!(
        date_to_read(Some(date(2026, 3, 11)), today),
        Err(AssetError::DateInFuture)
    ));
}

// AGT-075 — both bounds are kept, and the prices come oldest first.
#[test]
fn agt_075_a_period_keeps_both_its_bounds_oldest_first() {
    let prices = ["2026-01-04", "2026-01-03", "2026-01-01", "2026-01-02"].map(price);

    let page = price_page(
        prices.to_vec(),
        Some(date(2026, 1, 2)),
        Some(date(2026, 1, 3)),
        1,
    );

    assert_eq!(dates(&page), ["2026-01-02", "2026-01-03"]);
    assert_eq!((page.total, page.page, page.pages), (2, 1, 1));
}

// AGT-075 — page 0 is the first; a page after the last is empty and still says how many.
#[test]
fn agt_075_a_page_out_of_range_says_how_many_there_are() {
    let prices = vec![price("2026-01-01"); PRICES_PER_PAGE + 1];

    let first = price_page(prices.clone(), None, None, 0);
    assert_eq!((first.page, first.prices.len()), (1, PRICES_PER_PAGE));

    let last = price_page(prices.clone(), None, None, 2);
    assert_eq!((last.prices.len(), last.pages), (1, 2));

    let after = price_page(prices, None, None, 3);
    assert!(after.prices.is_empty());
    assert_eq!(after.total, PRICES_PER_PAGE + 1);
}
