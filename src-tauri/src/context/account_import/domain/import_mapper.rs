use crate::context::account_import::error::AccountImportError;
use anyhow::Result;
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::path::Path;

/// IMP-024A — the longest text a mapper holds, in characters.
pub const MAPPER_TEXT_LENGTH: usize = 500;

/// IMP-020B — the largest mapper file taken in, in bytes.
pub const LARGEST_MAPPER_FILE: u64 = 1_000_000;

/// The character between two fields of a file (IMP-012).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum Separator {
    /// `;`
    Semicolon,
    /// `,`
    Comma,
    /// A tab.
    Tab,
}

impl Separator {
    /// The character it is in a file.
    pub fn character(self) -> char {
        match self {
            Separator::Semicolon => ';',
            Separator::Comma => ',',
            Separator::Tab => '\t',
        }
    }
}

/// The mark before a figure's decimals (IMP-013).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum DecimalMark {
    /// `.`
    Dot,
    /// `,`
    Comma,
}

/// The order a date is written in (IMP-014).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum DateFormat {
    /// Day, month, year.
    DayMonthYear,
    /// Month, day, year.
    MonthDayYear,
    /// Year, month, day.
    YearMonthDay,
}

/// How a file's text is written (IMP-011).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum Encoding {
    /// UTF-8.
    Utf8,
    /// Windows-1252, which reads an ISO-8859-1 file too.
    Windows1252,
}

/// The operation type an operation label stands for (IMP-022).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum OperationType {
    /// A purchase.
    Purchase,
    /// A sale.
    Sale,
    /// A dividend.
    Dividend,
    /// A deposit.
    Deposit,
    /// A withdrawal.
    Withdrawal,
    /// A deposit or a withdrawal by the sign of its amount: positive a deposit, negative a
    /// withdrawal (IMP-031A).
    DepositOrWithdrawal,
    /// An Account Fee, a charge taken from the account's cash.
    AccountFee,
    /// A trade tax, added to its purchase's fees (IMP-034).
    TradeTax,
    /// A corporate action this version leaves to record by hand.
    NotImported,
}

impl OperationType {
    /// Whether this is an operation on the account's cash alone, which names no asset
    /// (IMP-032).
    pub fn is_cash(self) -> bool {
        matches!(
            self,
            Self::Deposit | Self::Withdrawal | Self::DepositOrWithdrawal | Self::AccountFee
        )
    }
}

/// Which column of the file holds each field of a row, by its header (IMP-021). An absent
/// optional column is one the file does not have.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct MappedColumns {
    /// The date's column.
    pub date: String,
    /// The operation label's column.
    pub operation: String,
    /// The asset's ISIN column, when the file has one.
    pub isin: Option<String>,
    /// The asset's reference column, when the file has one.
    pub reference: Option<String>,
    /// The asset's name column, when the file has one.
    pub name: Option<String>,
    /// The quantity's column, when the file has one.
    pub quantity: Option<String>,
    /// The unit price's column, when the file has one.
    pub unit_price: Option<String>,
    /// The gross amount's column, when the file has one.
    pub gross_amount: Option<String>,
    /// The fees' column, when the file has one.
    pub fees: Option<String>,
    /// The net amount's column, when the file has one.
    pub net_amount: Option<String>,
    /// The currency's column, when the file has one.
    pub currency: Option<String>,
}

/// One operation label of the file and the operation type it stands for (IMP-022).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct OperationLabel {
    /// The label as the file writes it.
    pub label: String,
    /// The operation type it stands for.
    pub transaction_type: OperationType,
}

/// A name, ISIN or reference of the file the user matched to an asset (IMP-033).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct AssetMatch {
    /// The name, ISIN or reference as the file writes it.
    pub read: String,
    /// The asset it stands for.
    pub asset_id: String,
}

/// IMP-020H — why a file does not decode as a mapper, for the window to word (#722).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum MapperFileProblem {
    /// The file is not JSON, or ends before it closes.
    NotJson,
    /// A field a mapper needs is missing; the error names it.
    MissingField,
    /// A field a mapper does not have; the error names it.
    UnknownField,
    /// A value outside the ones allowed.
    InvalidValue,
}

/// The longest field name a refusal repeats from a file.
const FIELD_LENGTH: usize = 60;

/// IMP-020H — the reader's error as a typed problem: its line, and the missing or unknown
/// field's name (a missing one is a mapper's own; an unknown one, the file's key, bounded).
fn file_problem(error: &serde_json::Error) -> AccountImportError {
    use serde_json::error::Category;
    // A reader over bytes always counts lines from 1.
    let line = u32::try_from(error.line()).unwrap_or(u32::MAX).max(1);
    // serde_json names a missing or unknown field only in its message; the wording is pinned
    // by `imp_020h_a_bad_file_names_its_problem_and_line` and `tests/csv_import.rs`.
    let message = error.to_string();
    let named = |prefix: &str| {
        message
            .strip_prefix(prefix)
            .and_then(|rest| rest.split_once('`'))
            .map(|(field, _)| field.chars().take(FIELD_LENGTH).collect::<String>())
    };
    let (problem, field) = match error.classify() {
        Category::Io | Category::Syntax | Category::Eof => (MapperFileProblem::NotJson, None),
        Category::Data => {
            if let Some(field) = named("missing field `") {
                (MapperFileProblem::MissingField, Some(field))
            } else if let Some(field) = named("unknown field `") {
                (MapperFileProblem::UnknownField, Some(field))
            } else {
                (MapperFileProblem::InvalidValue, None)
            }
        }
    };
    AccountImportError::MapperFileInvalid {
        problem,
        field,
        line,
    }
}

