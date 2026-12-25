//! Why a price asked by its asset's name was not recorded or read. The words are the
//! surface's.

use crate::context::asset::AssetError;
use crate::use_cases::shared::name_lookup::NameLookupError;

/// Why a price was not recorded, or not previewed.
#[derive(Debug, Clone, thiserror::Error)]
pub enum NamedPriceError {
    /// The name found no asset, or more than one.
    #[error(transparent)]
    Name(#[from] NameLookupError),
    /// The rules of a price refused it.
    #[error(transparent)]
    Asset(#[from] AssetError),
}

/// Why a price, or the prices of a period, were not read.
#[derive(Debug, Clone, thiserror::Error)]
pub enum PriceReadError {
    /// The name found no asset, or more than one.
    #[error(transparent)]
    Name(#[from] NameLookupError),
    /// What `argument` holds is no date written YYYY-MM-DD.
    #[error("{argument} is not a date")]
    NotADate {
        /// The argument that holds it.
        argument: &'static str,
    },
    /// The date asked is in the future: no price is of it yet.
    #[error("the date is in the future")]
    DateInFuture,
    /// The prices could not be read.
    #[error("the prices could not be read")]
    Unreadable,
}
