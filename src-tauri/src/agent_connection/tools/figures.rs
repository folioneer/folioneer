//! AGT-048 — the figures an agent sends: a decimal with a dot, as text or as a JSON number.

use serde_json::Value;

use super::Refusal;
use crate::shared::domain::quantity::{stored_non_cash_quantity, FigureTextError};
use crate::use_cases::transaction::holding_transaction::decimal_to_micro;

/// AGT-048 — what an agent sent as `name`: as it was typed, and as a plain decimal.
fn written(arguments: &Value, name: &str) -> Option<(String, String)> {
    match arguments.get(name) {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) => Some((text.clone(), text.clone())),
        Some(Value::Number(number)) => {
            let typed = number.to_string();
            let plain = without_exponent(&typed);
            Some((typed, plain))
        }
        Some(_) => Some((String::new(), String::new())),
    }
}

fn not_a_figure(name: &str, typed: &str, most: &str) -> Refusal {
    Refusal {
        code: "InvalidFigure".to_string(),
        message: format!(
            "{name} is not a decimal with a dot and at most {most} decimals: \"{}\"",
            typed.chars().take(40).collect::<String>().escape_debug()
        ),
    }
}

/// AGT-048 — a figure as an agent sends it: a decimal with a dot and at most six decimals,
/// as text or as a JSON number.
pub(super) fn figure(arguments: &Value, name: &str) -> Result<Option<i64>, Refusal> {
    let Some((typed, plain)) = written(arguments, name) else {
        return Ok(None);
    };
    decimal_to_micro(&plain)
        .map(Some)
        .ok_or_else(|| not_a_figure(name, &typed, "six"))
}

/// AGT-048 — a quantity of a non-cash asset, up to eight decimals, as stored. One past what
/// storage holds reaches the core at its limit, which refuses it (TRX-024C).
pub(super) fn quantity(arguments: &Value, name: &str) -> Result<Option<i64>, Refusal> {
    let Some((typed, plain)) = written(arguments, name) else {
        return Ok(None);
    };
    match stored_non_cash_quantity(&plain) {
        Ok(read) => Ok(Some(read)),
        Err(FigureTextError::TooLarge) => Ok(Some(i64::MAX)),
        Err(FigureTextError::NotAFigure) => Err(not_a_figure(name, &typed, "eight")),
    }
}

/// `quantity`, required.
pub(super) fn required_quantity(arguments: &Value, name: &str) -> Result<i64, Refusal> {
    quantity(arguments, name)?.ok_or_else(|| Refusal {
        code: "MissingArgument".to_string(),
        message: format!("{name} is missing"),
    })
}

/// AGT-048 — a quantity whose scale depends on what it is applied to, which is read later:
/// a plain decimal text of at most eight decimals.
pub(super) fn quantity_as_written(
    arguments: &Value,
    name: &str,
) -> Result<Option<String>, Refusal> {
    quantity(arguments, name)?;
    Ok(written(arguments, name).map(|(_, plain)| plain))
}

/// AGT-048 — a JSON number as its plain decimal: below 0.00001 or very large, it is written
/// in exponent form (`2e-6`, `1.5e-5`, `1e21`), which is moved into the digits by moving the
/// dot. Anything else is returned as it came, for `decimal_to_micro` to judge.
fn without_exponent(number: &str) -> String {
    let Some((mantissa, exponent)) = number.split_once(['e', 'E']) else {
        return number.to_string();
    };
    let Ok(exponent) = exponent.parse::<i32>() else {
        return number.to_string();
    };
    let (sign, mantissa) = match mantissa.strip_prefix('-') {
        Some(rest) => ("-", rest),
        None => ("", mantissa),
    };
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let digits = format!("{whole}{fraction}");
    // Where the dot falls in `digits` once the exponent has moved it.
    let dot = whole.len() as i32 + exponent;
    // A position past the figures `decimal_to_micro` can hold is refused there, without
    // writing out thousands of zeros.
    if !(-20..=40).contains(&dot) {
        return number.to_string();
    }
    let plain = if dot <= 0 {
        format!("0.{}{digits}", "0".repeat(dot.unsigned_abs() as usize))
    } else if dot as usize >= digits.len() {
        format!("{digits}{}", "0".repeat(dot as usize - digits.len()))
    } else {
        let (before, after) = digits.split_at(dot as usize);
        format!("{before}.{after}")
    };
    format!("{sign}{plain}")
}

pub(super) fn amount(arguments: &Value, name: &str) -> Result<i64, Refusal> {
    figure(arguments, name)?.ok_or_else(|| Refusal {
        code: "MissingArgument".to_string(),
        message: format!("{name} is missing"),
    })
}