/// The info entry of a mapper's file (IMP-020).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct MapperInfo {
    /// Who the export comes from, trimmed (IMP-024).
    pub provider: String,
}

/// IMP-020 — how one provider's export is read: a file in the mappers folder, reused.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct ImportMapper {
    /// Its file's name without `.json`: a change of provider keeps it (IMP-025).
    pub id: String,
    /// Who the export comes from.
    pub info: MapperInfo,
    /// The character between two fields.
    pub separator: Separator,
    /// The mark before a figure's decimals.
    pub decimal_mark: DecimalMark,
    /// The order a date is written in.
    pub date_format: DateFormat,
    /// How the file's text is written.
    pub encoding: Encoding,
    /// Which column holds each field of a row.
    pub columns: MappedColumns,
    /// Each operation label and its operation type.
    pub operation_types: Vec<OperationLabel>,
    /// Each name, ISIN or reference matched to an asset.
    pub asset_matches: Vec<AssetMatch>,
    /// IMP-020F — whether it ships with the application, read-only; never in its file.
    pub built_in: bool,
}

/// IMP-020F — the identity of a built-in preset: no file of the mappers folder can take it
/// (`names_a_file` refuses its `:`).
pub fn built_in_id(stem: &str) -> String {
    format!("built-in:{stem}")
}

/// What a mapper holds besides its identity: exactly what its file holds (IMP-020). A field
/// it does not have is refused, never ignored (IMP-020B).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct ImportMapperDraft {
    /// Who the export comes from.
    pub info: MapperInfo,
    /// The character between two fields.
    pub separator: Separator,
    /// The mark before a figure's decimals.
    pub decimal_mark: DecimalMark,
    /// The order a date is written in.
    pub date_format: DateFormat,
    /// How the file's text is written.
    pub encoding: Encoding,
    /// Which column holds each field of a row.
    pub columns: MappedColumns,
    /// Each operation label and its operation type.
    pub operation_types: Vec<OperationLabel>,
    /// Each name, ISIN or reference matched to an asset.
    pub asset_matches: Vec<AssetMatch>,
}

impl ImportMapperDraft {
    /// IMP-020B — a draft read from a mapper's file, a byte order mark dropped; what does not
    /// read names its problem and line, never the reader's text (#722).
    pub fn from_file(bytes: &[u8]) -> Result<Self, AccountImportError> {
        let text = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
        serde_json::from_slice(text).map_err(|e| file_problem(&e))
    }
}

impl MappedColumns {
    /// IMP-021 — the date and the operation column are named, and at least one asset column.
    pub fn check(&self) -> Result<(), AccountImportError> {
        if self.date.trim().is_empty() || self.operation.trim().is_empty() {
            return Err(AccountImportError::MapperColumnMissing);
        }
        if [&self.isin, &self.reference, &self.name]
            .iter()
            .all(|column| {
                column
                    .as_deref()
                    .is_none_or(|header| header.trim().is_empty())
            })
        {
            return Err(AccountImportError::MapperColumnMissing);
        }
        Ok(())
    }
}

impl ImportMapper {
    /// IMP-021 / IMP-024 / IMP-024A — a mapper under the id of its file, validated.
    pub fn with_id(id: String, draft: ImportMapperDraft) -> Result<Self, AccountImportError> {
        let provider = draft.info.provider.trim().to_string();
        if provider.is_empty() {
            return Err(AccountImportError::MapperProviderEmpty);
        }
        let columns = draft.columns;
        columns.check()?;
        let texts = [&provider, &columns.date, &columns.operation]
            .into_iter()
            .chain(
                [
                    &columns.isin,
                    &columns.reference,
                    &columns.name,
                    &columns.quantity,
                    &columns.unit_price,
                    &columns.gross_amount,
                    &columns.fees,
                    &columns.net_amount,
                    &columns.currency,
                ]
                .into_iter()
                .flatten(),
            )
            .chain(
                draft
                    .operation_types
                    .iter()
                    .map(|operation| &operation.label),
            )
            .chain(
                draft
                    .asset_matches
                    .iter()
                    .flat_map(|matched| [&matched.read, &matched.asset_id]),
            );
        if texts
            .into_iter()
            .any(|text| text.chars().count() > MAPPER_TEXT_LENGTH)
        {
            return Err(AccountImportError::MapperTextTooLong);
        }
        Ok(Self {
            id,
            info: MapperInfo { provider },
            separator: draft.separator,
            decimal_mark: draft.decimal_mark,
            date_format: draft.date_format,
            encoding: draft.encoding,
            columns,
            operation_types: draft.operation_types,
            asset_matches: draft.asset_matches,
            built_in: false,
        })
    }

