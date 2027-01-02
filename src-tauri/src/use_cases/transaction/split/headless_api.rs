//! The split and the free shares for the AI agent (AGT-063, AGT-063A, AGT-072):
//! what `api.rs` is to the window, with the account and the asset by their names.

use jiff::civil::Date;

use super::error::{FreeSharesError, FreeSharesTask, SplitError, SplitTask};
use super::orchestrator::SplitUseCase;
use crate::context::account::{
    AccountError, AgentRecording, FractionPart, FractionView, FreeSharesEntry, SplitEntry,
    Transaction,
};
use crate::use_cases::shared::by_name::{ByName, HoldingAsked};
use crate::use_cases::transaction::shared::{
    code_of, not_recorded, refusal_from_account, Previewed, Recorded, Refusal, SplitSize,
};

/// A stock split as typed: its size is a "new for old" ratio, as the window takes it
/// (SPL-062).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StockSplit {
    /// The account's name as typed.
    pub account: String,
    /// The asset's name or reference as typed.
    pub asset: String,
    /// The date, or `None` for today.
    pub date: Option<Date>,
    /// Shares after, for `old` shares before.
    pub new: i64,
    /// Shares before.
    pub old: i64,
    /// Optional note.
    pub note: Option<String>,
}

/// Free shares as typed: a quantity received at no cost.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FreeShares {
    /// The account's name as typed.
    pub account: String,
    /// The distributing asset's name or reference as typed.
    pub asset: String,
    /// The date, or `None` for today.
    pub date: Option<Date>,
    /// How many shares were received, on the stored scale of a non-cash asset (TRX-024).
    pub quantity: i64,
    /// Optional note.
    pub note: Option<String>,
}

/// A split or free shares as typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SplitAsked {
    /// A stock split of a held asset (SPL-010).
    Split(StockSplit),
    /// Free shares of a held asset (FSD-022).
    FreeShares(FreeShares),
}

impl SplitAsked {
    /// The account and the asset it names, on its date or else `today` (AGT-044A).
    async fn found(&self, by_name: &ByName, today: Date) -> Result<HoldingAsked, Refusal> {
        let (account, asset, date) = match self {
            Self::Split(split) => (&split.account, &split.asset, split.date),
            Self::FreeShares(shares) => (&shares.account, &shares.asset, shares.date),
        };
        Ok(by_name.holding(account, asset, date, today).await?)
    }
}

impl StockSplit {
    /// SPL-062 — the factor its ratio gives.
    fn factor(&self) -> Result<i64, Refusal> {
        SplitSize::Ratio {
            new: Some(self.new),
            old: Some(self.old),
        }
        .factor()
        .map_err(|error| refusal_from_account(&error))
    }
}

/// AGT-063A — free shares or a split recorded with their Fraction: every line, then the
/// account and the asset as found.
#[derive(Debug, Clone)]
pub struct RecordedLines {
    /// The operation's line, then the Fraction.
    pub lines: Vec<Transaction>,
    /// The account's name as stored.
    pub account_name: String,
    /// The account's currency.
    pub currency: String,
    /// The asset's reference.
    pub asset_reference: String,
}

/// AGT-063 — records a split or free shares of the asset named, in the account named, through
/// the rules of the window. `today` is the date used when none is given.
pub async fn record_named_split(
    by_name: &ByName,
    uc: &SplitUseCase,
    asked: SplitAsked,
    today: Date,
) -> Result<Recorded, Refusal> {
    let found = asked.found(by_name, today).await?;
    let account = found.account;
    let transaction = match asked {
        SplitAsked::Split(split) => {
            let factor = split.factor()?;
            uc.record_split(
                &account.id,
                found.asset_id,
                account.date,
                factor,
                split.note,
            )
            .await
            .map_err(|error| refusal_from_split(&error))?
        }
        SplitAsked::FreeShares(shares) => uc
            .record_free_shares(
                &account.id,
                found.asset_id,
                account.date,
                shares.quantity,
                shares.note,
            )
            .await
            .map_err(|error| refusal_from_free_shares(&error))?,
    };
    Ok(Recorded {
        transaction: Box::new(transaction),
        account_name: account.name,
        currency: account.currency,
        asset_reference: Some(found.asset_reference),
        zero_cost: false,
    })
}

