use super::*;
use crate::context::account_import::domain::file::{read_file, ReadingChoices};

const DOT_DAY_FIRST: RowFormat = RowFormat {
    decimal_mark: DecimalMark::Dot,
    date_format: DateFormat::DayMonthYear,
};

fn columns() -> MappedColumns {
    MappedColumns {
        date: "Date".into(),
        operation: "Opération".into(),
        isin: None,
        reference: None,
        name: Some("libellé".into()),
        quantity: Some("Qté".into()),
        unit_price: Some("Prix".into()),
        gross_amount: Some("Brut".into()),
        fees: Some("Courtage".into()),
        net_amount: Some("Net".into()),
        currency: Some("Devise".into()),
    }
}

fn labels() -> Vec<OperationLabel> {
    [
        ("Achat Comptant", OperationType::Purchase),
        ("Vente Comptant", OperationType::Sale),
        ("Encaissement coupons", OperationType::Dividend),
        ("Virement", OperationType::Deposit),
        ("Retrait", OperationType::Withdrawal),
        ("Frais de tenue", OperationType::AccountFee),
        ("TAXE TRANSAC FINAN", OperationType::TradeTax),
        ("OST détachement", OperationType::NotImported),
        ("Mouvement espèces", OperationType::DepositOrWithdrawal),
        // A mapper's file may give an empty label a type; no row takes it (IMP-022).
        ("", OperationType::Deposit),
    ]
    .into_iter()
    .map(|(label, transaction_type)| OperationLabel {
        label: label.into(),
        transaction_type,
    })
    .collect()
}

const HEADER: &str = "libellé;Opération;Date;Qté;Prix;Brut;Courtage;Net;Devise;\n";

fn rows(lines: &str) -> Vec<RowRead> {
    let text = format!("{HEADER}{lines}");
    // The mapper's separator, as a saved one gives it (IMP-020E): a short line would
    // otherwise defeat detection (IMP-012).
    let choices = ReadingChoices {
        separator: Some(crate::context::account_import::domain::Separator::Semicolon),
        ..ReadingChoices::default()
    };
    let (file, _) = read_file(text.as_bytes(), &choices).expect("read");
    read_rows(&file, &columns(), &labels(), DOT_DAY_FIRST, "EUR")
        .expect("rows")
        .into_iter()
        .map(|row| row.read)
        .collect()
}

fn operation(read: &RowRead) -> &OperationRead {
    match read {
        RowRead::Operation(operation) => operation,
        other => panic!("not an operation: {other:?}"),
    }
}

// IMP-031 / IMP-032 — a fee row reads its amount from the net amount, else the gross one,
// sign ignored, and names no asset even when its name column is filled.
#[test]
fn imp_031_an_account_fee_reads_its_amount_and_no_asset() {
    let read = rows(
        "Droits de garde;Frais de tenue;05/01/2026;;;-20;;-24;EUR;\n\
         Droits de garde;Frais de tenue;05/02/2026;;;-20;;;EUR;\n",
    );
    assert_eq!(read.len(), 2);
    for (row, amount) in read.iter().zip([24_000_000, 20_000_000]) {
        let fee = operation(row);
        assert_eq!(fee.figures, RowFigures::AccountFee { amount });
        assert_eq!(fee.asset, AssetRead::default());
    }
}

