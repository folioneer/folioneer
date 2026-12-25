//! A price of an asset by the asset's name: recorded as the owner's (CLI-029) or with the
//! source `Agent` (AGT-062), previewed (AGT-072), read at a date (AGT-071) and over a period,
//! one page at a time (AGT-075).

use std::sync::Arc;

use jiff::civil::Date;

use super::error::{NamedPriceError, PriceReadError};
use crate::context::asset::{Asset, AssetPrice, AssetServiceContract};
use crate::core::BACKEND;
use crate::shared::domain::iso_date::{iso_text, stored_date};
use crate::use_cases::shared::name_lookup::find_asset_by_name;

/// AGT-075 — how many prices one page of a price history holds.
pub const PRICES_PER_PAGE: usize = 100;

/// A price of an asset at a date, as typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PriceAt {
    /// The asset's name or reference as typed.
    pub asset: String,
    /// The date, or `None` for today.
    pub date: Option<Date>,
    /// The unit price in the asset's currency (micro-units).
    pub price: i64,
}

/// A price as recorded, with what names its asset for a person.
#[derive(Debug, Clone)]
pub struct RecordedPrice {
    /// The price as stored.
    pub price: AssetPrice,
    /// The asset's reference.
    pub asset_reference: String,
    /// The asset's currency.
    pub currency: String,
}

impl RecordedPrice {
    fn of(price: AssetPrice, asset: Asset) -> Self {
        Self {
            price,
            asset_reference: asset.reference,
            currency: asset.currency,
        }
    }
}

/// A price previewed (AGT-072): as it would be recorded, and the one at its date it would
/// replace, if any.
#[derive(Debug, Clone)]
pub struct PricePreviewed {
    /// The price as it would be recorded.
    pub price: RecordedPrice,
    /// The price already at that date, which it would replace (MKT-103).
    pub replaced: Option<RecordedPrice>,
}

/// The price of an asset at a date, as read (AGT-071).
#[derive(Debug, Clone)]
pub struct PriceRead {
    /// The asset named.
    pub asset: Asset,
    /// The date the price was asked for.
    pub date: Date,
    /// The price on that date or the closest earlier one; `None` when the asset has no
    /// price up to that date.
    pub price: Option<AssetPrice>,
}

/// One page of an asset's prices over a period (AGT-075).
#[derive(Debug, Clone)]
pub struct ListedPrices {
    /// The asset named.
    pub asset: Asset,
    /// How many prices the dates keep, over every page.
    pub total: usize,
    /// The page given, from 1.
    pub page: usize,
    /// How many pages the kept prices make.
    pub pages: usize,
    /// The prices of the page, oldest first.
    pub prices: Vec<AssetPrice>,
}

/// Records, previews and reads a price of the asset a person named.
pub struct NamedPriceUseCase {
    asset_service: Arc<dyn AssetServiceContract>,
}

impl NamedPriceUseCase {
    /// Creates a new NamedPriceUseCase.
    pub fn new(asset_service: Arc<dyn AssetServiceContract>) -> Self {
        Self { asset_service }
    }

    /// CLI-029 — records the price the owner typed for the asset named: it replaces a price
    /// already at that date, as in the window (MKT-025).
    pub async fn record_price_named(
        &self,
        typed: PriceAt,
        today: Date,
    ) -> Result<RecordedPrice, NamedPriceError> {
        let (asset, date) = self.priced(&typed, today).await?;
        let price = self
            .asset_service
            .record_asset_price_in_micros(&asset.id, &date, typed.price)
            .await?;
        Ok(RecordedPrice::of(price, asset))
    }

    /// AGT-062 — records the price an agent gave for the asset named, with the source
    /// `Agent`; it replaces a price already at that date, like any price (MKT-103).
    pub async fn record_price_named_by_agent(
        &self,
        typed: PriceAt,
        today: Date,
    ) -> Result<RecordedPrice, NamedPriceError> {
        let (asset, date) = self.priced(&typed, today).await?;
        let price = self
            .asset_service
            .record_asset_price_by_agent(&asset.id, &date, typed.price)
            .await?;
        Ok(RecordedPrice::of(price, asset))
    }

