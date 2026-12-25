//! Named price use case: a price of an asset recorded, previewed and read by the asset's name
//! (CLI-029, AGT-062, AGT-071, AGT-072, AGT-075), for a text surface — the AI agent and the
//! command line.

/// Why a price asked by its asset's name was not recorded or read.
mod error;
/// The recording, the preview and the reads.
mod orchestrator;

pub use error::{NamedPriceError, PriceReadError};
pub use orchestrator::{
    ListedPrices, NamedPriceUseCase, PriceAt, PricePreviewed, PriceRead, RecordedPrice,
    PRICES_PER_PAGE,
};
