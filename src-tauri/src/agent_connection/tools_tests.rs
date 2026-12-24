use super::*;
use crate::shared::domain::iso_date::day;
use crate::use_cases::transaction::trade::TradeAmount;
use serde_json::json;

const M: i64 = 1_000_000;

fn code<T: std::fmt::Debug>(refused: Result<T, Refusal>) -> String {
    refused.expect_err("refused").code
}

// AGT-048 — a figure is a decimal with a dot, as text or as a JSON number; anything
// else is refused, never guessed.
#[test]
fn agt_048_a_figure_is_a_decimal_as_text_or_as_a_number() {
    let arguments = json!({
        "text": "12.5", "number": 12.5, "whole": 3, "negative": -1, "nothing": null,
        "comma": "1,5", "exponent": 1e-7, "flag": true, "list": [1], "huge": "99999999999999999999",
    });
    assert_eq!(figure(&arguments, "text"), Ok(Some(12_500_000)));
    assert_eq!(figure(&arguments, "number"), Ok(Some(12_500_000)));
    assert_eq!(figure(&arguments, "whole"), Ok(Some(3 * M)));
    assert_eq!(figure(&arguments, "negative"), Ok(Some(-M)));
    assert_eq!(figure(&arguments, "nothing"), Ok(None));
    assert_eq!(figure(&arguments, "absent"), Ok(None));
    for refused in ["comma", "exponent", "flag", "list", "huge"] {
        assert_eq!(
            code(figure(&arguments, refused)),
            "InvalidFigure",
            "{refused}"
        );
    }
    assert_eq!(code(amount(&arguments, "absent")), "MissingArgument");
    assert_eq!(amount(&arguments, "whole"), Ok(3 * M));
}

// AGT-048 — a JSON number below 0.00001 reaches the server in exponent form (`2e-6`);
// it is read as the decimal it stands for, and more than six decimals stay refused.
#[test]
fn agt_048_a_small_number_in_exponent_form_is_read_as_its_decimal() {
    let arguments = json!({
        "tiny": 2e-6, "small": 1.5e-5, "negative": -3e-6, "seven_decimals": 1e-7,
        "large": 1e21, "as_text": "2e-6",
    });
    assert_eq!(figure(&arguments, "tiny"), Ok(Some(2)));
    assert_eq!(figure(&arguments, "small"), Ok(Some(15)));
    assert_eq!(figure(&arguments, "negative"), Ok(Some(-3)));
    for refused in ["seven_decimals", "large", "as_text"] {
        assert_eq!(
            code(figure(&arguments, refused)),
            "InvalidFigure",
            "{refused}"
        );
    }
}

// AGT-048 / AGT-044 — a purchase or a sale takes a unit price or a total, never both and never
// neither; fees default to 0, and a rate not given stays so (TRX-014).
#[test]
fn agt_044_a_trade_takes_a_price_or_a_total_and_its_defaults() {
    let base = |extra: Value| {
        let mut arguments = json!({ "account": "PEA", "asset": "CW8", "quantity": "2" });
        for (name, value) in extra.as_object().expect("object") {
            arguments[name] = value.clone();
        }
        arguments
    };

    let priced = trade::trade(&base(json!({ "price": "100.5" }))).expect("priced");
    assert_eq!(priced.amount, TradeAmount::Price(100_500_000));
    assert_eq!((priced.fees, priced.rate), (0, None));
    assert_eq!(priced.target.date, None);
    assert_eq!(priced.note, None);
    let total = trade::trade(&base(json!({ "total": 201, "fees": "1.99", "rate": 1.1,
            "date": "2019-12-31", "note": "from a statement" })))
    .expect("total");
    assert_eq!(total.amount, TradeAmount::Total(201 * M));
    assert_eq!((total.fees, total.rate), (1_990_000, Some(1_100_000)));
    assert_eq!(total.target.date, Some(day("2019-12-31")));
    assert_eq!(total.note.as_deref(), Some("from a statement"));

    assert_eq!(code(trade::trade(&base(json!({})))), "InvalidArguments");
    assert_eq!(
        code(trade::trade(&base(json!({ "price": 1, "total": 1 })))),
        "InvalidArguments"
    );
}

// AGT-048 — a date or a note that is not text is refused, never ignored: a date sent as
// a number must not become today. A note is at most 500 characters.
#[test]
fn agt_048_a_date_or_a_note_that_is_not_text_is_refused() {
    let arguments = |extra: (&str, Value)| {
        let mut arguments = json!({ "account": "PEA", "asset": "CW8", "quantity": 1, "price": 1 });
        arguments[extra.0] = extra.1;
        arguments
    };
    let refusal = trade::trade(&arguments(("date", json!(20260105)))).expect_err("refused");
    assert_eq!(refusal.code, "InvalidArguments");
    assert_eq!(refusal.message, "date is not text");
    assert_eq!(
        code(trade::trade(&arguments(("note", json!(["x"]))))),
        "InvalidArguments"
    );
    assert_eq!(
        code(trade::trade(&arguments((
            "note",
            json!("x".repeat(NOTE_LENGTH + 1))
        )))),
        "InvalidArguments"
    );
    assert!(trade::trade(&arguments(("note", json!("é".repeat(NOTE_LENGTH))))).is_ok());
    assert_eq!(
        code(trade::target(
            &json!({ "account": " ", "asset": "CW8", "quantity": 1 })
        )),
        "MissingArgument"
    );
}

// AGT-048 — a note is shown to the owner as the agent wrote it: one holding a control
// character, or one that hides or reorders text, is refused; a line break shows.
#[test]
fn agt_048_a_note_shows_as_written() {
    let with_note = |note: &str| json!({ "account": "PEA", "asset": "CW8", "quantity": 1, "price": 1, "note": note });
    for hidden in [
        "pay\u{202E}evil",
        "a\u{200B}b",
        "bell\u{7}",
        "\u{FEFF}x",
        "a\tb",
    ] {
        let refusal = trade::trade(&with_note(hidden)).expect_err(hidden);
        assert_eq!(refusal.code, "InvalidArguments", "{hidden:?}");
    }
    assert!(trade::trade(&with_note("first line\nsecond line")).is_ok());
    assert!(trade::trade(&with_note("first line\r\nsecond line")).is_ok());
}

// AGT-048A — any other text argument is bounded before the core reads it.
#[test]
fn agt_048a_a_text_argument_is_bounded() {
    let at = |length: usize| json!({ "isin": "x".repeat(length) });
    assert_eq!(
        code(optional_text(&at(TEXT_LENGTH + 1), "isin")),
        "InvalidArguments"
    );
    assert_eq!(
        optional_text(&at(TEXT_LENGTH), "isin"),
        Ok(Some("x".repeat(TEXT_LENGTH)))
    );
    let refusal = figure(&json!({ "price": "9".repeat(500) }), "price").expect_err("refused");
    assert!(refusal
        .message
        .ends_with(&format!("\"{}\"", "9".repeat(40))));
    let account = |length: usize| json!({ "account": "x".repeat(length) });
    assert_eq!(
        code(text(&account(TEXT_LENGTH + 1), "account")),
        "InvalidArguments"
    );
    assert_eq!(
        text(&account(TEXT_LENGTH), "account").map(str::len),
        Ok(TEXT_LENGTH)
    );
}
