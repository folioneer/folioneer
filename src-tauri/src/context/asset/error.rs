use jiff::civil::Date;
use serde::Serialize;
use specta::Type;

use super::domain::asset_validation::{told, AssetInvalidReason};

/// Single flat error enum for the `asset` bounded context (gold error model).
///
/// Every failure the BC can raise — asset / price value-object and
/// aggregate-invariant rejections from domain methods, plus service-layer
/// lookup / uniqueness / infrastructure translation — lives in this one type.
/// `#[serde(tag = "code")]` makes each variant serialize as
/// `{ "code": "VariantName", ...payload }` on the wire.
#[derive(Debug, thiserror::Error, Serialize, Type, Clone, PartialEq, Eq)]
#[serde(tag = "code")]
pub enum AssetError {
    // --- Asset aggregate / value-object validation ---
    /// Fields of the asset are to correct: all of them, each with one reason (AST-043).
    #[error("fields to correct: {}", told(reasons))]
    AssetInvalid {
        /// Why each field is to correct, never empty.
        reasons: Vec<AssetInvalidReason>,
    },
    /// The asset is archived and cannot be edited, nor can its prices be mutated.
    #[error("Cannot modify an archived asset")]
    Archived,
    /// The asset has a transaction and keeps its currency (AST-042).
    #[error("Cannot change the currency of an asset that has a transaction")]
    CurrencyNotEditable,
    /// The asset is a system Cash Asset and cannot be edited, archived, unarchived, or deleted (CSH-016).
    #[error("Cannot edit a system Cash Asset")]
    CashAssetNotEditable,
    /// The same asset already exists, archived or not (AST-032).
    #[error("The same asset already exists: {existing_name}")]
    AssetAlreadyExists {
        /// The existing asset.
        existing_id: String,
        /// Its name, for the interface to show.
        existing_name: String,
    },

    // --- AssetPrice value-object validation ---
    /// Price must be strictly positive.
    #[error("Price must be strictly positive")]
    NotPositive,
    /// Price passes a trillion units (MKT-021).
    #[error("Price is larger than a trillion")]
    PriceOutOfRange,
    /// Price value is not a finite floating-point number.
    #[error("Price must be a finite number")]
    NonFinite,
    /// Price date is in the future.
    #[error("Date cannot be in the future")]
    DateInFuture,
    /// The supplied date string is not parseable as ISO 8601 (`YYYY-MM-DD`).
    #[error("Invalid date format — expected YYYY-MM-DD (received: {date})")]
    InvalidDateFormat {
        /// The offending date string the caller supplied.
        date: String,
    },

    // --- Service-layer lookup / uniqueness ---
    /// No asset exists with the requested ID. Born at the service layer when
    /// `asset_repo.get_by_id` returns `None`.
    #[error("Asset not found: {id}")]
    AssetNotFound {
        /// The ID the caller asked for.
        id: String,
    },
    /// No asset but a Cash Asset has what was typed for name or reference (CLI-011).
    #[error("no asset matches {typed}")]
    NameNotFound {
        /// What the person typed.
        typed: String,
    },
    /// More than one asset has what was typed for name or reference (CLI-011).
    #[error("more than one asset matches {typed}")]
    NameAmbiguous {
        /// What the person typed.
        typed: String,
    },
    /// No price record exists for the given (asset_id, date) pair (MKT-083 / MKT-090).
    #[error("Asset price not found for {asset_id} on {date}")]
    PriceNotFound {
        /// Asset whose price was being addressed.
        asset_id: String,
        /// Date the caller asked to update or delete.
        #[specta(type = String)]
        date: Date,
    },

    // --- Infrastructure translation ---
    /// Application-layer translation of any infrastructure failure from an
    /// asset-side repository call. No `hint` payload on the wire; the full
    /// diagnostic chain is preserved server-side via `tracing::error!` at the
    /// translation site. FE shows the i18n key `error.DatabaseError`.
    #[error("An unexpected database error occurred")]
    DatabaseError,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::domain::iso_date::day;
    use serde_json::{json, to_value};

    /// Verifies the `#[serde(tag = "code")]` contract: every variant emits a
    /// flat `{ "code": "VariantName", ...payload }` object on the wire.
    #[test]
    fn each_variant_emits_a_code() {
        let invalid = to_value(AssetError::AssetInvalid {
            reasons: vec![
                AssetInvalidReason::NameEmpty,
                AssetInvalidReason::InvalidExchange {
                    exchange_code: "XXXX".into(),
                },
            ],
        })
        .unwrap();
        assert_eq!(
            invalid,
            json!({ "code": "AssetInvalid", "reasons": [
                { "code": "NameEmpty" },
                { "code": "InvalidExchange", "exchange_code": "XXXX" }
            ] })
        );
        assert_eq!(
            to_value(AssetError::PriceOutOfRange).unwrap(),
            json!({ "code": "PriceOutOfRange" })
        );
        let typed = "Ardent".to_string();
        assert_eq!(
            to_value(AssetError::NameNotFound {
                typed: typed.clone()
            })
            .unwrap(),
            json!({ "code": "NameNotFound", "typed": "Ardent" })
        );
        assert_eq!(
            to_value(AssetError::NameAmbiguous { typed }).unwrap(),
            json!({ "code": "NameAmbiguous", "typed": "Ardent" })
        );
        assert_eq!(
            to_value(AssetError::Archived).unwrap(),
            json!({ "code": "Archived" })
        );
        assert_eq!(
            to_value(AssetError::CurrencyNotEditable).unwrap(),
            json!({ "code": "CurrencyNotEditable" })
        );
        assert_eq!(
            to_value(AssetError::CashAssetNotEditable).unwrap(),
            json!({ "code": "CashAssetNotEditable" })
        );
        assert_eq!(
            to_value(AssetError::NotPositive).unwrap(),
            json!({ "code": "NotPositive" })
        );
        assert_eq!(
            to_value(AssetError::NonFinite).unwrap(),
            json!({ "code": "NonFinite" })
        );
        assert_eq!(
            to_value(AssetError::DateInFuture).unwrap(),
            json!({ "code": "DateInFuture" })
        );
        assert_eq!(
            to_value(AssetError::InvalidDateFormat { date: "bad".into() }).unwrap(),
            json!({ "code": "InvalidDateFormat", "date": "bad" })
        );
        assert_eq!(
            to_value(AssetError::AssetNotFound {
                id: "asset-1".into()
            })
            .unwrap(),
            json!({ "code": "AssetNotFound", "id": "asset-1" })
        );
        assert_eq!(
            to_value(AssetError::PriceNotFound {
                asset_id: "asset-1".into(),
                date: day("2026-01-01")
            })
            .unwrap(),
            json!({ "code": "PriceNotFound", "asset_id": "asset-1", "date": "2026-01-01" })
        );
        assert_eq!(
            to_value(AssetError::DatabaseError).unwrap(),
            json!({ "code": "DatabaseError" })
        );
    }
}
