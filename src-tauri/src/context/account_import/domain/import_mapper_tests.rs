use super::*;

fn mapper(draft: ImportMapperDraft) -> Result<ImportMapper, AccountImportError> {
    ImportMapper::with_id("broker".to_string(), draft)
}

fn draft(name: &str) -> ImportMapperDraft {
    ImportMapperDraft {
        info: MapperInfo {
            provider: name.to_string(),
        },
        separator: Separator::Semicolon,
        decimal_mark: DecimalMark::Dot,
        date_format: DateFormat::DayMonthYear,
        encoding: Encoding::Windows1252,
        columns: MappedColumns {
            date: "Date".to_string(),
            operation: "Opération".to_string(),
            isin: None,
            reference: None,
            name: Some("libellé".to_string()),
            quantity: Some("Qté".to_string()),
            unit_price: None,
            gross_amount: None,
            fees: None,
            net_amount: None,
            currency: None,
        },
        operation_types: Vec::new(),
        asset_matches: Vec::new(),
    }
}

// IMP-024 — a provider is stored trimmed; one empty once trimmed is refused.
#[test]
fn imp_024_a_provider_is_trimmed_and_never_empty() {
    let held = mapper(draft("  Broker PEA ")).expect("named");
    assert_eq!(held.info.provider, "Broker PEA");
    assert!(matches!(
        mapper(draft("   ")),
        Err(AccountImportError::MapperProviderEmpty)
    ));
}

// IMP-024 — providers are compared case and accents ignored.
#[test]
fn imp_024_providers_compare_case_and_accents_ignored() {
    let held = mapper(draft("Épargne Société")).expect("named");
    assert!(held.has_provider(" epargne SOCIETE"));
    assert!(!held.has_provider("Epargne"));
}

// IMP-021 — the date, the operation and one asset column are required.
#[test]
fn imp_021_the_date_the_operation_and_an_asset_column_are_required() {
    let mut no_date = draft("A");
    no_date.columns.date = " ".to_string();
    assert!(matches!(
        mapper(no_date),
        Err(AccountImportError::MapperColumnMissing)
    ));
    let mut no_asset = draft("B");
    no_asset.columns.name = Some(String::new());
    assert!(matches!(
        mapper(no_asset),
        Err(AccountImportError::MapperColumnMissing)
    ));
    let mut by_isin = draft("C");
    by_isin.columns.name = None;
    by_isin.columns.isin = Some("ISIN".to_string());
    assert!(mapper(by_isin).is_ok());
}

// IMP-024A — every text is at most MAPPER_TEXT_LENGTH characters, counted as characters.
#[test]
fn imp_024a_a_text_longer_than_the_bound_is_refused() {
    let mut long_label = draft("A");
    long_label.operation_types.push(OperationLabel {
        label: "x".repeat(MAPPER_TEXT_LENGTH + 1),
        transaction_type: OperationType::Purchase,
    });
    assert!(matches!(
        mapper(long_label),
        Err(AccountImportError::MapperTextTooLong)
    ));
    let mut long_header = draft("B");
    long_header.columns.fees = Some("x".repeat(MAPPER_TEXT_LENGTH + 1));
    assert!(matches!(
        mapper(long_header),
        Err(AccountImportError::MapperTextTooLong)
    ));
    let mut exact = draft(&"é".repeat(MAPPER_TEXT_LENGTH));
    exact.asset_matches.push(AssetMatch {
        read: "é".repeat(MAPPER_TEXT_LENGTH),
        asset_id: "asset-1".to_string(),
    });
    assert!(mapper(exact).is_ok());
}

// A draft carrying a field it does not have is refused when read.
#[test]
fn a_draft_with_an_unknown_field_is_refused() {
    let mut sent = serde_json::to_value(draft("A")).expect("serializes");
    sent["extra"] = serde_json::json!(1);
    assert!(serde_json::from_value::<ImportMapperDraft>(sent).is_err());
}

// IMP-020 / IMP-020B — a mapper's file reads back as what was written, a byte order mark
// aside; what does not read says why.
#[test]
fn imp_020b_a_file_reads_back_and_a_bad_one_says_why() {
    let held = mapper(draft("Broker")).expect("valid");
    let file = held.to_file().expect("written");
    assert_eq!(
        ImportMapperDraft::from_file(&file).expect("reads"),
        draft("Broker")
    );
    let with_mark = [&[0xEF, 0xBB, 0xBF], file.as_slice()].concat();
    assert!(ImportMapperDraft::from_file(&with_mark).is_ok());
}

