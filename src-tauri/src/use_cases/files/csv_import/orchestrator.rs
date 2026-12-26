use super::already_recorded::{ImportStep, KnownRows, RowJudgment};
use super::error::{CsvImportError, CsvImportTask};
use super::preview::{
    amount_of, count, deposits_needed, matchable, status_of, unknown_assets, ImportPreview,
    PreviewRow, RowReason, RowStatus, SAME_CURRENCY,
};
use crate::context::account::{
    Account, AccountError, AccountService, RecordingJudgment, RecordingOp, RecordingStep, TradeOp,
};
use crate::context::account_import::{
    read_file, read_rows, AccountImportError, AccountImportService, AssetMatch, AssetRead,
    FileRead, ImportMapperDraft, OperationRead, ReadingChoices, RowFigures, RowFormat, RowRead,
    RowRejection, LARGEST_FILE,
};
use crate::context::asset::{Asset, AssetServiceContract};
use crate::core::logger::BACKEND;
use crate::shared::domain::{name::folded, quantity::from_surface};
use crate::shared::infrastructure::uow::TransactionManager;
use crate::use_cases::shared::entered_today::entered_today;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

/// Reads a broker's export for an account and previews it (IMP-010 to IMP-038).
pub struct CsvImportUseCase {
    account_import_service: Arc<AccountImportService>,
    account_service: Arc<AccountService>,
    asset_service: Arc<dyn AssetServiceContract>,
    transactions: Arc<dyn TransactionManager>,
    /// IMP-010 — the file the user last picked in the system dialog, the only one read.
    picked: Mutex<Option<PathBuf>>,
}

/// A row on its way to the preview: its status once known, or the step it stands for.
enum Pending {
    Done(RowStatus),
    Judged {
        operation: OperationRead,
        asset_id: Option<String>,
        step: ImportStep,
    },
}

impl CsvImportUseCase {
    /// Creates a new CsvImportUseCase.
    pub fn new(
        account_import_service: Arc<AccountImportService>,
        account_service: Arc<AccountService>,
        asset_service: Arc<dyn AssetServiceContract>,
        transactions: Arc<dyn TransactionManager>,
    ) -> Self {
        Self {
            account_import_service,
            account_service,
            asset_service,
            transactions,
            picked: Mutex::new(None),
        }
    }

    /// IMP-010 — `path`, picked by the user in the system dialog, may be read; the path the
    /// other commands take, returned.
    pub async fn allow_file(&self, path: &Path) -> Result<String, CsvImportError> {
        let canonical = tokio::fs::canonicalize(path).await.map_err(unreadable)?;
        let shown = canonical
            .to_str()
            .ok_or(CsvImportTask::FileUnreadable)?
            .to_string();
        *self.picked.lock().unwrap_or_else(PoisonError::into_inner) = Some(canonical);
        Ok(shown)
    }

    /// IMP-020D — the mapper the folder of the file at `path` remembers, when one is held.
    pub async fn remembered_import_mapper(
        &self,
        path: &str,
    ) -> Result<Option<String>, CsvImportError> {
        let folder = self.folder_of(path).await?;
        Ok(self
            .account_import_service
            .remembered_import_mapper(&folder)
            .await)
    }

    /// IMP-010 to IMP-016 — how the file at `path` reads for `account_id`, with what the user
    /// chose, the rest detected.
    pub async fn read_import_file(
        &self,
        account_id: &str,
        path: &str,
        choices: &ReadingChoices,
    ) -> Result<FileRead, CsvImportError> {
        self.account_currency(account_id).await?;
        let bytes = self.read_bytes(path).await?;
        Ok(read_file(&bytes, choices).map(|(_, read)| read)?)
    }

    /// IMP-030 — the file at `path` read through `mapper` for `account_id`, every row
    /// judged. `mapper_id` names the saved mapper it was picked from, when it was (IMP-020):
    /// its matches stand, any other is made now and must name an asset (IMP-033).
    pub async fn preview_import(
        &self,
        account_id: &str,
        path: &str,
        mapper_id: Option<&str>,
        mapper: &ImportMapperDraft,
    ) -> Result<ImportPreview, CsvImportError> {
        self.run(account_id, path, mapper_id, mapper, None).await
    }

