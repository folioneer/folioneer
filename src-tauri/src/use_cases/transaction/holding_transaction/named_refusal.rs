//! The code and the sentence of a refusal of a recording by name (CLI-021, AGT-044): each
//! error of the core the command line prints and an AI agent is told.

use crate::context::asset::AssetError;

use super::error::{
    FreeSharesError, FreeSharesTask, OpenHoldingError, OpenHoldingTask, SplitError, SplitTask,
    WriteOffError, WriteOffTask,
};
use crate::use_cases::transaction::shared::{code_of, refusal_from_account, Refusal};

/// CLI-021 — an opening balance's rejection keeps its code; the sentence is the command line's.
pub(super) fn refusal_from_open(error: &OpenHoldingError) -> Refusal {
    match error {
        OpenHoldingError::Account(error) => refusal_from_account(error),
        OpenHoldingError::UseCase(task) => Refusal {
            code: code_of(task),
            message: match task {
                OpenHoldingTask::AssetNotFound => "the asset no longer exists".to_string(),
                OpenHoldingTask::ArchivedAsset => "the asset is archived".to_string(),
                OpenHoldingTask::OpeningBalanceOnCashAsset => {
                    "an opening balance cannot be recorded on cash".to_string()
                }
            },
        },
    }
}

/// AGT-063 — a split's rejection keeps its code.
pub(super) fn refusal_from_split(error: &SplitError) -> Refusal {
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
pub(super) fn refusal_from_free_shares(error: &FreeSharesError) -> Refusal {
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

/// AGT-065 — a rejection of a write-off keeps its code.
pub(super) fn refusal_from_write_off(error: &WriteOffError) -> Refusal {
    match error {
        WriteOffError::Account(error) => refusal_from_account(error),
        WriteOffError::UseCase(task) => Refusal {
            code: code_of(task),
            message: match task {
                WriteOffTask::AssetNotFound => "the asset no longer exists".to_string(),
                WriteOffTask::ArchivedAsset => {
                    "the asset is archived: unarchive it to write it off".to_string()
                }
            },
        },
    }
}

/// CLI-021 — a price's rejection keeps its code; the sentence is the command line's.
pub(super) fn refusal_from_asset(error: &AssetError) -> Refusal {
    let message = match error {
        AssetError::NotPositive => "the price must be above zero".to_string(),
        AssetError::PriceOutOfRange => "the price is above a trillion".to_string(),
        AssetError::InvalidDateFormat { .. } => "the date is not a valid date".to_string(),
        AssetError::DateInFuture => "the date is in the future".to_string(),
        AssetError::Archived => "the asset is archived: unarchive it to record a price".to_string(),
        AssetError::AssetNotFound { .. } => "the asset no longer exists".to_string(),
        AssetError::DatabaseError => "the portfolio could not be read or written".to_string(),
        // The rejections of other operations on an asset, which a price never meets.
        other => format!("refused by the rules ({})", code_of(other)),
    };
    Refusal {
        code: code_of(error),
        message,
    }
}
