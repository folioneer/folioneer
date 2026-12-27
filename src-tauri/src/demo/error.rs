//! Wire-facing errors of the demo (DEM, docs/error-model.md).

use serde::Serialize;
use specta::Type;

/// Flat error enum for the demo's commands; serializes as `{ "code": "..." }`.
#[derive(Debug, thiserror::Error, Serialize, Type, Clone, PartialEq)]
#[serde(tag = "code")]
pub(crate) enum DemoError {
    /// DEM-011, DEM-011A — no demo exists for the portfolio's country or, from the welcome with
    /// none chosen, for this computer's language.
    #[error("No demo is available for the portfolio's country")]
    NotAvailable,
    /// DEM-019 — the demo is already open.
    #[error("The demo is already open")]
    AlreadyOpen,
    /// DEM-019 — the demo is not open.
    #[error("The demo is not open")]
    NotOpen,
    /// DEM-019A — the shipped demo could not be read; the user's portfolio stays open.
    #[error("The demo could not be opened")]
    Unreadable,
}

/// DEM-020, DEM-021, DEM-022, DEM-023A, DEM-032 — what refuses an action while the demo is
/// open: nothing is recorded, fetched or written out in it.
#[derive(Debug, thiserror::Error, Serialize, Type, Clone, PartialEq)]
#[serde(tag = "code")]
pub(crate) enum DemoRefusal {
    /// The demo is open, and it is read-only.
    #[error("The demo is open: it is read-only")]
    DemoOpen,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, to_value};

    // error-model.md wire-shape check — each variant emits a flat { "code": "..." }.
    #[test]
    fn each_variant_emits_a_code() {
        for (error, code) in [
            (DemoError::NotAvailable, "NotAvailable"),
            (DemoError::AlreadyOpen, "AlreadyOpen"),
            (DemoError::NotOpen, "NotOpen"),
            (DemoError::Unreadable, "Unreadable"),
        ] {
            let wire = to_value(error).unwrap();
            assert_eq!(wire, json!({ "code": code }));
        }
        let refusal = to_value(DemoRefusal::DemoOpen).unwrap();
        assert_eq!(refusal, json!({ "code": "DemoOpen" }));
    }
}
