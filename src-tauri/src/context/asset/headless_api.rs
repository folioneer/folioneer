//! The assets and their prices for the AI agent and the command line: an asset added by name and
//! listed (CLI-019, CLI-026, AGT-064), and a price, the asset by its name: recorded
//! as the owner's (CLI-029) or with the source `Agent` (AGT-062), previewed (AGT-072), read at
//! a date (AGT-071) and over a period, one page at a time (AGT-075). What `api.rs` is to the
//! window.

use jiff::civil::Date;

use super::{
    asset_named, date_to_read, price_page, AddedAsset, Asset, AssetError, AssetNameError,
    AssetPrice, AssetServiceContract, NamedAsset, PricePage, ReportedSplit,
};
use crate::core::BACKEND;
use crate::shared::domain::iso_date::iso_text;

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
    /// The page asked for.
    pub page: PricePage,
}

/// Why no one asset was found by what was typed (CLI-011).
#[derive(Debug, Clone, thiserror::Error)]
pub enum AssetLookupError {
    /// What was typed names no asset, or more than one.
    #[error(transparent)]
    Name(#[from] AssetNameError),
    /// The assets could not be read.
    #[error("the assets could not be read")]
    Unreadable,
}

/// Why a price was not recorded, or not previewed.
#[derive(Debug, Clone, thiserror::Error)]
pub enum NamedPriceError {
    /// The name found no asset, or more than one.
    #[error(transparent)]
    Name(#[from] AssetLookupError),
    /// The rules of a price refused it.
    #[error(transparent)]
    Asset(#[from] AssetError),
}

/// Why a price, or the prices of a period, were not read.
#[derive(Debug, Clone, thiserror::Error)]
pub enum PriceReadError {
    /// The name found no asset, or more than one.
    #[error(transparent)]
    Name(#[from] AssetLookupError),
    /// The date asked is in the future: no price is of it yet.
    #[error("the date is in the future")]
    DateInFuture,
    /// The prices could not be read.
    #[error("the prices could not be read")]
    Unreadable,
}

/// CLI-011 — the one asset `typed` names; a Cash Asset is never matched. Nothing is written.
pub async fn find_asset_by_name(
    assets: &dyn AssetServiceContract,
    typed: &str,
) -> Result<Asset, AssetLookupError> {
    let known = assets.get_non_cash_assets().await.map_err(|error| {
        tracing::error!(target: BACKEND, err = ?error, "find_asset_by_name: asset lookup failed");
        AssetLookupError::Unreadable
    })?;
    Ok(asset_named(&known, typed)?.clone())
}

/// CLI-026, AGT-064 — adds an asset described by name; the core decides what was left out.
pub async fn add_asset_by_name(
    assets: &dyn AssetServiceContract,
    named: NamedAsset,
) -> Result<AddedAsset, AssetError> {
    assets.add_named_asset(named).await
}

/// AGT-041, CLI-019 — the assets but cash by name, the archived ones with `archived`.
pub async fn assets_by_name(
    assets: &dyn AssetServiceContract,
    archived: bool,
) -> Result<Vec<Asset>, AssetError> {
    assets.get_non_cash_assets_by_name(archived).await
}

/// The asset of this id, or none.
pub async fn asset_by_id(
    assets: &dyn AssetServiceContract,
    asset_id: &str,
) -> Result<Option<Asset>, AssetError> {
    assets.get_asset_by_id(asset_id).await
}

/// AGT-071 — every split a provider reported for the asset (MKT-230).
pub async fn splits_reported(
    assets: &dyn AssetServiceContract,
    asset_id: &str,
) -> Result<Vec<ReportedSplit>, AssetError> {
    assets.reported_splits(asset_id).await
}

/// CLI-029 — records the price the owner typed for the asset named: it replaces a price
/// already at that date, as in the window (MKT-025).
pub async fn record_price_named(
    assets: &dyn AssetServiceContract,
    typed: PriceAt,
    today: Date,
) -> Result<RecordedPrice, NamedPriceError> {
    let (asset, date) = priced(assets, &typed, today).await?;
    let price = assets
        .record_asset_price_in_micros(&asset.id, &date, typed.price)
        .await?;
    Ok(RecordedPrice::of(price, asset))
}

/// AGT-062 — records the price an agent gave for the asset named, with the source
/// `Agent`; it replaces a price already at that date, like any price (MKT-103).
pub async fn record_price_named_by_agent(
    assets: &dyn AssetServiceContract,
    typed: PriceAt,
    today: Date,
) -> Result<RecordedPrice, NamedPriceError> {
    let (asset, date) = priced(assets, &typed, today).await?;
    let price = assets
        .record_asset_price_by_agent(&asset.id, &date, typed.price)
        .await?;
    Ok(RecordedPrice::of(price, asset))
}

/// AGT-072 — what `record_price_named_by_agent` would do, nothing written: the same
/// refusals, the price as it would be recorded and the one already at that date it would
/// replace.
pub async fn preview_price_named(
    assets: &dyn AssetServiceContract,
    typed: PriceAt,
    today: Date,
) -> Result<PricePreviewed, NamedPriceError> {
    let (asset, date) = priced(assets, &typed, today).await?;
    let (price, replaced) = assets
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
    assets: &dyn AssetServiceContract,
    asset: &str,
    date: Option<Date>,
    today: Date,
) -> Result<PriceRead, PriceReadError> {
    let date = date_to_read(date, today).map_err(|_| PriceReadError::DateInFuture)?;
    let asset = find_asset_by_name(assets, asset).await?;
    let price = assets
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
    assets: &dyn AssetServiceContract,
    asset: &str,
    from: Option<Date>,
    to: Option<Date>,
    page: usize,
) -> Result<ListedPrices, PriceReadError> {
    let asset = find_asset_by_name(assets, asset).await?;
    let prices = assets.get_asset_prices(&asset.id).await.map_err(|error| {
        tracing::error!(target: BACKEND, err = ?error, "prices_listed: the prices could not be read");
        PriceReadError::Unreadable
    })?;
    Ok(ListedPrices {
        asset,
        page: price_page(prices, from, to, page),
    })
}

/// CLI-011 — the asset a price names and the date it is for.
async fn priced(
    assets: &dyn AssetServiceContract,
    typed: &PriceAt,
    today: Date,
) -> Result<(Asset, String), NamedPriceError> {
    let asset = find_asset_by_name(assets, &typed.asset).await?;
    let date = typed.date.unwrap_or(today);
    Ok((asset, iso_text(date)))
}