    /// AGT-072 — what `record_price_named_by_agent` would do, nothing written: the same
    /// refusals, the price as it would be recorded and the one already at that date it would
    /// replace.
    pub async fn preview_price_named(
        &self,
        typed: PriceAt,
        today: Date,
    ) -> Result<PricePreviewed, NamedPriceError> {
        let (asset, date) = self.priced(&typed, today).await?;
        let (price, replaced) = self
            .asset_service
            .preview_price_by_agent(&asset.id, &date, typed.price)
            .await?;
        Ok(PricePreviewed {
            price: RecordedPrice::of(price, asset.clone()),
            replaced: replaced.map(|price| RecordedPrice::of(price, asset)),
        })
    }

    /// AGT-071 — the price the asset named has on `date`, today when none is given, or the
    /// closest earlier one. A date in the future is refused: no price is of it yet.
    pub async fn price_named(
        &self,
        asset: &str,
        date: Option<&str>,
        today: Date,
    ) -> Result<PriceRead, PriceReadError> {
        let date = bound(date, "date")?.unwrap_or(today);
        if date > today {
            return Err(PriceReadError::DateInFuture);
        }
        let asset = find_asset_by_name(&*self.asset_service, asset).await?;
        let price = self
            .asset_service
            .price_as_of(&asset.id, &iso_text(date))
            .await
            .map_err(|error| {
                tracing::error!(target: BACKEND, err = ?error, "price_named: the prices could not be read");
                PriceReadError::Unreadable
            })?;
        Ok(PriceRead { asset, date, price })
    }

    /// AGT-075 — the prices of the asset named whose dates `from` and `to` keep, both
    /// included, oldest first: the page asked for, with how many there are in all.
    pub async fn prices_listed(
        &self,
        asset: &str,
        from: Option<&str>,
        to: Option<&str>,
        page: usize,
    ) -> Result<ListedPrices, PriceReadError> {
        let from = bound(from, "from")?.map(iso_text);
        let to = bound(to, "to")?.map(iso_text);
        let asset = find_asset_by_name(&*self.asset_service, asset).await?;
        let mut kept: Vec<AssetPrice> = self
            .asset_service
            .get_asset_prices(&asset.id)
            .await
            .map_err(|error| {
                tracing::error!(target: BACKEND, err = ?error, "prices_listed: the prices could not be read");
                PriceReadError::Unreadable
            })?
            .into_iter()
            .filter(|price| {
                from.as_deref().is_none_or(|from| price.date.as_str() >= from)
                    && to.as_deref().is_none_or(|to| price.date.as_str() <= to)
            })
            .collect();
        kept.sort_by(|a, b| a.date.cmp(&b.date));
        let total = kept.len();
        let page = page.max(1);
        Ok(ListedPrices {
            asset,
            total,
            page,
            pages: total.div_ceil(PRICES_PER_PAGE),
            prices: kept
                .into_iter()
                .skip((page - 1).saturating_mul(PRICES_PER_PAGE))
                .take(PRICES_PER_PAGE)
                .collect(),
        })
    }

    /// CLI-011 — the asset a price names and the date it is for.
    async fn priced(
        &self,
        typed: &PriceAt,
        today: Date,
    ) -> Result<(Asset, String), NamedPriceError> {
        let asset = find_asset_by_name(&*self.asset_service, &typed.asset).await?;
        let date = typed.date.unwrap_or(today);
        Ok((asset, iso_text(date)))
    }
}

/// A bound of the dates read, as the prices' dates are written; one that is no date is
/// refused, naming the argument.
fn bound(typed: Option<&str>, argument: &'static str) -> Result<Option<Date>, PriceReadError> {
    let Some(typed) = typed else {
        return Ok(None);
    };
    stored_date(typed.trim())
        .map(Some)
        .ok_or(PriceReadError::NotADate { argument })
}
