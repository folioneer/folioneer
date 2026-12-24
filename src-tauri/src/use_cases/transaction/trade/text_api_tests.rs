use super::*;
use crate::context::account::AccountError;

// CLI-021 — an opening balance's own rejections keep their code too.
#[test]
fn cli_021_opening_balance_rejections_keep_their_code() {
    let archived = refusal_from_open(&OpenHoldingError::UseCase(OpenHoldingTask::ArchivedAsset));
    assert_eq!(
        (archived.code.as_str(), archived.message.as_str()),
        ("ArchivedAsset", "the asset is archived")
    );
    let gone = refusal_from_open(&OpenHoldingError::UseCase(OpenHoldingTask::AssetNotFound));
    assert_eq!(gone.code, "AssetNotFound");
    let cash = refusal_from_open(&OpenHoldingError::UseCase(
        OpenHoldingTask::OpeningBalanceOnCashAsset,
    ));
    assert_eq!(
        cash.message,
        "an opening balance cannot be recorded on cash"
    );
    let through = refusal_from_open(&OpenHoldingError::Account(AccountError::DateInFuture));
    assert_eq!(through.code, "DateInFuture");
}
