use super::*;
use crate::context::account::AccountError;

// CLI-021 — a dividend's rejections keep their code, each with its sentence.
#[test]
fn cli_021_dividend_rejections_keep_their_code() {
    for (task, code, message) in [
        (
            DividendTask::AssetNotHeld,
            "AssetNotHeld",
            "the asset was not held in the account on that date",
        ),
        (
            DividendTask::AssetNotFound,
            "AssetNotFound",
            "the asset no longer exists",
        ),
        (
            DividendTask::DividendOnCashAsset,
            "DividendOnCashAsset",
            "a dividend cannot be recorded on cash",
        ),
    ] {
        let refusal = refusal_from_dividend(&DividendError::UseCase(task));
        assert_eq!(
            (refusal.code.as_str(), refusal.message.as_str()),
            (code, message)
        );
    }
    let refusal = refusal_from_dividend(&DividendError::Account(AccountError::AmountNotPositive));
    assert_eq!(refusal.code, "AmountNotPositive");
    assert_eq!(refusal.message, "the amount must be above zero");
}
