use crate::context::account_import::domain::file::{read_date, FileLine, ImportFile};
use crate::context::account_import::domain::{
    DateFormat, DecimalMark, MappedColumns, OperationLabel, OperationType,
};
use crate::context::account_import::error::AccountImportError;
use serde::{Deserialize, Serialize};
use specta::Type;

/// One unit in micro-units (TRX-024).
const MICRO: i128 = 1_000_000;

/// The asset a row names, each field as read, trimmed; empty ones are `None` (IMP-032).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct AssetRead {
    /// The ISIN read.
    pub isin: Option<String>,
    /// The reference read.
    pub reference: Option<String>,
    /// The name read.
    pub name: Option<String>,
}

/// IMP-031 — a row's figures for its type, in micro-units, signs ignored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "type")]
pub enum RowFigures {
    /// A purchase: its quantity, unit price and fees, a joined trade tax included (IMP-034).
    Purchase {
        /// Quantity bought.
        quantity: i64,
        /// Unit price.
        unit_price: i64,
        /// Fees.
        fees: i64,
    },
    /// A sale: its quantity, unit price and fees.
    Sale {
        /// Quantity sold.
        quantity: i64,
        /// Unit price.
        unit_price: i64,
        /// Fees.
        fees: i64,
    },
    /// A dividend's amount.
    Dividend {
        /// Amount.
        amount: i64,
    },
    /// A deposit's amount.
    Deposit {
        /// Amount.
        amount: i64,
    },
    /// A withdrawal's amount.
    Withdrawal {
        /// Amount.
        amount: i64,
    },
    /// An Account Fee's amount.
    AccountFee {
        /// Amount.
        amount: i64,
    },
    /// A trade tax: its amount, and its quantity when the row has one (IMP-034).
    TradeTax {
        /// Amount.
        amount: i64,
        /// Quantity, when the row has one.
        quantity: Option<i64>,
    },
}

/// A row read as an operation, before it is matched and judged (IMP-030).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct OperationRead {
    /// The day, `YYYY-MM-DD`.
    pub date: String,
    /// The asset as read; all `None` for a deposit, a withdrawal and an Account Fee (IMP-032).
    pub asset: AssetRead,
    /// The row's own currency, when the mapper names its column and the field holds one.
    pub currency: Option<String>,
    /// Its figures.
    pub figures: RowFigures,
}

impl OperationRead {
    /// IMP-037 — whether the row names a currency that is not the account's, case ignored.
    pub(crate) fn is_in_another_currency(&self, account_currency: &str) -> bool {
        self.currency
            .as_deref()
            .is_some_and(|own| !own.eq_ignore_ascii_case(account_currency))
    }
}

/// Why a row is rejected before it is matched and judged (IMP-016, IMP-022, IMP-030,
/// IMP-031, IMP-034).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "code")]
pub enum RowRejection {
    /// The line holds fewer fields than the header (IMP-016).
    LineTooShort,
    /// The operation label has no operation type in the mapper (IMP-022).
    OperationTypeMissing {
        /// The label read.
        label: String,
    },
    /// The date does not read in the date format (IMP-030).
    DateUnreadable {
        /// The date column's header.
        column: String,
    },
    /// A figure does not read (IMP-030).
    FigureUnreadable {
        /// The figure's column header.
        column: String,
    },
    /// A figure the type needs is missing; `field` names the mapped field (IMP-031).
    FigureMissing {
        /// The mapped field, as `MappedColumns` names it.
        field: String,
    },
    /// A purchase or a sale of a quantity of zero (TRX-020).
    QuantityZero,
    /// A trade tax with no purchase of its asset, date and quantity in the file (IMP-034).
    TradeTaxUnpaired,
}

/// What a line of the file reads as (IMP-030).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "status")]
pub enum RowRead {
    /// An operation, to be matched and judged.
    Operation(OperationRead),
    /// A trade tax added to the purchase on line `purchase_line` (IMP-034).
    JoinedTradeTax {
        /// The purchase's line number.
        purchase_line: u32,
        /// The trade tax as read.
        operation: OperationRead,
    },
    /// A label the mapper leaves to record by hand (IMP-022).
    NotImported {
        /// The label read.
        label: String,
        /// The date, when it reads.
        date: Option<String>,
        /// The asset as read.
        asset: AssetRead,
    },
    /// Rejected before it is matched.
    Rejected(RowRejection),
}