// IMP-013A — sign ignored, spaces between thousands, dots too under the comma, a seventh
// decimal rounded down; a comma under the dot does not read.
#[test]
fn imp_013a_how_a_figure_is_read() {
    assert_eq!(
        read_figure("-1 234.5", DecimalMark::Dot),
        Some(1_234_500_000)
    );
    assert_eq!(
        read_figure("1.234,56", DecimalMark::Comma),
        Some(1_234_560_000)
    );
    assert_eq!(
        read_figure("1\u{202f}000,1234567", DecimalMark::Comma),
        Some(1_000_123_456)
    );
    assert_eq!(read_figure(".5", DecimalMark::Dot), Some(500_000));
    assert_eq!(read_figure("1,234.56", DecimalMark::Dot), None);
    assert_eq!(read_figure("12 EUR", DecimalMark::Dot), None);
    assert_eq!(read_figure("-", DecimalMark::Dot), None);
    assert_eq!(read_figure("12 34", DecimalMark::Dot), None);
    assert_eq!(read_figure("12.34", DecimalMark::Comma), None);
    assert_eq!(read_figure("1 2345,6", DecimalMark::Comma), None);
    assert_eq!(read_figure("1234 567", DecimalMark::Dot), None);
    assert_eq!(read_figure("1,23 4", DecimalMark::Comma), None);
    assert_eq!(read_figure(" 123", DecimalMark::Dot), None);
    assert_eq!(read_figure("1  234", DecimalMark::Dot), None);
    assert_eq!(
        read_figure("1.234 567,8", DecimalMark::Comma),
        Some(1_234_567_800_000)
    );
    assert_eq!(
        read_figure("1\u{a0}234", DecimalMark::Dot),
        Some(1_234_000_000)
    );
    assert_eq!(read_figure("12,", DecimalMark::Comma), Some(12_000_000));
    assert_eq!(
        read_figure("1234,5", DecimalMark::Comma),
        Some(1_234_500_000)
    );
    assert_eq!(
        read_figure("1 234 567", DecimalMark::Dot),
        Some(1_234_567_000_000)
    );
}

// IMP-021 — a mapped column the file lacks is refused when used on that file; headers
// are compared trimmed and case ignored.
#[test]
fn imp_021_a_mapped_column_the_file_lacks_is_refused() {
    let (file, _) = read_file(
        b"DATE ;Operation\n01/02/2024;x\n",
        &ReadingChoices::default(),
    )
    .expect("read");
    let mut mapped = columns();
    mapped.operation = "operation".into();
    let refused = read_rows(&file, &mapped, &labels(), DOT_DAY_FIRST, "EUR");
    assert!(matches!(
        refused,
        Err(AccountImportError::MappedColumnsNotInFile { columns }) if columns == ["libellé", "Qté", "Prix", "Brut", "Courtage", "Net", "Devise"]
    ));
}

// IMP-022 — an empty operation field is rejected the same way, with an empty label.
#[test]
fn imp_022_an_empty_operation_field_is_rejected() {
    let read = rows("X;;03/01/2024;1;1;1;0;1;EUR;\n");
    assert_eq!(
        read[0],
        RowRead::Rejected(RowRejection::OperationTypeMissing { label: "".into() })
    );
}

// IMP-022 — a label without a type is rejected with it; a not-imported label is so.
#[test]
fn imp_022_each_operation_label_has_its_type() {
    let read = rows(
        "X;Souscription;03/01/2024;1;1;1;0;1;EUR;\nX; ost DÉTACHEMENT ;03/01/2024;;;;;;EUR;\n",
    );
    assert_eq!(
        read[0],
        RowRead::Rejected(RowRejection::OperationTypeMissing {
            label: "Souscription".into()
        })
    );
    assert_eq!(
        read[1],
        RowRead::NotImported {
            label: "ost DÉTACHEMENT".into(),
            date: Some("2024-01-03".into()),
            asset: AssetRead {
                isin: None,
                reference: None,
                name: Some("X".into()),
            },
        }
    );
}

// IMP-016 / IMP-030 — a short line, an unreadable date and an unreadable figure are
// rejected naming what failed.
#[test]
fn imp_030_a_date_or_figure_that_does_not_read_is_a_rejection() {
    let read = rows("X;Achat Comptant;03/01/2024\nX;Achat Comptant;2024-01-03;1;1;1;0;1;EUR;\nX;Achat Comptant;03/01/2024;1;1,5;1;0;1;EUR;\n");
    assert_eq!(read[0], RowRead::Rejected(RowRejection::LineTooShort));
    assert_eq!(
        read[1],
        RowRead::Rejected(RowRejection::DateUnreadable {
            column: "Date".into()
        })
    );
    assert_eq!(
        read[2],
        RowRead::Rejected(RowRejection::FigureUnreadable {
            column: "Prix".into()
        })
    );
}

