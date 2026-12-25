use super::*;
use crate::context::account::AccountError;

// AGT-065I — a return of capital's own rejections keep their code, and the account's pass
// through with theirs.
#[test]
fn agt_065i_a_return_of_capitals_rejections_keep_their_code() {
    let gone = refusal_from_return_of_capital(&ReturnOfCapitalTask::AssetNotFound.into());
    assert_eq!(
        (gone.code.as_str(), gone.message.as_str()),
        ("AssetNotFound", "the asset no longer exists")
    );
    let cash =
        refusal_from_return_of_capital(&ReturnOfCapitalTask::ReturnOfCapitalOnCashAsset.into());
    assert_eq!(
        (cash.code.as_str(), cash.message.as_str()),
        (
            "ReturnOfCapitalOnCashAsset",
            "a return of capital cannot be recorded on cash"
        )
    );
    let through =
        refusal_from_return_of_capital(&AccountError::ReturnOfCapitalBeforeHolding.into());
    assert_eq!(through.code, "ReturnOfCapitalBeforeHolding");
}