/// A line of the file and what it reads as.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct Row {
    /// Its line number in the file, from 1 for the header.
    pub line: u32,
    /// What it reads as.
    pub read: RowRead,
}

/// Where each mapped column sits in the file (IMP-021).
struct Located<'a> {
    columns: &'a MappedColumns,
    date: usize,
    operation: usize,
    isin: Option<usize>,
    reference: Option<usize>,
    name: Option<usize>,
    quantity: Option<usize>,
    unit_price: Option<usize>,
    gross_amount: Option<usize>,
    fees: Option<usize>,
    net_amount: Option<usize>,
    currency: Option<usize>,
}

/// IMP-021 — the position of every mapped column; the columns the file lacks refused, all named.
fn locate<'a>(
    columns: &'a MappedColumns,
    file: &ImportFile,
) -> Result<Located<'a>, AccountImportError> {
    let mapped = [
        Some(&columns.date),
        Some(&columns.operation),
        columns.isin.as_ref(),
        columns.reference.as_ref(),
        columns.name.as_ref(),
        columns.quantity.as_ref(),
        columns.unit_price.as_ref(),
        columns.gross_amount.as_ref(),
        columns.fees.as_ref(),
        columns.net_amount.as_ref(),
        columns.currency.as_ref(),
    ];
    let mut lacking: Vec<String> = Vec::new();
    for name in mapped.into_iter().flatten() {
        let name = name.trim();
        if file.column(name).is_none()
            && !lacking
                .iter()
                .any(|seen| seen.to_lowercase() == name.to_lowercase())
        {
            lacking.push(name.to_string());
        }
    }
    let find = |name: &str| {
        file.column(name)
            .ok_or_else(|| AccountImportError::MappedColumnsNotInFile {
                columns: lacking.clone(),
            })
    };
    let optional = |name: &Option<String>| name.as_deref().map(find).transpose();
    Ok(Located {
        columns,
        date: find(&columns.date)?,
        operation: find(&columns.operation)?,
        isin: optional(&columns.isin)?,
        reference: optional(&columns.reference)?,
        name: optional(&columns.name)?,
        quantity: optional(&columns.quantity)?,
        unit_price: optional(&columns.unit_price)?,
        gross_amount: optional(&columns.gross_amount)?,
        fees: optional(&columns.fees)?,
        net_amount: optional(&columns.net_amount)?,
        currency: optional(&columns.currency)?,
    })
}

/// How the figures and dates of a file are read.
#[derive(Debug, Clone, Copy)]
pub struct RowFormat {
    /// The mark before a figure's decimals (IMP-013).
    pub decimal_mark: DecimalMark,
    /// The date format (IMP-014).
    pub date_format: DateFormat,
}

/// IMP-030 — every line of `file` read through `columns` and `labels`, in the file's order,
/// trade taxes joined to their purchases (IMP-034), but for one in another currency than
/// `account_currency`: it stays an operation, to be rejected as any other row is (IMP-037).
pub fn read_rows(
    file: &ImportFile,
    columns: &MappedColumns,
    labels: &[OperationLabel],
    format: RowFormat,
    account_currency: &str,
) -> Result<Vec<Row>, AccountImportError> {
    let located = locate(columns, file)?;
    let mut rows: Vec<Row> = file
        .lines
        .iter()
        .map(|line| Row {
            line: u32::try_from(line.number).unwrap_or(u32::MAX),
            read: read_line(line, file.header.len(), &located, labels, format)
                .unwrap_or_else(RowRead::Rejected),
        })
        .collect();
    join_trade_taxes(&mut rows, account_currency);
    Ok(rows)
}

