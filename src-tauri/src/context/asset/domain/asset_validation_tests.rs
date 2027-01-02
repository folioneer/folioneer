use super::*;
use serde_json::to_value;

fn listed() -> AssetEdit {
    AssetEdit {
        kind: AssetKind::Listed,
        name: "Ardent".to_string(),
        class: AssetClass::Stocks,
        currency: "EUR".to_string(),
        risk_level: 3,
        reference: "ard".to_string(),
        isin: Some("US0378331005".to_string()),
        exchange: None,
        interest_bearing: false,
    }
}

fn reasons_of(given: AssetEdit) -> Vec<AssetInvalidReason> {
    match given.checked() {
        Ok(_) => Vec::new(),
        Err(AssetError::AssetInvalid { reasons }) => reasons,
        Err(other) => panic!("a refusal about fields was expected, got {other:?}"),
    }
}

fn unknown_exchange() -> Option<Exchange> {
    Some(Exchange {
        code: "BOGUS".to_string(),
        label: "BOGUS".to_string(),
    })
}

// AST-S8 — neither its ISIN nor its ticker: both are told in one answer.
#[test]
fn ast_s8_two_fields_left_empty_are_told_together() {
    let reasons = reasons_of(AssetEdit {
        isin: Some("  ".to_string()),
        reference: " ".to_string(),
        ..listed()
    });
    assert_eq!(
        reasons,
        vec![
            AssetInvalidReason::ReferenceEmpty,
            AssetInvalidReason::IsinRequired
        ]
    );
}

// AST-S9 — a name emptied and a currency that does not exist, in one answer.
#[test]
fn ast_s9_an_empty_name_and_an_unknown_currency_are_told_together() {
    let reasons = reasons_of(AssetEdit {
        name: String::new(),
        currency: "EURO".to_string(),
        ..listed()
    });
    assert_eq!(
        reasons,
        vec![
            AssetInvalidReason::NameEmpty,
            AssetInvalidReason::InvalidCurrency {
                currency: "EURO".to_string()
            }
        ]
    );
}

// AST-043 — every field of a listed asset can be told at once, each with one reason.
#[test]
fn ast_043_every_field_is_told_once() {
    let reasons = reasons_of(AssetEdit {
        kind: AssetKind::Listed,
        name: String::new(),
        class: AssetClass::DigitalAsset,
        currency: "EURO".to_string(),
        risk_level: 0,
        reference: String::new(),
        isin: Some("FR0000".to_string()),
        exchange: unknown_exchange(),
        interest_bearing: false,
    });
    let codes: Vec<&str> = reasons.iter().map(AssetInvalidReason::code).collect();
    assert_eq!(
        codes,
        [
            "NameEmpty",
            "ReferenceEmpty",
            "ClassNotAllowed",
            "InvalidCurrency",
            "InvalidRiskLevel",
            "InvalidIsinFormat",
            "InvalidExchange"
        ]
    );
}

// AST-043 — a field its kind forbids is told as forbidden, whatever it holds.
#[test]
fn ast_043_a_forbidden_field_is_told_as_forbidden_whatever_it_holds() {
    let kind = AssetKind::Crypto;
    let reasons = reasons_of(AssetEdit {
        kind,
        class: AssetClass::DigitalAsset,
        isin: Some("not an ISIN".to_string()),
        exchange: unknown_exchange(),
        interest_bearing: true,
        ..listed()
    });
    assert_eq!(
        reasons,
        vec![
            AssetInvalidReason::IsinNotAllowed { kind },
            AssetInvalidReason::ExchangeNotAllowed { kind },
            AssetInvalidReason::InterestNotAllowed { kind }
        ]
    );
}

// AST-S10 — what an AI agent and the command line read names each field, with its code, and
// repeats nothing they typed.
#[test]
fn ast_s10_the_refusal_names_each_field_with_its_code() {
    let error = AssetEdit {
        isin: None,
        currency: "EURO".to_string(),
        ..listed()
    }
    .checked()
    .expect_err("two fields to correct");
    assert_eq!(
        error.to_string(),
        "fields to correct: the currency is not a valid ISO 4217 code (InvalidCurrency); \
         the ISIN is missing: give it, or state the kind Custom for an asset no market lists \
         (IsinRequired)"
    );
}

// The code told in words is the one on the wire.
#[test]
fn the_code_told_is_the_one_on_the_wire() {
    let kind = AssetKind::Crypto;
    for reason in [
        AssetInvalidReason::NameEmpty,
        AssetInvalidReason::ReferenceEmpty,
        AssetInvalidReason::ClassNotAllowed {
            kind,
            class: AssetClass::Stocks,
        },
        AssetInvalidReason::InvalidCurrency {
            currency: String::new(),
        },
        AssetInvalidReason::InvalidRiskLevel { received: 0 },
        AssetInvalidReason::IsinRequired,
        AssetInvalidReason::IsinNotAllowed { kind },
        AssetInvalidReason::InvalidIsinFormat,
        AssetInvalidReason::ExchangeNotAllowed { kind },
        AssetInvalidReason::InvalidExchange {
            exchange_code: String::new(),
        },
        AssetInvalidReason::InterestNotAllowed { kind },
    ] {
        let wire = to_value(&reason).unwrap();
        assert_eq!(wire["code"], reason.code());
    }
}
