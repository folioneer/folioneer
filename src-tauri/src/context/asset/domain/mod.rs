/// Asset aggregate and repository trait.
pub mod asset;
/// The classes and the kinds of an asset, their defaults and their forms (AST-030, AST-037).
pub mod asset_kind;
/// The asset a person names (CLI-011).
pub mod asset_name;
/// AssetPrice aggregate, repository trait, AssetPriceSource, and PriceProvider trait.
pub mod asset_price;
/// What a user gives an asset, judged field by field (AST-043).
pub mod asset_validation;
/// Canonical trading venue value object (Exchange) and curated set (AST-021).
pub mod exchange;
/// ISIN format validator and error type (WEB-016).
pub mod isin;
/// OpenFIGI inbound exchange mapper — `micCode` / `exchCode` → `Exchange` (WEB-049).
pub mod openfigi_exchange_mapper;
/// MKT-205 — whether a held asset's price is outdated.
pub mod outdated_price;
/// The date a price is read at, and the prices of a period by page (AGT-071, AGT-075).
pub mod price_reading;
/// The splits a price provider reports for an asset (MKT-230).
pub mod reported_split;
/// Yahoo outbound exchange mapper — `Exchange` → Yahoo suffix (MKT-110).
pub mod yahoo_exchange_mapper;
/// Provider symbol derivation from asset reference, in Yahoo Finance's convention (MKT-110):
/// the fetch scope and the price history backfill hand it to the build's External provider.
pub mod yahoo_symbol;

pub use asset::*;
pub use asset_kind::*;
pub use asset_name::asset_named;
pub use asset_price::{
    date_entered, AssetPrice, AssetPriceRepository, AssetPriceSource, DatedClose,
    PriceHistoryBackfillOutcome, PriceProvider, Quote,
};
pub use asset_validation::{AssetEdit, AssetInvalidReason};
pub use exchange::Exchange;
pub use outdated_price::is_price_outdated;
pub use price_reading::{date_to_read, price_page, PricePage, PRICES_PER_PAGE};
pub use reported_split::{DatedSplitFactor, ReportedSplit};
pub use yahoo_symbol::{derive_yahoo_symbol, derive_yahoo_symbol_with_exchange};

#[cfg(test)]
pub use asset::MockAssetRepository;
#[cfg(test)]
pub use asset_price::{MockAssetPriceRepository, MockPriceProvider};