// IMP-030 / IMP-031 — for each type, the columns whose figure it uses: one that does not read
// there rejects the row, naming it; anywhere else it is ignored.
#[test]
fn imp_030_only_a_figure_the_type_uses_rejects_the_row() {
    const FIGURES: [&str; 5] = ["Qté", "Prix", "Brut", "Courtage", "Net"];
    let amounts: &[&str] = &["Net"];
    for (label, used) in [
        ("Achat Comptant", ["Qté", "Prix", "Courtage"].as_slice()),
        ("Vente Comptant", ["Qté", "Prix", "Courtage"].as_slice()),
        ("Encaissement coupons", amounts),
        ("Virement", amounts),
        ("Retrait", amounts),
        ("Frais de tenue", amounts),
        ("Mouvement espèces", amounts),
        ("OST détachement", &[]),
    ] {
        for column in FIGURES {
            let fields = FIGURES.map(|name| if name == column { "-" } else { "10" });
            let read = rows(&format!("X;{label};03/01/2024;{};EUR;\n", fields.join(";")));
            let rejected = RowRead::Rejected(RowRejection::FigureUnreadable {
                column: column.into(),
            });
            assert_eq!(
                read[0] == rejected,
                used.contains(&column),
                "{label}: {column}"
            );
            let taken = matches!(read[0], RowRead::Operation(_) | RowRead::NotImported { .. });
            assert_eq!(taken, !used.contains(&column), "{label}: {column}");
        }
    }
}

// IMP-031 — a figure read in place of an empty one is used: the gross amount of a purchase
// with no unit price, and of a row with no net amount.
#[test]
fn imp_031_the_gross_amount_read_in_place_of_another_rejects_the_row() {
    let read = rows(concat!(
        "X;Achat Comptant;03/01/2024;10;;-;1;10;EUR;\n",
        "X;Virement;03/01/2024;;;-;;;EUR;\n",
    ));
    let rejected = RowRead::Rejected(RowRejection::FigureUnreadable {
        column: "Brut".into(),
    });
    assert_eq!(read, [rejected.clone(), rejected]);
}

// IMP-031 — with no fees column in the mapper, a purchase and a sale have no fees.
#[test]
fn imp_031_no_fees_column_reads_as_no_fees() {
    let text = format!(
        "{HEADER}X;Achat Comptant;03/01/2024;10;12;;-;;EUR;\nX;Vente Comptant;04/01/2024;10;12;;-;;EUR;\n"
    );
    let (file, _) = read_file(text.as_bytes(), &ReadingChoices::default()).expect("read");
    let mapped = MappedColumns {
        fees: None,
        ..columns()
    };
    let read = read_rows(&file, &mapped, &labels(), DOT_DAY_FIRST, "EUR").expect("rows");
    let fees: Vec<i64> = read
        .iter()
        .map(|row| match operation(&row.read).figures {
            RowFigures::Purchase { fees, .. } | RowFigures::Sale { fees, .. } => fees,
            _ => panic!("not a trade"),
        })
        .collect();
    assert_eq!(fees, [0, 0]);
}

// IMP-031 / IMP-034 — a trade tax uses its amount, and its quantity when it has one.
#[test]
fn imp_034_a_trade_tax_uses_its_amount_and_its_quantity() {
    let read_tax = |figures: &str| {
        let mut read = rows(&format!(
            "X;Achat Comptant;03/01/2024;10;12;;1;;EUR;\nX;TAXE TRANSAC FINAN;03/01/2024;{figures};EUR;\n"
        ));
        read.remove(1)
    };
    assert!(matches!(
        read_tax("10;-;-;-;0.36"),
        RowRead::JoinedTradeTax { .. }
    ));
    for (figures, column) in [("-;;;;0.36", "Qté"), ("10;;;;-", "Net")] {
        assert_eq!(
            read_tax(figures),
            RowRead::Rejected(RowRejection::FigureUnreadable {
                column: column.into()
            })
        );
    }
}