// IMP-020H (owner, 2026-11-22, #722) — a file that does not decode as a mapper names its
// problem and the line, never the reader's own text.
#[test]
fn imp_020h_a_bad_file_names_its_problem_and_line() {
    let refused = |bytes: &[u8]| match ImportMapperDraft::from_file(bytes) {
        Err(AccountImportError::MapperFileInvalid {
            problem,
            field,
            line,
        }) => (problem, field, line),
        other => panic!("refused as invalid: {other:?}"),
    };
    assert_eq!(
        refused(b"{\n  \"info\":\n  oops"),
        (MapperFileProblem::NotJson, None, 3)
    );
    assert_eq!(
        refused(br#"{"info":{"provider":"A"}}"#),
        (
            MapperFileProblem::MissingField,
            Some("separator".to_string()),
            1
        )
    );
    assert_eq!(
        refused(br#"{"info":"#),
        (MapperFileProblem::NotJson, None, 1),
        "a file that ends early"
    );
    assert_eq!(
        refused(b"{\n\"info\": {\"provider\": \"A\"}\n}"),
        (
            MapperFileProblem::MissingField,
            Some("separator".to_string()),
            3
        ),
        "the line where the entry lacking it closes"
    );
    assert_eq!(
        refused(b"{\n\"info\": {\"provider\": 7}\n}"),
        (MapperFileProblem::InvalidValue, None, 2)
    );
    let mut extra = serde_json::to_value(draft("A")).expect("serializes");
    extra["built_in"] = serde_json::json!(true);
    let (problem, field, _) = refused(extra.to_string().as_bytes());
    assert_eq!(
        (problem, field.as_deref()),
        (MapperFileProblem::UnknownField, Some("built_in"))
    );
    let long = format!(r#"{{"{}":1}}"#, "x".repeat(5_000));
    let (_, field, _) = refused(long.as_bytes());
    let field = field.expect("named");
    assert!(field.chars().count() <= 60, "a field name is bounded");
}

// IMP-020 — a new mapper's file name reads as its provider, and takes no held one.
#[test]
fn imp_020_a_new_mappers_file_name() {
    assert_eq!(
        new_mapper_id("Épargne: Société/PEA", &[]),
        "epargne-societe-pea"
    );
    assert_eq!(new_mapper_id("../..", &[]), "mapper");
    assert_eq!(
        new_mapper_id("Broker", &["BROKER".to_string(), "broker-2".to_string()]),
        "broker-3"
    );
}

// IMP-020 — a file name works on every platform shipped, a reserved one taking a suffix.
#[test]
fn imp_020_a_name_windows_reserves_is_not_taken() {
    assert_eq!(new_mapper_id("CON", &[]), "con-mapper");
    assert_eq!(new_mapper_id("com1", &[]), "com1-mapper");
    for id in ["nul", "Aux.x", "a.", "a ", "a?b", "a|b", "a*b", "a\nb"] {
        assert!(!names_a_file(id), "{id}");
    }
    assert!(names_a_file("console"));
}

// IMP-020B — a field a mapper does not have is refused at any depth, never dropped.
#[test]
fn imp_020b_a_nested_unknown_field_is_refused() {
    let mut with_lists = draft("Broker");
    with_lists.operation_types = vec![OperationLabel {
        label: "Buy".to_string(),
        transaction_type: OperationType::Purchase,
    }];
    with_lists.asset_matches = vec![AssetMatch {
        read: "Name".to_string(),
        asset_id: "a-1".to_string(),
    }];
    let written = serde_json::to_string(&with_lists).expect("JSON");
    assert!(ImportMapperDraft::from_file(written.as_bytes()).is_ok());
    let value: serde_json::Value = serde_json::from_str(&written).expect("JSON");
    for pointer in [
        "/info",
        "/columns",
        "/operation_types/0",
        "/asset_matches/0",
    ] {
        let mut changed = value.clone();
        changed
            .pointer_mut(pointer)
            .and_then(serde_json::Value::as_object_mut)
            .expect("an object")
            .insert("extra".to_string(), serde_json::json!(1));
        assert!(
            ImportMapperDraft::from_file(changed.to_string().as_bytes()).is_err(),
            "{pointer}"
        );
    }
}