    /// IMP-020F — this mapper as a built-in preset, read-only.
    pub fn as_built_in(mut self) -> Self {
        self.built_in = true;
        self
    }

    /// IMP-020 — the mapper under the file name it takes among `held`, when it has none yet.
    pub fn named_among(mut self, held: &[String]) -> Self {
        if self.id.is_empty() {
            self.id = new_mapper_id(&self.info.provider, held);
        }
        self
    }

    /// IMP-020 — what its file holds.
    pub fn to_file(&self) -> Result<Vec<u8>> {
        let draft = ImportMapperDraft {
            info: self.info.clone(),
            separator: self.separator,
            decimal_mark: self.decimal_mark,
            date_format: self.date_format,
            encoding: self.encoding,
            columns: self.columns.clone(),
            operation_types: self.operation_types.clone(),
            asset_matches: self.asset_matches.clone(),
        };
        Ok(serde_json::to_vec_pretty(&draft)?)
    }

    /// IMP-024 — whether this mapper's provider is `provider`, case and accents ignored.
    pub fn has_provider(&self, provider: &str) -> bool {
        folded(&self.info.provider) == folded(provider)
    }
}

/// Whether `id` can name a file of the mappers folder on every platform shipped: never a
/// path, a hidden file or a name Windows reserves.
pub fn names_a_file(id: &str) -> bool {
    const RESERVED: [&str; 22] = [
        "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
        "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
    ];
    let stem = id.split('.').next().unwrap_or(id);
    !id.is_empty()
        && !id.starts_with('.')
        && !id.ends_with(['.', ' '])
        && !id
            .chars()
            .any(|c| c.is_control() || r#"/\\:<>"|?*"#.contains(c))
        && !RESERVED.iter().any(|name| stem.eq_ignore_ascii_case(name))
}

/// IMP-020 — the file name a new mapper of `provider` takes: readable, and none of `held`.
pub fn new_mapper_id(provider: &str, held: &[String]) -> String {
    let slug = folded(provider)
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect::<String>()
        .split('-')
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    let base: String = if slug.is_empty() {
        "mapper".to_string()
    } else {
        slug.chars().take(64).collect()
    };
    let base = if names_a_file(&base) {
        base
    } else {
        format!("{base}-mapper")
    };
    let taken = |id: &str| held.iter().any(|other| other.eq_ignore_ascii_case(id));
    if !taken(&base) {
        return base;
    }
    let mut number = 2;
    while taken(&format!("{base}-{number}")) {
        number += 1;
    }
    format!("{base}-{number}")
}

/// A text compared case and accents ignored (IMP-024, IMP-032): trimmed, lower case, every
/// accent of a Latin letter dropped.
pub fn folded(text: &str) -> String {
    use unicode_normalization::char::is_combining_mark;
    use unicode_normalization::UnicodeNormalization;

    text.trim()
        .nfd()
        .filter(|character| !is_combining_mark(*character))
        .flat_map(char::to_lowercase)
        .collect()
}

/// What a picked mapper's file gave (IMP-020B).
#[derive(Debug, PartialEq, Eq)]
pub enum PickedMapperFile {
    /// Its bytes, whole.
    Read(Vec<u8>),
    /// It holds more than the bytes allowed.
    TooLarge,
}

/// The mappers folder (IMP-020): each file by its name without `.json`. An id that names no
/// file of the folder — a path among them — is held by none.
#[cfg_attr(test, mockall::automock)]
#[async_trait]
pub trait ImportMapperStore: Send + Sync {
    /// The id of every `.json` file of the folder; none when there is no folder.
    async fn ids(&self) -> Result<Vec<String>>;

    /// The bytes of the file `id`, when held.
    async fn read(&self, id: &str) -> Result<Option<Vec<u8>>>;

    /// Writes the file `id` whole, created or replaced.
    async fn write(&self, id: &str, bytes: &[u8]) -> Result<()>;

    /// Removes the file `id`.
    async fn delete(&self, id: &str) -> Result<()>;

    /// IMP-020B — the file at `path`, anywhere, read no further than `largest` bytes.
    async fn read_picked(&self, path: &Path, largest: u64) -> Result<PickedMapperFile>;
}

/// The mapper each folder remembers, on this computer only (IMP-020C).
#[cfg_attr(test, mockall::automock)]
#[async_trait]
pub trait MapperChoiceRepository: Send + Sync {
    /// The id `folder` remembers, when it remembers one.
    async fn remembered(&self, folder: &str) -> Result<Option<String>>;

    /// `folder` now remembers `mapper_id`.
    async fn remember(&self, folder: &str, mapper_id: &str) -> Result<()>;
}

#[cfg(test)]
#[path = "import_mapper_tests.rs"]
mod tests;