// IMP-031 — signs ignored; the unit price from the gross amount when absent, rounded
// down; zero quantity refused first; fees zero when empty; net amount, else gross.
#[test]
fn imp_031_the_figures_of_each_type() {
    let read = rows(concat!(
        "ACME;Achat Comptant;03/01/2024;3;;-100;;-101;EUR;\n",
        "ACME;Vente Comptant;04/01/2024;-2;12.5;;1.5;;EUR;\n",
        "ACME;Achat Comptant;05/01/2024;0;;-100;;;EUR;\n",
        "ACME;Achat Comptant;05/01/2024;;10;;;;EUR;\n",
        "ACME;Encaissement coupons;06/01/2024;;;8;;6.4;EUR;\n",
        "ACME;Encaissement coupons;06/01/2024;;;8;;;EUR;\n",
        ";Virement;07/01/2024;;;500;;;;\n",
        ";Retrait;07/01/2024;;;;;;;\n",
    ));
    assert_eq!(
        operation(&read[0]).figures,
        RowFigures::Purchase {
            quantity: 3_000_000,
            unit_price: 33_333_333,
            fees: 0
        }
    );
    assert_eq!(
        operation(&read[1]).figures,
        RowFigures::Sale {
            quantity: 2_000_000,
            unit_price: 12_500_000,
            fees: 1_500_000
        }
    );
    assert_eq!(read[2], RowRead::Rejected(RowRejection::QuantityZero));
    assert_eq!(
        read[3],
        RowRead::Rejected(RowRejection::FigureMissing {
            field: "quantity".into()
        })
    );
    assert_eq!(
        operation(&read[4]).figures,
        RowFigures::Dividend { amount: 6_400_000 }
    );
    assert_eq!(
        operation(&read[5]).figures,
        RowFigures::Dividend { amount: 8_000_000 }
    );
    let deposit = operation(&read[6]);
    assert_eq!(
        deposit.figures,
        RowFigures::Deposit {
            amount: 500_000_000
        }
    );
    assert_eq!(
        (&deposit.asset, &deposit.currency),
        (&AssetRead::default(), &None)
    );
    assert_eq!(
        read[7],
        RowRead::Rejected(RowRejection::FigureMissing {
            field: "net_amount".into()
        })
    );
    assert_eq!(operation(&read[0]).date, "2024-01-03");
    assert_eq!(operation(&read[0]).asset.name.as_deref(), Some("ACME"));
    assert_eq!(operation(&read[0]).currency.as_deref(), Some("EUR"));
}

// #548 / IMP-031A — a deposit or a withdrawal by its sign: a positive amount, or one with
// no sign, is a deposit, a negative one a withdrawal, of the amount without its sign; the
// net amount's sign when the net amount is read, the gross amount's otherwise.
#[test]
fn imp_031a_a_deposit_or_a_withdrawal_by_its_sign() {
    let read = rows(concat!(
        ";Mouvement espèces;07/01/2024;;;;;500;;\n",
        ";Mouvement espèces;08/01/2024;;;;;-120.5;;\n",
        ";Mouvement espèces;09/01/2024;;;+30;;;;\n",
        ";Mouvement espèces;10/01/2024;;;-40;;;;\n",
        ";Mouvement espèces;11/01/2024;;;;;;;\n",
        ";Mouvement espèces;12/01/2024;;;50;;-50;;\n",
    ));
    let deposit = operation(&read[0]);
    assert_eq!(
        deposit.figures,
        RowFigures::Deposit {
            amount: 500_000_000
        }
    );
    assert_eq!(deposit.asset, AssetRead::default());
    assert_eq!(
        operation(&read[1]).figures,
        RowFigures::Withdrawal {
            amount: 120_500_000
        }
    );
    assert_eq!(
        operation(&read[2]).figures,
        RowFigures::Deposit { amount: 30_000_000 }
    );
    assert_eq!(
        operation(&read[3]).figures,
        RowFigures::Withdrawal { amount: 40_000_000 }
    );
    assert_eq!(
        read[4],
        RowRead::Rejected(RowRejection::FigureMissing {
            field: "net_amount".into()
        })
    );
    // The net amount is the one read: its sign decides, not the gross amount's.
    assert_eq!(
        operation(&read[5]).figures,
        RowFigures::Withdrawal { amount: 50_000_000 }
    );
}

