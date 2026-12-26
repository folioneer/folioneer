//! Reading the prices of an asset: the date one is read at (AGT-071), and those of a period,
//! one page at a time (AGT-075).

use jiff::civil::Date;

use super::asset_price::AssetPrice;
use crate::context::asset::error::AssetError;
use crate::shared::domain::iso_date::iso_text;

/// AGT-075 — how many prices one page of a price history holds.
pub const PRICES_PER_PAGE: usize = 100;

/// AGT-071 — the date a price is read at: the one asked for, or `today`. One in the future is
/// refused, since no price is of it yet.
pub fn date_to_read(asked: Option<Date>, today: Date) -> Result<Date, AssetError> {
    match asked {
        Some(date) if date > today => Err(AssetError::DateInFuture),
        asked => Ok(asked.unwrap_or(today)),
    }
}

/// One page of the prices a period keeps.
#[derive(Debug, Clone)]
pub struct PricePage {
    /// How many prices the dates keep, over every page.
    pub total: usize,
    /// The page given, from 1.
    pub page: usize,
    /// How many pages the kept prices make.
    pub pages: usize,
    /// The prices of the page, oldest first.
    pub prices: Vec<AssetPrice>,
}

/// AGT-075 — of `prices`, those whose dates `from` and `to` keep, both included, oldest
/// first: the page asked for, with how many there are in all.
pub fn price_page(
    prices: Vec<AssetPrice>,
    from: Option<Date>,
    to: Option<Date>,
    page: usize,
) -> PricePage {
    let (from, to) = (from.map(iso_text), to.map(iso_text));
    let mut kept: Vec<AssetPrice> = prices
        .into_iter()
        .filter(|price| {
            from.as_deref()
                .is_none_or(|from| price.date.as_str() >= from)
                && to.as_deref().is_none_or(|to| price.date.as_str() <= to)
        })
        .collect();
    kept.sort_by(|a, b| a.date.cmp(&b.date));
    let total = kept.len();
    let page = page.max(1);
    PricePage {
        total,
        page,
        pages: total.div_ceil(PRICES_PER_PAGE),
        prices: kept
            .into_iter()
            .skip((page - 1).saturating_mul(PRICES_PER_PAGE))
            .take(PRICES_PER_PAGE)
            .collect(),
    }
}

#[cfg(test)]
#[path = "price_reading_tests.rs"]
mod tests;
