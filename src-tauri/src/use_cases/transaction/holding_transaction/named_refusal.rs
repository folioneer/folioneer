//! The code and the sentence of a refusal of a recording by name (CLI-021, AGT-044): each
//! error of the core the command line prints and an AI agent is told.

use crate::context::asset::AssetError;

use crate::use_cases::transaction::shared::{code_of, Refusal};

/// CLI-021 — a price's rejection keeps its code; the sentence is the command line's.
pub(super) fn refusal_from_asset(error: &AssetError) -> Refusal {
    let message = match error {
        AssetError::NotPositive => "the price must be above zero".to_string(),
        AssetError::PriceOutOfRange => "the price is above a trillion".to_string(),
        AssetError::InvalidDateFormat { .. } => "the date is not a valid date".to_string(),
        AssetError::DateInFuture => "the date is in the future".to_string(),
        AssetError::Archived => "the asset is archived: unarchive it to record a price".to_string(),
        AssetError::AssetNotFound { .. } => "the asset no longer exists".to_string(),
        AssetError::DatabaseError => "the portfolio could not be read or written".to_string(),
        // The rejections of other operations on an asset, which a price never meets.
        other => format!("refused by the rules ({})", code_of(other)),
    };
    Refusal {
        code: code_of(error),
        message,
    }
}
