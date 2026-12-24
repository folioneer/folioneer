use super::*;
use crate::context::account::AccountError;

/// The cash-line rejection exists at both the command level
/// (`OpenHoldingTask`, CSH-061) and the domain level
/// (`AccountError`, defense in depth). CSH-061 defines a SINGLE wire code,
/// so both wrappers intentionally serialize to the identical
/// `{ "code": "OpeningBalanceOnCashAsset" }` — the FE mapping and i18n key
/// are shared. This test pins the aliasing so a future rename of either
/// side surfaces as a failure instead of a silent wire fork.
#[test]
fn cash_line_rejection_shares_one_wire_code_across_both_layers() {
    let command_level: OpenHoldingError = OpenHoldingTask::OpeningBalanceOnCashAsset.into();
    let domain_level: OpenHoldingError = AccountError::OpeningBalanceOnCashAsset.into();
    let expected = serde_json::json!({ "code": "OpeningBalanceOnCashAsset" });
    let from_command = serde_json::to_value(&command_level).expect("serialize the task");
    let from_domain = serde_json::to_value(&domain_level).expect("serialize the account error");
    assert_eq!(from_command, expected);
    assert_eq!(from_domain, expected);
}