    /// IMP-050 — the file read and judged again as `preview_import` does, against the account
    /// as it is now, then every ready row recorded at once; the rows as judged then, the ready
    /// ones being those recorded. `add_deposits`: each purchase the cash cannot fund is
    /// recorded after the deposit it needs, marked as added (IMP-051); otherwise it is
    /// rejected as manual entry rejects it.
    pub async fn confirm_import(
        &self,
        account_id: &str,
        path: &str,
        mapper_id: Option<&str>,
        mapper: &ImportMapperDraft,
        add_deposits: bool,
    ) -> Result<ImportPreview, CsvImportError> {
        // Resolved first: once rows are recorded nothing refuses the import (IMP-020C).
        let folder = match mapper_id {
            Some(_) => Some(self.folder_of(path).await?),
            None => None,
        };
        let preview = self
            .run(account_id, path, mapper_id, mapper, Some(add_deposits))
            .await?;
        if let (Some(folder), Some(mapper_id)) = (folder, mapper_id) {
            self.account_import_service
                .remember_import_mapper(&folder, mapper_id)
                .await;
        }
        Ok(preview)
    }

    /// The file read through `mapper` and every row judged; with `record`, the rows taken
    /// recorded, `record` saying whether the deposits a purchase needs are added.
    async fn run(
        &self,
        account_id: &str,
        path: &str,
        mapper_id: Option<&str>,
        mapper: &ImportMapperDraft,
        record: Option<bool>,
    ) -> Result<ImportPreview, CsvImportError> {
        let currency = self.account_currency(account_id).await?;
        mapper.columns.check()?;
        let saved: Vec<AssetMatch> = match mapper_id {
            Some(id) => {
                self.account_import_service
                    .get_import_mapper(id)
                    .await?
                    .asset_matches
            }
            None => Vec::new(),
        };
        let assets = self
            .asset_service
            .get_non_cash_assets_by_name(true)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "preview_import: assets");
                AccountImportError::DatabaseError
            })?;
        let known: HashSet<&str> = assets.iter().map(|asset| asset.id.as_str()).collect();
        if let Some(made) = mapper
            .asset_matches
            .iter()
            .find(|matched| !saved.contains(matched) && !known.contains(matched.asset_id.as_str()))
        {
            return Err(CsvImportTask::MatchedAssetNotFound {
                asset_id: made.asset_id.clone(),
            }
            .into());
        }
        let choices = ReadingChoices {
            encoding: Some(mapper.encoding),
            separator: Some(mapper.separator),
            decimal_mark: Some(mapper.decimal_mark),
            date_format: Some(mapper.date_format),
            date_column: Some(mapper.columns.date.clone()),
            operation_column: Some(mapper.columns.operation.clone()),
        };
        let bytes = self.read_bytes(path).await?;
        let (file, read) = read_file(&bytes, &choices)?;
        let format = RowFormat {
            decimal_mark: mapper.decimal_mark,
            date_format: mapper.date_format,
        };
        let rows = read_rows(
            &file,
            &mapper.columns,
            &mapper.operation_types,
            format,
            &currency,
        )?;
        let pending: Vec<(u32, Pending)> = rows
            .into_iter()
            .map(|row| {
                let pending = pend(row.read, &mapper.asset_matches, &assets, &currency);
                (row.line, pending)
            })
            .collect();
        let rows = self.judge(account_id, &currency, pending, record).await?;
        let counts = count(&rows);
        Ok(ImportPreview {
            all_recorded: counts.already_recorded > 0
                && counts.ready == 0
                && counts.rejected == 0
                && counts.unknown_asset == 0
                && counts.not_imported == 0,
            deposits: deposits_needed(&rows, counts.ready),
            unknown_assets: unknown_assets(&rows),
            matchable_assets: matchable(&assets),
            counts,
            file: read,
            rows,
        })
    }

    /// The account's currency, refused when the account is archived or unknown (IMP-010), as
    /// one of another profile is (PFL-051A).
    async fn account_currency(&self, account_id: &str) -> Result<String, AccountError> {
        let account = self
            .account_service
            .get_by_id(account_id)
            .await?
            .ok_or_else(|| AccountError::AccountNotFound {
                account_id: account_id.to_string(),
            })?;
        account.ensure_not_archived()?;
        Ok(account.currency)
    }

    /// IMP-050 — the Cash Asset of the account's currency (CSH-010), which a deposit needs,
    /// and the rows recorded, in one unit of work (ADR-006): all of them or none.
    async fn record(
        &self,
        account: Account,
        currency: &str,
        steps: &[RecordingStep],
        add_deposits: bool,
    ) -> Result<Vec<RecordingJudgment>, CsvImportError> {
        let unit_failed = |step: &'static str| {
            move |e: anyhow::Error| {
                tracing::error!(target: BACKEND, step = %step, err = ?e, "confirm_import: unit of work");
                AccountImportError::DatabaseError
            }
        };
        let mut prepared = self
            .account_service
            .prepare_recordings(account, steps, add_deposits)
            .await?;
        let recorded = prepared
            .judgments
            .iter()
            .any(|judgment| matches!(judgment, RecordingJudgment::Ready { .. }));
        if !recorded {
            return Ok(prepared.judgments);
        }
        let mut unit = self
            .transactions
            .begin()
            .await
            .map_err(unit_failed("begin"))?;
        let cash_asset_created = self
            .asset_service
            .seed_cash_asset_in(&mut unit, currency)
            .await
            .map_err(unit_failed("cash asset"))?;
        self.account_service
            .record_recordings_in(&mut unit, &mut prepared)
            .await?;
        unit.commit().await.map_err(unit_failed("commit"))?;
        if cash_asset_created {
            self.asset_service.notify_asset_updated();
        }
        self.account_service.notify_transaction_updated();
        Ok(prepared.judgments)
    }

    /// IMP-035A — the steps put in the order the holdings are judged in: by date, within one
    /// day the deposits and dividends first, then each in the file's order; the account
    /// judges a day's cash apart. Then each row's status in the file's order.
    async fn judge(
        &self,
        account_id: &str,
        currency: &str,
        pending: Vec<(u32, Pending)>,
        record: Option<bool>,
    ) -> Result<Vec<PreviewRow>, CsvImportError> {
        let mut order: Vec<usize> = pending
            .iter()
            .enumerate()
            .filter(|(_, (_, row))| matches!(row, Pending::Judged { .. }))
            .map(|(index, _)| index)
            .collect();
        let place = |index: &usize| match pending.get(*index) {
            Some((
                _,
                Pending::Judged {
                    operation, step, ..
                },
            )) => (
                operation.date.clone(),
                !matches!(
                    step.op,
                    RecordingOp::Deposit { .. } | RecordingOp::Dividend { .. }
                ),
            ),
            _ => (String::new(), false),
        };
        order.sort_by_key(place);
        let steps: Vec<ImportStep> = order
            .iter()
            .filter_map(|index| match pending.get(*index) {
                Some((_, Pending::Judged { step, .. })) => Some(step.clone()),
                _ => None,
            })
            .collect();
        // IMP-036 — matched and recorded on this one reading of the account.
        let account = self
            .account_service
            .account_to_record_in(account_id)
            .await?;
        let (known, steps) = KnownRows::of(&account, steps);
        let judgments = match record {
            None => {
                self.account_service
                    .preview_recordings(account, &steps)
                    .await?
            }
            Some(add_deposits) => self.record(account, currency, &steps, add_deposits).await?,
        };
        let mut judged: Vec<Option<RowJudgment>> = vec![None; pending.len()];
        for (index, judgment) in order.into_iter().zip(known.with(judgments)) {
            if let Some(slot) = judged.get_mut(index) {
                *slot = judgment;
            }
        }
        pending
            .into_iter()
            .zip(judged)
            .map(|((line, row), judgment)| {
                let status = match (row, judgment) {
                    (Pending::Done(status), _) => status,
                    (
                        Pending::Judged {
                            operation,
                            asset_id,
                            ..
                        },
                        Some(judgment),
                    ) => status_of(operation, asset_id, judgment),
                    (Pending::Judged { .. }, None) => {
                        tracing::error!(target: BACKEND, line, "preview_import: a step not judged");
                        return Err(CsvImportTask::UnknownError.into());
                    }
                };
                let amount = amount_of(&status);
                Ok(PreviewRow {
                    line,
                    status,
                    amount,
                })
            })
            .collect()
    }

    /// IMP-010 — `path` once it is known to be the file last picked.
    async fn picked_file(&self, path: &str) -> Result<PathBuf, CsvImportError> {
        let canonical = tokio::fs::canonicalize(path).await.map_err(unreadable)?;
        let picked = self
            .picked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            == Some(&canonical);
        if !picked {
            tracing::warn!(target: BACKEND, "import: a file the user did not pick");
            return Err(CsvImportTask::FileNotPicked.into());
        }
        Ok(canonical)
    }

    /// IMP-020C — the folder a picked file sits in, as remembered.
    async fn folder_of(&self, path: &str) -> Result<String, CsvImportError> {
        let canonical = self.picked_file(path).await?;
        Ok(canonical
            .parent()
            .unwrap_or(&canonical)
            .to_string_lossy()
            .into_owned())
    }

    /// IMP-010 — the file's bytes, refused when the user did not pick it, when it is larger
    /// than 10 MB or cannot be read.
    async fn read_bytes(&self, path: &str) -> Result<Vec<u8>, CsvImportError> {
        let canonical = self.picked_file(path).await?;
        let metadata = tokio::fs::metadata(&canonical).await.map_err(unreadable)?;
        if metadata.len() > LARGEST_FILE {
            return Err(AccountImportError::FileTooLarge.into());
        }
        Ok(tokio::fs::read(&canonical).await.map_err(unreadable)?)
    }
}

