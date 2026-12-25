use serde_json::json;

use super::ToolDefinition;

/// AGT-060 — the tool that records a deposit.
pub(super) fn record_deposit() -> ToolDefinition {
    cash_definition(
        "record_deposit",
        "Record a deposit",
        "Record cash paid into an account from outside. The recording follows the application's rules and is marked as recorded by this agent.",
    )
}

/// AGT-060 — the tool that records a withdrawal.
pub(super) fn record_withdrawal() -> ToolDefinition {
    cash_definition(
        "record_withdrawal",
        "Record a withdrawal",
        "Record cash taken out of an account. The account must hold that cash on the date. The recording follows the application's rules and is marked as recorded by this agent.",
    )
}

/// AGT-060 — the tool that records an Account Fee.
pub(super) fn record_account_fee() -> ToolDefinition {
    cash_definition(
        "record_account_fee",
        "Record an account fee",
        "Record a charge the bank took from an account's cash for the account itself — custody, account keeping, a platform, an inactivity — or for moving its cash to another account: it counts as a cost and not as money taken out, so record it rather than a withdrawal. The account must hold that cash on the date. A trade's own fees go with the trade, and a fee taken in shares is record_management_fee. The recording follows the application's rules and is marked as recorded by this agent.",
    )
}

/// A deposit, a withdrawal or an Account Fee as an agent is told of it.
fn cash_definition(
    name: &'static str,
    title: &'static str,
    description: &'static str,
) -> ToolDefinition {
    ToolDefinition {
        name,
        title,
        only_reads: false,
        description,
        input_schema: json!({
            "type": "object",
            "properties": {
                "account": { "type": "string", "description": "The account's name, as list_accounts gives it." },
                "amount": { "type": ["string", "number"], "description": "The amount, in the account's currency." },
                "date": { "type": "string", "description": "YYYY-MM-DD, today or earlier. Default: today." },
                "note": { "type": "string", "description": "A note kept with the transaction." }
            },
            "required": ["account", "amount"],
            "additionalProperties": false
        }),
    }
}