/// AGT-072 — what `record_named_split` would do, nothing written: the same lookups and checks,
/// and the account on the evening of the date without the recording and with it.
pub async fn preview_named_split(
    by_name: &ByName,
    uc: &SplitUseCase,
    asked: SplitAsked,
    today: Date,
) -> Result<Previewed, Refusal> {
    let found = asked.found(by_name, today).await?;
    let account = found.account;
    let previewed = match asked {
        SplitAsked::Split(split) => {
            let factor = split.factor()?;
            uc.preview_split_recording(
                &account.id,
                found.asset_id,
                account.date,
                factor,
                split.note,
            )
            .await
            .map_err(|error| refusal_from_split(&error))?
        }
        SplitAsked::FreeShares(shares) => uc
            .preview_free_shares(
                &account.id,
                found.asset_id,
                account.date,
                shares.quantity,
                shares.note,
            )
            .await
            .map_err(|error| refusal_from_free_shares(&error))?,
    };
    Ok(uc
        .told(previewed, account.name, account.currency, account.date)
        .await?)
}

/// AGT-063A — a split or free shares recorded with `fraction` as an AI agent's: every line
/// marked in the same write.
pub async fn record_named_split_with_fraction(
    by_name: &ByName,
    uc: &SplitUseCase,
    asked: SplitAsked,
    fraction: FractionPart,
    today: Date,
    mark: &AgentRecording,
) -> Result<RecordedLines, Refusal> {
    let found = asked.found(by_name, today).await?;
    let account = found.account;
    let lines = match asked {
        SplitAsked::Split(split) => {
            let factor = split.factor()?;
            uc.record_split_with_fraction_by_agent(
                &account.id,
                SplitEntry {
                    asset_id: found.asset_id,
                    date: account.date,
                    factor,
                    note: split.note,
                },
                fraction,
                mark,
            )
            .await
            .map_err(|error| match &error {
                SplitError::Account(AccountError::DatabaseError) => not_recorded(),
                _ => refusal_from_split(&error),
            })?
        }
        SplitAsked::FreeShares(shares) => uc
            .record_free_shares_with_fraction_by_agent(
                &account.id,
                FreeSharesEntry {
                    asset_id: found.asset_id,
                    date: account.date,
                    delivered: shares.quantity,
                    note: shares.note,
                },
                fraction,
                mark,
            )
            .await
            .map_err(|error| match &error {
                FreeSharesError::Account(AccountError::DatabaseError) => not_recorded(),
                _ => refusal_from_free_shares(&error),
            })?,
    };
    Ok(RecordedLines {
        lines,
        account_name: account.name,
        currency: account.currency,
        asset_reference: found.asset_reference,
    })
}

/// AGT-072 / FRA-025 — the Fraction `record_named_split_with_fraction` would record, nothing
/// written; with the account and the asset as found.
pub async fn preview_named_split_with_fraction(
    by_name: &ByName,
    uc: &SplitUseCase,
    asked: SplitAsked,
    fraction: FractionPart,
    today: Date,
) -> Result<(FractionView, HoldingAsked), Refusal> {
    let found = asked.found(by_name, today).await?;
    let (account_id, asset_id) = (&found.account.id, found.asset_id.clone());
    let date = found.account.date;
    let view = match asked {
        SplitAsked::Split(split) => {
            let factor = split.factor()?;
            uc.preview_split_with_fraction(account_id, asset_id, date, factor, fraction)
                .await
                .map_err(|error| refusal_from_split(&error))?
        }
        SplitAsked::FreeShares(shares) => uc
            .preview_free_shares_with_fraction(
                account_id,
                asset_id,
                date,
                shares.quantity,
                fraction,
            )
            .await
            .map_err(|error| refusal_from_free_shares(&error))?,
    };
    Ok((view, found))
}

/// AGT-063 — a split's rejection keeps its code.
fn refusal_from_split(error: &SplitError) -> Refusal {
    match error {
        SplitError::Account(error) => refusal_from_account(error),
        SplitError::UseCase(task) => Refusal {
            code: code_of(task),
            message: match task {
                SplitTask::AssetNotFound => "the asset no longer exists".to_string(),
                SplitTask::AssetNotHeld => {
                    "nothing of this asset is held in the account".to_string()
                }
            },
        },
    }
}

/// AGT-063 — a rejection of free shares keeps its code.
fn refusal_from_free_shares(error: &FreeSharesError) -> Refusal {
    match error {
        FreeSharesError::Account(error) => refusal_from_account(error),
        FreeSharesError::UseCase(task) => Refusal {
            code: code_of(task),
            message: match task {
                FreeSharesTask::AssetNotFound => "the asset no longer exists".to_string(),
                FreeSharesTask::AssetNotHeld => {
                    "nothing of this asset is held in the account".to_string()
                }
                FreeSharesTask::FreeSharesOnCashAsset => {
                    "free shares cannot be recorded on cash".to_string()
                }
            },
        },
    }
}