/// IMP-010 — a file that cannot be read, its cause logged.
fn unreadable(e: std::io::Error) -> CsvImportTask {
    tracing::warn!(target: BACKEND, err = %e, "import: the file cannot be read");
    CsvImportTask::FileUnreadable
}

/// A row read: its status when matching or the currency settles it (IMP-032, IMP-037),
/// otherwise the step the account judges.
fn pend(read: RowRead, matches: &[AssetMatch], assets: &[Asset], currency: &str) -> Pending {
    let operation = match read {
        RowRead::Operation(operation) => operation,
        RowRead::JoinedTradeTax {
            purchase_line,
            operation,
        } => {
            return Pending::Done(RowStatus::JoinedTradeTax {
                purchase_line,
                operation,
            })
        }
        RowRead::NotImported { label, date, asset } => {
            return Pending::Done(RowStatus::NotImported { label, date, asset })
        }
        RowRead::Rejected(rejection) => {
            return Pending::Done(RowStatus::Rejected {
                reason: RowReason::Unread { rejection },
                operation: None,
            })
        }
    };
    let other_currency = |operation: &OperationRead| {
        Pending::Done(RowStatus::Rejected {
            reason: RowReason::OtherCurrency,
            operation: Some(operation.clone()),
        })
    };
    if operation.is_in_another_currency(currency) {
        return other_currency(&operation);
    }
    let date = match entered_today(&operation.date) {
        Ok(date) => date,
        Err(refusal) => {
            let (reason, operation) = (RowReason::ManualEntry { refusal }, Some(operation));
            return Pending::Done(RowStatus::Rejected { reason, operation });
        }
    };
    let cash = |op: RecordingOp| (op, false);
    let mut archived_sale = false;
    let (step, asset_id) = match &operation.figures {
        RowFigures::Deposit { amount } => (
            cash(RecordingOp::Deposit {
                date,
                amount: *amount,
                note: None,
            }),
            None,
        ),
        RowFigures::Withdrawal { amount } => (
            cash(RecordingOp::Withdrawal {
                date,
                amount: *amount,
                note: None,
            }),
            None,
        ),
        RowFigures::AccountFee { amount } => (
            cash(RecordingOp::AccountFee {
                date,
                amount: *amount,
                note: None,
            }),
            None,
        ),
        figures => {
            let Some(asset) = matched(&operation.asset, matches, assets) else {
                return Pending::Done(RowStatus::UnknownAsset {
                    asset: operation.asset.clone(),
                    operation,
                });
            };
            if !asset.currency.eq_ignore_ascii_case(currency) {
                return other_currency(&operation);
            }
            let trade = |quantity: i64, unit_price: i64, fees: i64| TradeOp {
                asset_id: asset.id.clone(),
                date,
                quantity: from_surface(quantity),
                unit_price,
                exchange_rate: SAME_CURRENCY,
                fees,
                total_amount: None,
                note: None,
            };
            let step = match *figures {
                RowFigures::Purchase {
                    quantity,
                    unit_price,
                    fees,
                } => (RecordingOp::Buy(trade(quantity, unit_price, fees)), false),
                RowFigures::Sale {
                    quantity,
                    unit_price,
                    fees,
                } => {
                    archived_sale = asset.is_archived;
                    (RecordingOp::Sell(trade(quantity, unit_price, fees)), false)
                }
                RowFigures::Dividend { amount } => (
                    RecordingOp::Dividend {
                        asset_id: asset.id.clone(),
                        date,
                        amount,
                        exchange_rate: SAME_CURRENCY,
                        note: None,
                    },
                    true,
                ),
                // Rows of cash are matched above; a trade tax is joined or rejected when the
                // rows are read (IMP-034), or rejected above for its currency (IMP-037).
                _ => {
                    return Pending::Done(RowStatus::Rejected {
                        reason: RowReason::Unread {
                            rejection: RowRejection::TradeTaxUnpaired,
                        },
                        operation: Some(operation.clone()),
                    })
                }
            };
            (step, Some(asset.id.clone()))
        }
    };
    let (op, needs_held) = step;
    Pending::Judged {
        operation,
        asset_id,
        step: ImportStep {
            op,
            needs_held,
            archived_sale,
        },
    }
}