/// One line read, or the reason it is rejected.
#[expect(clippy::too_many_lines, reason = "not cut yet")]
fn read_line(
    line: &FileLine,
    header_length: usize,
    located: &Located,
    labels: &[OperationLabel],
    format: RowFormat,
) -> Result<RowRead, RowRejection> {
    if line.fields.len() < header_length {
        return Err(RowRejection::LineTooShort);
    }
    let field = |position: usize| line.fields.get(position).map_or("", String::as_str);
    let label = field(located.operation);
    let operation_type = labels
        .iter()
        .find(|known| {
            !label.is_empty() && known.label.trim().to_lowercase() == label.to_lowercase()
        })
        .map(|known| known.transaction_type)
        .ok_or_else(|| RowRejection::OperationTypeMissing {
            label: label.to_string(),
        })?;
    let figure =
        |position: Option<usize>, column: &Option<String>| -> Result<Option<i64>, RowRejection> {
            let Some(position) = position else {
                return Ok(None);
            };
            let text = field(position);
            if text.is_empty() {
                return Ok(None);
            }
            read_figure(text, format.decimal_mark)
                .map(Some)
                .ok_or_else(|| RowRejection::FigureUnreadable {
                    column: column.as_deref().unwrap_or_default().trim().to_string(),
                })
        };
    let text = |position: Option<usize>| {
        position
            .map(field)
            .filter(|text| !text.is_empty())
            .map(str::to_string)
    };
    let asset_read = || AssetRead {
        isin: text(located.isin),
        reference: text(located.reference),
        name: text(located.name),
    };
    let columns = located.columns;
    // IMP-030 — each figure is read only by a type that uses it.
    let quantity = || figure(located.quantity, &columns.quantity);
    let gross = || figure(located.gross_amount, &columns.gross_amount);
    let missing = |field: &str| RowRejection::FigureMissing {
        field: field.to_string(),
    };
    let trade = || -> Result<(i64, i64, i64), RowRejection> {
        let quantity = quantity()?.ok_or_else(|| missing("quantity"))?;
        if quantity == 0 {
            return Err(RowRejection::QuantityZero);
        }
        let unit_price = match figure(located.unit_price, &columns.unit_price)? {
            Some(price) => price,
            None => {
                let gross = gross()?.ok_or_else(|| missing("unit_price"))?;
                i64::try_from(i128::from(gross) * MICRO / i128::from(quantity))
                    .map_err(|_| missing("unit_price"))?
            }
        };
        let fees = figure(located.fees, &columns.fees)?.unwrap_or(0);
        Ok((quantity, unit_price, fees))
    };
    // IMP-031 — the net amount, or the gross one when the row has none; and where it was read.
    let amount_from = || -> Result<(i64, Option<usize>), RowRejection> {
        if let Some(net) = figure(located.net_amount, &columns.net_amount)? {
            return Ok((net, located.net_amount));
        }
        let gross = gross()?.ok_or_else(|| missing("net_amount"))?;
        Ok((gross, located.gross_amount))
    };
    let amount = || amount_from().map(|(amount, _)| amount);
    let figures = match operation_type {
        OperationType::Purchase => {
            let (quantity, unit_price, fees) = trade()?;
            RowFigures::Purchase {
                quantity,
                unit_price,
                fees,
            }
        }
        OperationType::Sale => {
            let (quantity, unit_price, fees) = trade()?;
            RowFigures::Sale {
                quantity,
                unit_price,
                fees,
            }
        }
        OperationType::Dividend => RowFigures::Dividend { amount: amount()? },
        OperationType::Deposit => RowFigures::Deposit { amount: amount()? },
        OperationType::Withdrawal => RowFigures::Withdrawal { amount: amount()? },
        OperationType::AccountFee => RowFigures::AccountFee { amount: amount()? },
        // IMP-031A — the sign of the amount read gives the direction.
        OperationType::DepositOrWithdrawal => {
            let (amount, read_from) = amount_from()?;
            if read_from.is_some_and(|position| field(position).starts_with('-')) {
                RowFigures::Withdrawal { amount }
            } else {
                RowFigures::Deposit { amount }
            }
        }
        OperationType::TradeTax => RowFigures::TradeTax {
            amount: amount()?,
            quantity: quantity()?,
        },
        OperationType::NotImported => {
            return Ok(RowRead::NotImported {
                label: label.to_string(),
                date: read_date(field(located.date), format.date_format)
                    .map(|date| date.format("%Y-%m-%d").to_string()),
                asset: asset_read(),
            })
        }
    };
    let date = read_date(field(located.date), format.date_format)
        .ok_or_else(|| RowRejection::DateUnreadable {
            column: located.columns.date.trim().to_string(),
        })?
        .format("%Y-%m-%d")
        .to_string();
    let asset = if operation_type.is_cash() {
        AssetRead::default()
    } else {
        asset_read()
    };
    Ok(RowRead::Operation(OperationRead {
        date,
        asset,
        currency: text(located.currency),
        figures,
    }))
}

