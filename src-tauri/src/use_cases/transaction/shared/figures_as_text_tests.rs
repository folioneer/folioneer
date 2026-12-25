use super::*;
use serde_json::json;

#[test]
fn agt_014_every_figure_is_decimal_text_at_any_depth() {
    let read = figures_as_text(json!({
        "quantity": 12_500_000,
        "note": "kept",
        "archived": false,
        "average_price": null,
        "holdings": [{ "total_return_pct": -1_500_000, "market_value": 0 }],
    }));

    assert_eq!(
        read,
        json!({
            "quantity": "12.5",
            "note": "kept",
            "archived": false,
            "average_price": null,
            "holdings": [{ "total_return_pct": "-1.5", "market_value": "0" }],
        })
    );
}

#[test]
fn agt_014_what_counts_things_stays_a_whole_number() {
    let read = figures_as_text(json!({
        "total": 3,
        "page": 1,
        "pages": 1,
        "outdated_price_count": 2,
        "total_holding_count": 4,
        "unrecorded_splits": [{ "new": 2, "old": 1 }],
        "yearly": [{ "year": 2026, "month": 3 }],
    }));
    // AGT-106 (#888) — a period's year and month count nothing either: whole numbers.
    assert_eq!(read["yearly"][0]["year"], 2026);
    assert_eq!(read["yearly"][0]["month"], 3);

    assert_eq!(read["total"], 3);
    assert_eq!(read["unrecorded_splits"][0]["new"], 2);
    assert_eq!(read["total_holding_count"], 4);
}

#[test]
fn agt_014_a_new_field_cannot_leave_as_a_scaled_integer() {
    assert_eq!(
        figures_as_text(json!({ "a_field_not_yet_written": 1_500_000 })),
        json!({ "a_field_not_yet_written": "1.5" })
    );
}

#[test]
fn agt_014_no_field_is_named_after_a_scale() {
    assert_eq!(
        figures_as_text(json!({ "fee_rate_percent_micros": 500_000 })),
        json!({ "fee_rate_percent": "0.5" })
    );
}