/// IMP-032 / IMP-033 / IMP-033A — the asset a row names: the mapper's matches first, then its ISIN,
/// its reference and its name, the first matching exactly one asset.
fn matched<'a>(read: &AssetRead, matches: &[AssetMatch], assets: &'a [Asset]) -> Option<&'a Asset> {
    let by_code = |code: &str| code.trim().to_lowercase();
    // A match is compared as the field it was read from is (IMP-033).
    let fields = [
        read.isin.as_deref().map(by_code),
        read.reference.as_deref().map(by_code),
    ];
    let name = read.name.as_deref().map(folded);
    let remembered = matches
        .iter()
        .filter(|matched| {
            fields.contains(&Some(by_code(&matched.read)))
                || name.as_ref() == Some(&folded(&matched.read))
        })
        .find_map(|matched| assets.iter().find(|asset| asset.id == matched.asset_id));
    if remembered.is_some() {
        return remembered;
    }
    let unique = |is: &dyn Fn(&Asset) -> bool| {
        let mut found = assets.iter().filter(|asset| is(asset));
        match (found.next(), found.next()) {
            (Some(asset), None) => Some(asset),
            _ => None,
        }
    };
    let by_isin = |isin: &String| {
        unique(&|asset: &Asset| {
            asset
                .isin
                .as_deref()
                .is_some_and(|own| by_code(own) == by_code(isin))
        })
    };
    let by_reference = |reference: &String| {
        unique(&|asset: &Asset| by_code(&asset.reference) == by_code(reference))
    };
    let by_name = |name: &String| unique(&|asset: &Asset| folded(&asset.name) == folded(name));
    read.isin
        .as_ref()
        .and_then(by_isin)
        .or_else(|| read.reference.as_ref().and_then(by_reference))
        .or_else(|| read.name.as_ref().and_then(by_name))
}
