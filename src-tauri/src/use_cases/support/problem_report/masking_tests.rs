use super::*;
use crate::core::logger::BACKEND;
use chrono::Utc;

fn shown(values: &[(&str, &str)], masked: bool) -> Vec<String> {
    let line = LogLine {
        at: Utc::now(),
        level: "ERROR".to_string(),
        target: BACKEND.to_string(),
        text: "withdrawal refused".to_string(),
        values: values
            .iter()
            .map(|(label, value)| LoggedValue {
                label: label.to_string(),
                value: value.to_string(),
            })
            .collect(),
    };
    let (text, parts) = read_line(&line);
    assert_eq!(text, "withdrawal refused");
    parts.iter().map(|part| part.shown(masked)).collect()
}

// REP-020 — a name keeps its first letter whatever its length; a figure, a file and a folder
// keep nothing.
#[test]
fn rep_020_a_value_is_masked_whatever_it_is() {
    for (value, masked) in [
        ("PEA Phil", "Pxxxxxxxxx"),
        ("A", "Axxxxxxxxx"),
        ("Épargne", "Éxxxxxxxxx"),
        ("12450000000", "xxxxxxxxxx"),
        ("-3.5", "xxxxxxxxxx"),
        ("", "xxxxxxxxxx"),
        ("/home/phil/releve.csv", "xxxxxxxxxx"),
        (r"C:\Users\Phil", "xxxxxxxxxx"),
        ("releve.csv", "xxxxxxxxxx"),
        ("BOOK.CSV", "xxxxxxxxxx"),
        ("DATA.DB", "Dxxxxxxxxx"),
        ("MC.PA", "Mxxxxxxxxx"),
        ("BRK-B.US", "Bxxxxxxxxx"),
        ("0700.HK", "xxxxxxxxxx"),
        ("true", "txxxxxxxxx"),
    ] {
        assert_eq!(shown(&[("name", value)], true), [format!("name={masked}")]);
    }
}

// REP-021 — the kind of an error stays readable, what it holds is masked under its label.
#[test]
fn rep_021_the_kind_of_an_error_stays_readable() {
    for (error, masked) in [
        ("InsufficientCash", vec!["InsufficientCash"]),
        (
            r#"InsufficientCash { currency: "EUR", balance: 12450000000 }"#,
            vec![
                "InsufficientCash",
                "currency=Exxxxxxxxx",
                "balance=xxxxxxxxxx",
            ],
        ),
        (
            r#"Account(NameTaken { holder: Some("PEA \"Phil\""), archived: false })"#,
            vec![
                "Account",
                "NameTaken",
                "holder=Pxxxxxxxxx",
                "archived=fxxxxxxxxx",
            ],
        ),
        (
            r#"Refusal { code: "AssetNotFound", message: "no asset named Acme" }"#,
            vec!["Refusal", "AssetNotFound", "message=nxxxxxxxxx"],
        ),
        (
            r#"sqlx::Error("disk full at /home/phil")"#,
            vec!["sqlx::Error", "detail=xxxxxxxxxx"],
        ),
        (
            r#"Several([First("a"), Second { on: 2026-12-13 }], "PEA Phil")"#,
            vec![
                "Several",
                "detail=axxxxxxxxx",
                "on=xxxxxxxxxx",
                "detail=Pxxxxxxxxx",
            ],
        ),
    ] {
        assert_eq!(shown(&[("err", error)], true), masked, "{error}");
    }
}

// REP-020, REP-021 — a sentence, or what cannot be read as an error, is masked whole; a name
// under any other label is a value.
#[test]
fn rep_020_what_is_no_kind_of_error_is_masked() {
    for (label, value, masked) in [
        ("err", "Acme not found", "err=Axxxxxxxxx"),
        ("err", "EUR", "err=Exxxxxxxxx"),
        ("err", r#"Broken { name: "Acme"#, "err=Bxxxxxxxxx"),
        ("err", "Broken { Acme Corp }", "err=Bxxxxxxxxx"),
        ("err", "Failed\n\nCaused by:\n    Acme", "err=Fxxxxxxxxx"),
        ("name", "InsufficientCash", "name=Ixxxxxxxxx"),
    ] {
        assert_eq!(shown(&[(label, value)], true), [masked], "{value}");
    }
}

// REP-022 — the values shown on purpose are the log's, on one line.
#[test]
fn rep_022_values_shown_on_purpose_are_the_logs() {
    assert_eq!(
        shown(&[("name", "PEA\nPhil"), ("amount", "12450000000")], false),
        ["name=PEA Phil", "amount=12450000000"]
    );
}

// REP-020 — what a library writes may hold a value anywhere: all of it is one.
#[test]
fn rep_020_the_text_of_a_library_is_masked() {
    let line = LogLine {
        at: Utc::now(),
        level: "WARN".to_string(),
        target: "some_library::client".to_string(),
        text: "could not open PEA Phil".to_string(),
        values: Vec::new(),
    };
    let (text, parts) = read_line(&line);
    assert_eq!(text, "some_library::client");
    assert_eq!(parts[0].shown(true), "message=cxxxxxxxxx");
}

// REP-020 — an error held deeper than any of ours is masked whole, and does not stop the
// application.
#[test]
fn rep_020_an_error_without_an_end_is_masked() {
    let deep = format!("Refused{}", "(".repeat(100_000));
    assert_eq!(shown(&[("err", &deep)], true), ["err=Rxxxxxxxxx"]);
    let nested = format!("{}\"PEA Phil\"{}", "Refused(".repeat(40), ")".repeat(40));
    assert_eq!(shown(&[("err", &nested)], true), ["err=Rxxxxxxxxx"]);
}