/// IMP-013A — digits with no separator, or one to three digits then groups of three, each
/// after a separator of `thousands`.
fn whole_digits(whole: &str, thousands: &[char]) -> Option<String> {
    let groups: Vec<&str> = whole.split(thousands).collect();
    let (first, rest) = groups.split_first()?;
    let digits = |group: &str| group.chars().all(|c| c.is_ascii_digit());
    let grouped = rest.is_empty()
        || (1..=3).contains(&first.len()) && rest.iter().all(|group| group.len() == 3);
    (grouped && groups.iter().all(|group| digits(group))).then(|| groups.concat())
}

/// IMP-013A — a figure in micro-units, its sign ignored, a seventh decimal rounded down;
/// `None` when it does not read.
pub fn read_figure(text: &str, decimal_mark: DecimalMark) -> Option<i64> {
    let unsigned = text.strip_prefix(['-', '+']).unwrap_or(text);
    let (decimal, thousands): (char, &[char]) = match decimal_mark {
        DecimalMark::Dot => ('.', &[' ', '\u{a0}', '\u{202f}']),
        DecimalMark::Comma => (',', &[' ', '\u{a0}', '\u{202f}', '.']),
    };
    let (whole, decimals) = unsigned.split_once(decimal).unwrap_or((unsigned, ""));
    let whole = whole_digits(whole, thousands)?;
    let whole = whole.as_str();
    if whole.is_empty() && decimals.is_empty() || !decimals.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let micro: String = decimals.chars().chain("000000".chars()).take(6).collect();
    let whole: i64 = if whole.is_empty() {
        0
    } else {
        whole.parse().ok()?
    };
    whole
        .checked_mul(1_000_000)?
        .checked_add(micro.parse().ok()?)
}

/// IMP-034 — each trade tax added to the fees of the first purchase of its asset, date and
/// quantity not yet holding one; one with no such purchase rejected; one in another
/// currency than the account's left as read (IMP-037).
fn join_trade_taxes(rows: &mut [Row], account_currency: &str) {
    let mut taken: Vec<usize> = Vec::new();
    for tax in 0..rows.len() {
        let Some(Row {
            read:
                RowRead::Operation(OperationRead {
                    date,
                    asset,
                    currency,
                    figures: RowFigures::TradeTax { amount, quantity },
                }),
            ..
        }) = rows.get(tax)
        else {
            continue;
        };
        let (date, asset, currency, amount, quantity) = (
            date.clone(),
            asset.clone(),
            currency.clone(),
            *amount,
            *quantity,
        );
        let operation = OperationRead {
            date,
            asset,
            currency,
            figures: RowFigures::TradeTax { amount, quantity },
        };
        if operation.is_in_another_currency(account_currency) {
            continue;
        }
        let purchase = rows.iter().enumerate().position(|(index, row)| {
            !taken.contains(&index)
                && matches!(
                    &row.read,
                    RowRead::Operation(OperationRead {
                        date: purchase_date,
                        asset: purchase_asset,
                        figures: RowFigures::Purchase { quantity: bought, .. },
                        ..
                    }) if *purchase_date == operation.date
                        && *purchase_asset == operation.asset
                        && quantity.is_none_or(|quantity| quantity == *bought)
                )
        });
        let joined = purchase.and_then(|index| {
            taken.push(index);
            let row = rows.get_mut(index)?;
            if let RowRead::Operation(OperationRead {
                figures: RowFigures::Purchase { fees, .. },
                ..
            }) = &mut row.read
            {
                *fees = fees.saturating_add(amount);
            }
            Some(RowRead::JoinedTradeTax {
                purchase_line: row.line,
                operation,
            })
        });
        if let Some(row) = rows.get_mut(tax) {
            row.read = joined.unwrap_or(RowRead::Rejected(RowRejection::TradeTaxUnpaired));
        }
    }
}

#[cfg(test)]
#[path = "row_tests.rs"]
mod tests;