// IMP-034 — a trade tax joins the first purchase of its asset, date and quantity not yet
// holding one; a second one the next; one with none is rejected.
#[test]
fn imp_034_a_trade_tax_joins_its_purchase() {
    let read = rows(concat!(
        "ACME;Achat Comptant;03/01/2024;10;12;;1;;EUR;\n",
        "ACME;Achat Comptant;03/01/2024;10;12;;2;;EUR;\n",
        "ACME;TAXE TRANSAC FINAN;03/01/2024;10;;;;0.36;EUR;\n",
        "ACME;TAXE TRANSAC FINAN;03/01/2024;;;0.4;;;EUR;\n",
        "ACME;TAXE TRANSAC FINAN;03/01/2024;10;;;;0.36;EUR;\n",
        "OTHER;TAXE TRANSAC FINAN;03/01/2024;10;;;;0.36;EUR;\n",
        "FREE;Achat Comptant;03/01/2024;10;12;;1;;EUR;\n",
        "FREE;TAXE TRANSAC FINAN;04/01/2024;10;;;;0.36;EUR;\n",
        "FREE;TAXE TRANSAC FINAN;03/01/2024;9;;;;0.36;EUR;\n",
    ));
    let fees = |read: &RowRead| match operation(read).figures {
        RowFigures::Purchase { fees, .. } => fees,
        _ => panic!("not a purchase"),
    };
    assert_eq!((fees(&read[0]), fees(&read[1])), (1_360_000, 2_400_000));
    assert!(matches!(
        &read[2],
        RowRead::JoinedTradeTax { purchase_line: 2, operation }
            if matches!(operation.figures, RowFigures::TradeTax { .. })
    ));
    assert!(matches!(
        read[3],
        RowRead::JoinedTradeTax {
            purchase_line: 3,
            ..
        }
    ));
    assert_eq!(read[4], RowRead::Rejected(RowRejection::TradeTaxUnpaired));
    assert_eq!(read[5], RowRead::Rejected(RowRejection::TradeTaxUnpaired));
    // Another date, then another quantity, than the purchase left without a tax.
    assert_eq!(read[7], RowRead::Rejected(RowRejection::TradeTaxUnpaired));
    assert_eq!(read[8], RowRead::Rejected(RowRejection::TradeTaxUnpaired));
    assert_eq!(fees(&read[6]), 1_000_000);
}

// IMP-037 / IMP-034 — a trade tax in another currency joins no purchase and leaves its fees
// alone; one in the account's currency, whatever its case, or with none, joins it.
#[test]
fn imp_037_a_trade_tax_in_another_currency_joins_no_purchase() {
    for (currency, joined) in [("USD", false), ("EUR", true), ("eur", true), ("", true)] {
        let read = rows(&format!(
            "ACME;Achat Comptant;03/01/2024;10;12;;1;;EUR;\n\
             ACME;TAXE TRANSAC FINAN;03/01/2024;10;;;;0.36;{currency};\n"
        ));
        let fees = if joined { 1_360_000 } else { 1_000_000 };
        assert_eq!(
            operation(&read[0]).figures,
            RowFigures::Purchase {
                quantity: 10_000_000,
                unit_price: 12_000_000,
                fees,
            },
            "{currency}"
        );
        assert_eq!(
            matches!(
                read[1],
                RowRead::JoinedTradeTax {
                    purchase_line: 2,
                    ..
                }
            ),
            joined,
            "{currency}"
        );
    }
}
