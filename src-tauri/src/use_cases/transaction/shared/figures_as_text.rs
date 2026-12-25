//! AGT-014, CLI-021 — what an agent and the command line's JSON read: every figure as exact
//! decimal text, as they write it, so neither of them sees a scale; and a figure read from
//! and written as decimal text.

use serde_json::Value;

const MICRO: i64 = 1_000_000;

/// The whole numbers that are not figures: what counts things, and a split's ratio.
pub const WHOLE_NUMBERS: [&str; 9] = [
    "month",
    "new",
    "old",
    "outdated_price_count",
    "page",
    "pages",
    "total",
    "total_holding_count",
    "year",
];

/// `value` with every figure as decimal text, at any depth, and no field named after a scale.
/// A number under an unknown name is taken for a figure, so a new field cannot leave as a
/// scaled integer.
pub fn figures_as_text(value: Value) -> Value {
    match value {
        Value::Array(items) => Value::Array(items.into_iter().map(figures_as_text).collect()),
        Value::Object(fields) => Value::Object(
            fields
                .into_iter()
                .map(|(name, field)| {
                    let shown = match field {
                        Value::Number(number) if !WHOLE_NUMBERS.contains(&name.as_str()) => {
                            Value::String(
                                // Every figure is an `i64`, so the fallback is never a figure's.
                                number.as_i64().map_or_else(|| number.to_string(), decimal),
                            )
                        }
                        other => figures_as_text(other),
                    };
                    let name = name.strip_suffix("_micros").unwrap_or(&name).to_string();
                    (name, shown)
                })
                .collect(),
        ),
        other => other,
    }
}

/// A figure in micro-units as a decimal without trailing zeros (`2`, `992.19`, `0.5`).
pub fn decimal(micros: i64) -> String {
    let sign = if micros < 0 { "-" } else { "" };
    let absolute = micros.unsigned_abs();
    let whole = absolute / 1_000_000;
    let fraction = absolute % 1_000_000;
    if fraction == 0 {
        return format!("{sign}{whole}");
    }
    let fraction = format!("{fraction:06}");
    format!("{sign}{whole}.{}", fraction.trim_end_matches('0'))
}

/// A decimal with a dot and at most six decimals, in micro-units; `None` when it is not one.
/// A leading minus is read, so the core refuses a negative figure with its own reason.
pub fn decimal_to_micro(text: &str) -> Option<i64> {
    let text = text.trim();
    let (negative, digits) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text),
    };
    let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
    if whole.is_empty() && fraction.is_empty()
        || fraction.len() > 6
        || !whole.chars().all(|c| c.is_ascii_digit())
        || !fraction.chars().all(|c| c.is_ascii_digit())
    {
        return None;
    }
    let whole: i64 = if whole.is_empty() {
        0
    } else {
        whole.parse().ok()?
    };
    let fraction: i64 = format!("{fraction:0<6}").parse().ok()?;
    let micros = whole.checked_mul(MICRO)?.checked_add(fraction)?;
    Some(if negative { -micros } else { micros })
}

#[cfg(test)]
#[path = "figures_as_text_tests.rs"]
mod tests;
